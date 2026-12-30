//! UI Automation reads the tree of the frame on the display (LLP 1271.006).
//!
//! Every call here arrives on the window's thread. An action goes through the
//! window's queue, as a press does.
use super::{Message, Port, Sender, Targets};
use crate::tree::{Action, Element, Id, Kind, Movement, Scroll, Tree, Watch};
use exact_scene::state;
use std::{cell::RefCell, ptr::null_mut, sync::Arc};
use windows::Win32::{
    Foundation::{E_INVALIDARG, E_OUTOFMEMORY, HWND, LPARAM, WPARAM},
    System::{
        Com::SAFEARRAY,
        Ole::{SafeArrayCreateVector, SafeArrayDestroy, SafeArrayPutElement},
        Variant::{VARIANT, VT_I4},
    },
    UI::Accessibility::*,
};
use windows_core::{
    implement, ComObject, Error, IUnknown, IUnknownImpl, Interface, Result, Weak, BOOL, BSTR,
    HRESULT, PCWSTR,
};
use windows_sys::Win32::{
    Foundation::POINT,
    Graphics::Gdi::ClientToScreen,
    UI::{Input::KeyboardAndMouse::GetFocus, WindowsAndMessaging::*},
};

const UPDATED: u32 = WM_APP + 43;

pub(crate) fn changed(window: usize) {
    unsafe { PostMessageW(window as _, UPDATED, 0, 0) };
}

/// The tree is built only while a client reads or listens.
pub(super) struct Provider {
    /// UI Automation holds the root while a client has an element of it.
    read: RefCell<Weak<IRawElementProviderSimple>>,
    /// A listener that hears an event asks for the root again. With a new root
    /// each time, the first tree of one would raise the event that makes the next.
    heard: RefCell<Option<ComObject<Root>>>,
}

impl Provider {
    pub fn new() -> Self {
        Self {
            read: RefCell::new(Weak::new()),
            heard: RefCell::default(),
        }
    }

    fn root(&self) -> Option<ComObject<Root>> {
        let weak = self.read.borrow().clone();
        weak.upgrade()?.cast_object().ok()
    }
}

pub(super) fn handle(port: &Port, message: u32, w: usize, l: isize) -> Option<isize> {
    let provider = port.tree.as_ref()?;
    match message {
        WM_GETOBJECT if l as i32 == UiaRootObjectId => {
            let root = match provider.root() {
                Some(root) => root,
                None => {
                    let watch = port.targets.watch();
                    watch.notify(port.hwnd as usize);
                    let root = ComObject::new(Root {
                        hwnd: HWND(port.hwnd),
                        watch,
                        targets: port.targets.clone(),
                        tx: RefCell::new(Some(port.tx.clone())),
                        previous: Default::default(),
                        exposed: RefCell::default(),
                        editor: RefCell::default(),
                    });
                    let simple = root.to_interface::<IRawElementProviderSimple>();
                    provider.read.replace(simple.downgrade().ok()?);
                    provider.heard.replace(Some(root.clone()));
                    let _ = port.tx.try_send(port.targets.capture(crate::Input::Expose));
                    root
                }
            };
            root.editor.replace(editor(port));
            let simple = root.to_interface::<IRawElementProviderSimple>();
            let result = unsafe {
                UiaReturnRawElementProvider(HWND(port.hwnd), WPARAM(w), LPARAM(l), &simple)
            };
            Some(result.0)
        }
        UPDATED | WM_SETFOCUS => {
            if let Some(root) = provider.root() {
                root.editor.replace(editor(port));
                let listening = unsafe { UiaClientsAreListening() }.as_bool();
                raise(&root, message == WM_SETFOCUS, listening);
                provider.heard.replace(listening.then_some(root));
            }
            (message == UPDATED).then_some(0)
        }
        _ => None,
    }
}

impl Drop for Provider {
    fn drop(&mut self) {
        let root = self.root();
        self.heard.take();
        if let Some(root) = root {
            root.watch.notify(0);
            root.tx.take();
            let provider = root.to_interface::<IRawElementProviderSimple>();
            unsafe {
                let _ = UiaDisconnectProvider(&provider);
            }
        }
    }
}

#[implement(
    IRawElementProviderSimple,
    IRawElementProviderFragment,
    IRawElementProviderFragmentRoot,
    IRawElementProviderHwndOverride,
    Agile = false
)]
struct Root {
    hwnd: HWND,
    watch: Watch,
    targets: Targets,
    /// None once the window has gone.
    tx: RefCell<Option<Sender<Message>>>,
    previous: RefCell<Arc<Tree>>,
    /// Openings that have appeared in the accessible tree, including those now covered.
    exposed: RefCell<std::collections::HashSet<Id>>,
    editor: RefCell<Option<Editor>>,
}

#[implement(
    IRawElementProviderSimple,
    IRawElementProviderFragment,
    IInvokeProvider,
    IToggleProvider,
    ISelectionItemProvider,
    IExpandCollapseProvider,
    IValueProvider,
    IRangeValueProvider,
    IScrollProvider,
    IScrollItemProvider,
    IWindowProvider,
    Agile = false
)]
struct Node {
    root: ComObject<Root>,
    id: Id,
    closing: bool,
}

/// The window over the focused field.
#[derive(Clone)]
pub(crate) struct Editor {
    pub window: HWND,
    pub node: u32,
    /// None for a password, whose text no client reads.
    pub text: Option<IRawElementProviderSimple>,
}

fn editor(port: &Port) -> Option<Editor> {
    #[cfg(feature = "fields")]
    return port.children.editor();
    #[cfg(not(feature = "fields"))]
    None.filter(|_| port.hwnd.is_null())
}

fn code(code: u32) -> Error {
    HRESULT(code as i32).into()
}

fn retired() -> Error {
    code(UIA_E_ELEMENTNOTAVAILABLE)
}

fn options() -> ProviderOptions {
    ProviderOptions_ServerSideProvider | ProviderOptions_UseComThreading
}

impl Root {
    fn tree(&self) -> Result<Arc<Tree>> {
        self.live()?;
        Ok(self.watch.tree())
    }

    fn live(&self) -> Result<()> {
        self.tx.borrow().is_some().then_some(()).ok_or_else(retired)
    }

    /// The window has the keyboard, or its editor has it.
    fn active(&self) -> bool {
        let focus = unsafe { GetFocus() };
        let editor = self.editor.borrow();
        let ours = focus == self.hwnd.0 || editor.as_ref().is_some_and(|e| e.window.0 == focus);
        ours && unsafe { GetForegroundWindow() } == self.hwnd.0
    }

    fn origin(&self) -> Result<POINT> {
        self.live()?;
        let mut point = POINT::default();
        if unsafe { ClientToScreen(self.hwnd.0, &mut point) } == 0 {
            return Err(retired());
        }
        Ok(point)
    }
}

impl Root_Impl {
    fn node(&self, element: Option<&Element>) -> Result<ComObject<Node>> {
        let id = element.ok_or_else(Error::empty)?.id;
        let root = self.to_object();
        Ok(ComObject::new(Node {
            root,
            id,
            closing: false,
        }))
    }

    fn fragment(&self, element: Option<&Element>) -> Result<IRawElementProviderFragment> {
        Ok(self.node(element)?.to_interface())
    }
}

impl IRawElementProviderSimple_Impl for Root_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        Ok(options())
    }

    fn GetPatternProvider(&self, _: UIA_PATTERN_ID) -> Result<IUnknown> {
        Err(Error::empty())
    }

    fn GetPropertyValue(&self, _: UIA_PROPERTY_ID) -> Result<VARIANT> {
        self.live()?;
        Ok(VARIANT::default())
    }

    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
        self.live()?;
        unsafe { UiaHostProviderFromHwnd(self.hwnd) }
    }
}

impl IRawElementProviderFragment_Impl for Root_Impl {
    fn Navigate(&self, direction: NavigateDirection) -> Result<IRawElementProviderFragment> {
        let tree = self.tree()?;
        let at = match direction {
            d if d == NavigateDirection_FirstChild => tree.roots().next(),
            d if d == NavigateDirection_LastChild => tree.roots().next_back(),
            _ => None,
        };
        self.fragment(at.map(|i| &tree.items[i as usize]))
    }

    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
        Ok(null_mut())
    }

    fn BoundingRectangle(&self) -> Result<UiaRect> {
        Ok(UiaRect::default())
    }

    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> {
        Ok(null_mut())
    }

    fn SetFocus(&self) -> Result<()> {
        self.live()
    }

    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> {
        Ok(self.to_interface())
    }
}

impl IRawElementProviderFragmentRoot_Impl for Root_Impl {
    fn ElementProviderFromPoint(&self, x: f64, y: f64) -> Result<IRawElementProviderFragment> {
        let origin = self.origin()?;
        let inside = |at: f64, from: i32| (at - f64::from(from)).floor() as i32;
        let tree = self.tree()?;
        self.fragment(tree.hit(inside(x, origin.x), inside(y, origin.y)))
    }

    fn GetFocus(&self) -> Result<IRawElementProviderFragment> {
        let tree = self.tree()?;
        self.fragment(tree.items.iter().find(|e| e.focused && self.active()))
    }
}

/// A client that finds the editor's window gets the field in the tree. The window of an `iframe`
/// needs this too: without it, that window is also the page's sibling, and the tree has no end.
impl IRawElementProviderHwndOverride_Impl for Root_Impl {
    fn GetOverrideProviderForHwnd(&self, hwnd: HWND) -> Result<IRawElementProviderSimple> {
        let tree = self.tree()?;
        let editor = self.editor.borrow().clone().filter(|e| e.window == hwnd);
        let node = editor.map(|e| e.node);
        #[cfg(feature = "web")]
        let node = node.or_else(|| super::frames::node(self.hwnd, hwnd));
        let element = tree.items.iter().find(|e| Some(e.id.node) == node);
        Ok(self.node(element)?.to_interface())
    }
}

impl Node {
    fn read<T>(&self, f: impl FnOnce(&Element, &Tree) -> T) -> Result<T> {
        let tree = self.root.tree()?;
        let element = tree.at(self.id).ok_or_else(retired)?;
        Ok(f(element, &tree))
    }

    fn act(&self, action: Action) -> Result<()> {
        let uses = !matches!(action, Action::Show);
        if uses && !self.read(|e, _| e.enabled)? {
            return Err(code(UIA_E_ELEMENTNOTENABLED));
        }
        #[cfg(feature = "copy-text")]
        let press = action == Action::Press;
        #[cfg_attr(not(feature = "copy-text"), allow(unused_mut))]
        let mut message = self.root.targets.act(self.id, action);
        // A press in a window in the background cannot reach the clipboard.
        #[cfg(feature = "copy-text")]
        if press && self.root.active() {
            message.press = Some(self.root.targets.copies.lock().unwrap().interval());
        }
        let channel = self.root.tx.borrow();
        let tx = channel.as_ref().ok_or_else(retired)?;
        let busy = |_| code(UIA_E_INVALIDOPERATION);
        tx.try_send(message).map_err(busy)
    }

    /// The editor, when it is over this field.
    fn editor(&self) -> Option<Editor> {
        let editor = self.root.editor.borrow().clone()?;
        (editor.node == self.id.node).then_some(editor)
    }

    fn range(&self, part: usize) -> Result<f64> {
        match self.read(|e, _| (e.kind, e.range))? {
            (_, None) => Err(retired()),
            (Kind::Progress, _) if part >= 3 => Ok(f64::NAN),
            (_, Some(values)) => Ok(values[part]),
        }
    }

    fn state(&self, bits: u32) -> Result<bool> {
        self.read(|e, _| e.state & bits != 0)
    }
}

impl Node_Impl {
    fn pattern<T: Interface>(&self) -> Result<IUnknown>
    where
        Node_Impl: windows_core::ComObjectInterface<T>,
    {
        self.to_object().to_interface::<T>().cast()
    }
}

impl IRawElementProviderSimple_Impl for Node_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        // The place of an `iframe` is that of its element, and not that of its window. Without
        // this, UI Automation goes from one to the other without end and keeps this thread busy.
        let page = self.read(|e, _| e.kind == Kind::Page);
        Ok(match page {
            Ok(true) => options() | ProviderOptions_OverrideProvider,
            _ => options(),
        })
    }

    #[allow(non_upper_case_globals)]
    fn GetPatternProvider(&self, id: UIA_PATTERN_ID) -> Result<IUnknown> {
        let (kind, bits, ranged) = self.read(|e, _| (e.kind, e.state, e.range.is_some()))?;
        let folds = bits & (state::EXPANDED | state::COLLAPSED) != 0;
        match (id, kind) {
            // The editor knows the caret, the selection and the composition.
            (UIA_TextPatternId | UIA_TextPattern2Id | UIA_TextEditPatternId, _) => {
                let text = self.editor().and_then(|e| e.text);
                unsafe { text.ok_or_else(Error::empty)?.GetPatternProvider(id) }
            }
            (UIA_InvokePatternId, Kind::Button | Kind::Link) => self.pattern::<IInvokeProvider>(),
            (UIA_WindowPatternId, Kind::Dialog) if self.id.opening != 0 => {
                self.pattern::<IWindowProvider>()
            }
            (UIA_TogglePatternId, Kind::Toggle) => self.pattern::<IToggleProvider>(),
            (UIA_SelectionItemPatternId, Kind::Tab | Kind::Radio) => {
                self.pattern::<ISelectionItemProvider>()
            }
            (UIA_ExpandCollapsePatternId, _) if kind == Kind::Choice || folds && kind.presses() => {
                self.pattern::<IExpandCollapseProvider>()
            }
            (UIA_ValuePatternId, Kind::Field { secure: false } | Kind::Choice) => {
                self.pattern::<IValueProvider>()
            }
            (UIA_RangeValuePatternId, _) if ranged => self.pattern::<IRangeValueProvider>(),
            (UIA_ScrollPatternId, _) if self.read(|e, _| e.scroll.is_some())? => {
                self.pattern::<IScrollProvider>()
            }
            (UIA_ScrollItemPatternId, _) => self.pattern::<IScrollItemProvider>(),
            _ => Err(Error::empty()),
        }
    }

    #[allow(non_upper_case_globals)]
    fn GetPropertyValue(&self, id: UIA_PROPERTY_ID) -> Result<VARIANT> {
        self.read(|e, tree| match id {
            UIA_ControlTypePropertyId => control(e.kind).0.into(),
            #[cfg(feature = "web")]
            UIA_NamePropertyId if e.kind == Kind::Page => {
                let says = super::frames::says(self.root.hwnd, self.id.node);
                let parts = [e.name.as_str(), &says];
                let parts = parts.into_iter().filter(|part| !part.is_empty());
                BSTR::from(parts.collect::<Vec<_>>().join(": ")).into()
            }
            UIA_NamePropertyId => BSTR::from(e.name.as_str()).into(),
            UIA_FullDescriptionPropertyId if !e.description.is_empty() => {
                BSTR::from(e.description.as_str()).into()
            }
            UIA_AcceleratorKeyPropertyId => match &e.keys {
                Some(keys) => BSTR::from(keys.as_str()).into(),
                None => VARIANT::default(),
            },
            UIA_IsControlElementPropertyId | UIA_IsContentElementPropertyId => true.into(),
            UIA_IsEnabledPropertyId => e.enabled.into(),
            UIA_IsKeyboardFocusablePropertyId => e.focusable.into(),
            UIA_HasKeyboardFocusPropertyId => (e.focused && self.root.active()).into(),
            UIA_IsOffscreenPropertyId => e.bounds.is_empty().into(),
            UIA_IsPasswordPropertyId => (e.kind == Kind::Field { secure: true }).into(),
            UIA_IsDialogPropertyId => (e.kind == Kind::Dialog).into(),
            UIA_HeadingLevelPropertyId => match e.kind {
                Kind::Heading(level) => (HeadingLevel_None.0 + i32::from(level)).into(),
                _ => VARIANT::default(),
            },
            UIA_LiveSettingPropertyId => live(e).0.into(),
            UIA_PositionInSetPropertyId | UIA_SizeOfSetPropertyId => match (e.kind, e.parent) {
                (Kind::Row, Some(list)) => {
                    let rows = &tree.items[list as usize].children;
                    let place = rows.iter().position(|&i| tree.items[i as usize].id == e.id);
                    let first = id == UIA_PositionInSetPropertyId;
                    let value = if first {
                        place.map_or(0, |i| i + 1)
                    } else {
                        rows.len()
                    };
                    (value as i32).into()
                }
                _ => VARIANT::default(),
            },
            _ => VARIANT::default(),
        })
    }

    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
        // The document is what the frame's own window has.
        #[cfg(feature = "web")]
        if self.read(|e, _| e.kind == Kind::Page)? {
            let window = super::frames::window(self.root.hwnd, self.id.node)?;
            return unsafe { UiaHostProviderFromHwnd(window) };
        }
        // Naming the editor's window here makes Windows look for the field
        // inside itself. The root maps that window to this element instead.
        Err(Error::empty())
    }
}

fn control(kind: Kind) -> UIA_CONTROLTYPE_ID {
    match kind {
        Kind::Text | Kind::Heading(_) => UIA_TextControlTypeId,
        Kind::Button => UIA_ButtonControlTypeId,
        Kind::Link => UIA_HyperlinkControlTypeId,
        Kind::Tab => UIA_TabItemControlTypeId,
        Kind::Radio => UIA_RadioButtonControlTypeId,
        Kind::Toggle => UIA_CheckBoxControlTypeId,
        Kind::Image => UIA_ImageControlTypeId,
        Kind::Field { .. } => UIA_EditControlTypeId,
        Kind::Progress => UIA_ProgressBarControlTypeId,
        Kind::Slider => UIA_SliderControlTypeId,
        Kind::Choice => UIA_ComboBoxControlTypeId,
        Kind::List => UIA_ListControlTypeId,
        Kind::Row => UIA_ListItemControlTypeId,
        Kind::Dialog => UIA_WindowControlTypeId,
        Kind::Scroller | Kind::Page => UIA_PaneControlTypeId,
        Kind::Group => UIA_GroupControlTypeId,
    }
}

fn live(e: &Element) -> LiveSetting {
    match e.state {
        s if s & state::LIVEASSERTIVE != 0 => Assertive,
        s if s & state::LIVEPOLITE != 0 => Polite,
        _ => Off,
    }
}

impl IRawElementProviderFragment_Impl for Node_Impl {
    fn Navigate(&self, direction: NavigateDirection) -> Result<IRawElementProviderFragment> {
        let tree = self.root.tree()?;
        // UI Automation walks to the root to match a subtree listener after removal.
        if self.closing && direction == NavigateDirection_Parent {
            return Ok(self.root.to_interface());
        }
        let at = tree.place(self.id).ok_or_else(retired)?;
        let element = &tree.items[at as usize];
        if direction == NavigateDirection_Parent && element.parent.is_none() {
            return Ok(self.root.to_interface());
        }
        let beside = |step: isize| {
            let roots: Vec<u32>;
            let all = match element.parent {
                Some(parent) => &tree.items[parent as usize].children,
                None => {
                    roots = tree.roots().collect();
                    &roots
                }
            };
            let i = all.binary_search(&at).ok()?;
            all.get(i.checked_add_signed(step)?).copied()
        };
        let next = match direction {
            d if d == NavigateDirection_Parent => element.parent,
            d if d == NavigateDirection_FirstChild => element.children.first().copied(),
            d if d == NavigateDirection_LastChild => element.children.last().copied(),
            d if d == NavigateDirection_NextSibling => beside(1),
            d if d == NavigateDirection_PreviousSibling => beside(-1),
            _ => None,
        };
        let id = tree.items[next.ok_or_else(Error::empty)? as usize].id;
        let root = self.root.clone();
        Ok(ComObject::new(Node {
            root,
            id,
            closing: false,
        })
        .to_interface())
    }

    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
        let id = self.id;
        let (low, high) = (id.session as u32, (id.session >> 32) as u32);
        let parts = [
            UiaAppendRuntimeId,
            id.node,
            id.generation,
            low,
            high,
            id.opening as u32,
            (id.opening >> 32) as u32,
        ];
        let parts = if id.opening == 0 {
            &parts[..5]
        } else {
            &parts[..]
        };
        unsafe {
            let ids = SafeArrayCreateVector(VT_I4, 0, parts.len() as u32);
            if ids.is_null() {
                return Err(E_OUTOFMEMORY.into());
            }
            for (i, part) in parts.iter().enumerate() {
                let part = std::ptr::from_ref(part).cast();
                if let Err(error) = SafeArrayPutElement(ids, &(i as i32), part) {
                    let _ = SafeArrayDestroy(ids);
                    return Err(error);
                }
            }
            Ok(ids)
        }
    }

    fn BoundingRectangle(&self) -> Result<UiaRect> {
        let origin = self.root.origin()?;
        self.read(|e, _| match e.bounds.is_empty() {
            true => UiaRect::default(),
            false => UiaRect {
                left: f64::from(origin.x + e.bounds.x),
                top: f64::from(origin.y + e.bounds.y),
                width: f64::from(e.bounds.w),
                height: f64::from(e.bounds.h),
            },
        })
    }

    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> {
        Ok(null_mut())
    }

    fn SetFocus(&self) -> Result<()> {
        self.act(Action::Focus)
    }

    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> {
        Ok(self.root.to_interface())
    }
}

impl Node {
    fn dialog(&self) -> Result<()> {
        self.read(|e, _| e.kind == Kind::Dialog && e.id.opening != 0)?
            .then_some(())
            .ok_or_else(retired)
    }
}

impl IWindowProvider_Impl for Node_Impl {
    fn Close(&self) -> Result<()> {
        self.dialog()?;
        self.act(Action::CloseDialog)
    }

    fn SetVisualState(&self, state: WindowVisualState) -> Result<()> {
        self.dialog()?;
        if state != WindowVisualState_Normal {
            return Err(code(UIA_E_INVALIDOPERATION));
        }
        Ok(())
    }

    fn WaitForInputIdle(&self, _: i32) -> Result<BOOL> {
        // A painted dialog has no separate message loop. Publication makes it ready.
        self.dialog()?;
        Ok(true.into())
    }

    fn CanMaximize(&self) -> Result<BOOL> {
        self.dialog()?;
        Ok(false.into())
    }

    fn CanMinimize(&self) -> Result<BOOL> {
        self.dialog()?;
        Ok(false.into())
    }

    fn IsModal(&self) -> Result<BOOL> {
        self.dialog()?;
        Ok(true.into())
    }

    fn IsTopmost(&self) -> Result<BOOL> {
        self.dialog()?;
        Ok(false.into())
    }

    fn WindowVisualState(&self) -> Result<WindowVisualState> {
        self.dialog()?;
        Ok(WindowVisualState_Normal)
    }

    fn WindowInteractionState(&self) -> Result<WindowInteractionState> {
        self.dialog()?;
        Ok(WindowInteractionState_ReadyForUserInteraction)
    }
}

impl IInvokeProvider_Impl for Node_Impl {
    fn Invoke(&self) -> Result<()> {
        self.act(Action::Press)?;
        if unsafe { UiaClientsAreListening() }.as_bool() {
            let element = self.to_object().to_interface::<IRawElementProviderSimple>();
            unsafe {
                let _ = UiaRaiseAutomationEvent(&element, UIA_Invoke_InvokedEventId);
            }
        }
        Ok(())
    }
}

impl IToggleProvider_Impl for Node_Impl {
    fn Toggle(&self) -> Result<()> {
        self.act(Action::Press)
    }

    fn ToggleState(&self) -> Result<ToggleState> {
        Ok(match self.state(state::CHECKED)? {
            true => ToggleState_On,
            false => ToggleState_Off,
        })
    }
}

impl ISelectionItemProvider_Impl for Node_Impl {
    fn Select(&self) -> Result<()> {
        self.act(Action::Press)
    }

    fn AddToSelection(&self) -> Result<()> {
        Err(code(UIA_E_INVALIDOPERATION))
    }

    fn RemoveFromSelection(&self) -> Result<()> {
        Err(code(UIA_E_INVALIDOPERATION))
    }

    fn IsSelected(&self) -> Result<BOOL> {
        Ok(self.state(state::SELECTED | state::CHECKED)?.into())
    }

    fn SelectionContainer(&self) -> Result<IRawElementProviderSimple> {
        Err(Error::empty())
    }
}

impl Node_Impl {
    /// Whether this select's menu is open.
    fn lists(&self) -> bool {
        #[cfg(feature = "controls")]
        return self.root.targets.options.lock().unwrap().lists(self.id);
        #[cfg(not(feature = "controls"))]
        false
    }

    fn fold(&self, open: bool) -> Result<()> {
        let expanded = self.state(state::EXPANDED)?;
        if self.lists() {
            // This thread owns the menu.
            if !open {
                unsafe { EndMenu() };
            }
            return Ok(());
        }
        match expanded == open {
            true => Ok(()),
            false => self.act(Action::Press),
        }
    }
}

impl IExpandCollapseProvider_Impl for Node_Impl {
    fn Expand(&self) -> Result<()> {
        self.fold(true)
    }

    fn Collapse(&self) -> Result<()> {
        self.fold(false)
    }

    fn ExpandCollapseState(&self) -> Result<ExpandCollapseState> {
        Ok(match self.state(state::EXPANDED)? || self.lists() {
            true => ExpandCollapseState_Expanded,
            false => ExpandCollapseState_Collapsed,
        })
    }
}

impl IValueProvider_Impl for Node_Impl {
    fn SetValue(&self, text: &PCWSTR) -> Result<()> {
        // SAFETY: UI Automation passes a terminated string or null.
        let text = match text.is_null() {
            true => String::new(),
            false => unsafe { text.to_string() }.map_err(|_| E_INVALIDARG)?,
        };
        if text.contains(['\r', '\n']) && !self.read(|e, _| e.multiline)? {
            return Err(E_INVALIDARG.into());
        }
        self.act(Action::Write(text))
    }

    fn Value(&self) -> Result<BSTR> {
        self.read(|e, _| BSTR::from(e.value.as_deref().unwrap_or_default()))
    }

    fn IsReadOnly(&self) -> Result<BOOL> {
        self.read(|e, _| (!e.enabled || e.read_only).into())
    }
}

impl IRangeValueProvider_Impl for Node_Impl {
    fn SetValue(&self, value: f64) -> Result<()> {
        match self.read(|e, _| (e.kind, e.range))? {
            (Kind::Slider, Some([_, min, max, ..])) if (min..=max).contains(&value) => {
                self.act(Action::Slide(value))
            }
            (Kind::Slider, Some(_)) => Err(E_INVALIDARG.into()),
            _ => Err(code(UIA_E_INVALIDOPERATION)),
        }
    }

    fn Value(&self) -> Result<f64> {
        self.range(0)
    }

    fn IsReadOnly(&self) -> Result<BOOL> {
        self.read(|e, _| (!e.enabled || e.kind != Kind::Slider).into())
    }

    fn Maximum(&self) -> Result<f64> {
        self.range(2)
    }

    fn Minimum(&self) -> Result<f64> {
        self.range(1)
    }

    fn LargeChange(&self) -> Result<f64> {
        self.range(4)
    }

    fn SmallChange(&self) -> Result<f64> {
        self.range(3)
    }
}

impl Node {
    fn pane(&self) -> Result<[Scroll; 2]> {
        self.read(|e, _| e.scroll)?.ok_or_else(retired)
    }

    fn scroll(&self, moves: [Option<Movement>; 2]) -> Result<()> {
        for (axis, motion) in self.pane()?.into_iter().zip(moves) {
            if motion.is_some() && axis.position.is_none() {
                return Err(code(UIA_E_INVALIDOPERATION));
            }
        }
        self.act(Action::Scroll(moves))
    }
}

impl Scroll {
    fn percent(self) -> f64 {
        self.position.unwrap_or(UIA_ScrollPatternNoScroll)
    }
}

#[allow(non_upper_case_globals)]
impl IScrollProvider_Impl for Node_Impl {
    fn Scroll(&self, x: ScrollAmount, y: ScrollAmount) -> Result<()> {
        let step = |amount| match amount {
            ScrollAmount_NoAmount => Ok(None),
            ScrollAmount_SmallIncrement => Ok(Some(Movement::Line(1.))),
            ScrollAmount_SmallDecrement => Ok(Some(Movement::Line(-1.))),
            ScrollAmount_LargeIncrement => Ok(Some(Movement::Page(1.))),
            ScrollAmount_LargeDecrement => Ok(Some(Movement::Page(-1.))),
            _ => Err(Error::from(E_INVALIDARG)),
        };
        self.scroll([step(x)?, step(y)?])
    }

    fn SetScrollPercent(&self, x: f64, y: f64) -> Result<()> {
        let set = |p| match p {
            UIA_ScrollPatternNoScroll => Ok(None),
            0.0..=100.0 => Ok(Some(Movement::Percent(p))),
            _ => Err(Error::from(E_INVALIDARG)),
        };
        self.scroll([set(x)?, set(y)?])
    }

    fn HorizontalScrollPercent(&self) -> Result<f64> {
        Ok(self.pane()?[0].percent())
    }

    fn VerticalScrollPercent(&self) -> Result<f64> {
        Ok(self.pane()?[1].percent())
    }

    fn HorizontalViewSize(&self) -> Result<f64> {
        Ok(self.pane()?[0].view)
    }

    fn VerticalViewSize(&self) -> Result<f64> {
        Ok(self.pane()?[1].view)
    }

    fn HorizontallyScrollable(&self) -> Result<BOOL> {
        Ok(self.pane()?[0].position.is_some().into())
    }

    fn VerticallyScrollable(&self) -> Result<BOOL> {
        Ok(self.pane()?[1].position.is_some().into())
    }
}

impl IScrollItemProvider_Impl for Node_Impl {
    fn ScrollIntoView(&self) -> Result<()> {
        self.act(Action::Show)
    }
}

/// Tell the clients what the new frame changed.
fn raise(root: &ComObject<Root>, active: bool, listening: bool) {
    let tree = root.watch.tree();
    let previous = root.previous.replace(tree.clone());
    let mut exposed = root.exposed.borrow_mut();
    let closed: Vec<_> = previous
        .dialogs
        .iter()
        .copied()
        .filter(|id| !tree.dialogs.contains(id) && exposed.remove(id))
        .collect();
    let opened = tree
        .dialogs
        .last()
        .copied()
        .filter(|&id| tree.at(id).is_some() && exposed.insert(id));
    drop(exposed);
    if !listening {
        return;
    }
    for id in closed {
        let node = ComObject::new(Node {
            root: root.clone(),
            id,
            closing: true,
        });
        let element = node.to_interface::<IRawElementProviderSimple>();
        unsafe {
            let _ = UiaRaiseAutomationEvent(&element, UIA_Window_WindowClosedEventId);
        }
    }
    let ids = |tree: &Tree| tree.items.iter().map(|e| e.id).collect::<Vec<_>>();
    if ids(&tree) != ids(&previous) {
        let window = root.to_interface::<IRawElementProviderSimple>();
        let kind = StructureChangeType_ChildrenInvalidated;
        unsafe {
            let _ = UiaRaiseStructureChangedEvent(&window, kind, null_mut(), 0);
        }
    }
    for e in &tree.items {
        let last = previous.at(e.id);
        if !active && last == Some(e) {
            continue;
        }
        let id = e.id;
        let node = ComObject::new(Node {
            root: root.clone(),
            id,
            closing: false,
        });
        let element = node.to_interface::<IRawElementProviderSimple>();
        let event = |id| unsafe {
            let _ = UiaRaiseAutomationEvent(&element, id);
        };
        let turned = |property, from: VARIANT, to: VARIANT| unsafe {
            let _ = UiaRaiseAutomationPropertyChangedEvent(&element, property, &from, &to);
        };
        if opened == Some(id) {
            event(UIA_Window_WindowOpenedEventId);
        }
        // Windows reports the focus of the editor's own window.
        if e.focused && node.editor().is_none() && root.active() {
            if active || !last.is_some_and(|p| p.focused) {
                event(UIA_AutomationFocusChangedEventId);
            }
        }
        let spoken = last.is_none_or(|p| p.name != e.name);
        if spoken && live(e) != Off && !e.name.is_empty() {
            event(UIA_LiveRegionChangedEventId);
        }
        let Some(p) = last else {
            continue;
        };
        let words = |s: &str| VARIANT::from(BSTR::from(s));
        if let (Some(before), Some(after)) = (p.scroll, e.scroll) {
            let properties = [
                (
                    UIA_ScrollHorizontalScrollPercentPropertyId,
                    UIA_ScrollHorizontalViewSizePropertyId,
                    UIA_ScrollHorizontallyScrollablePropertyId,
                ),
                (
                    UIA_ScrollVerticalScrollPercentPropertyId,
                    UIA_ScrollVerticalViewSizePropertyId,
                    UIA_ScrollVerticallyScrollablePropertyId,
                ),
            ];
            for ((old, new), (position, view, enabled)) in
                before.into_iter().zip(after).zip(properties)
            {
                if old.position != new.position {
                    turned(position, old.percent().into(), new.percent().into());
                }
                if old.view != new.view {
                    turned(view, old.view.into(), new.view.into());
                }
                let (was, now) = (old.position.is_some(), new.position.is_some());
                if was != now {
                    turned(enabled, was.into(), now.into());
                }
            }
        }
        if p.name != e.name {
            turned(UIA_NamePropertyId, words(&p.name), words(&e.name));
        }
        if p.description != e.description {
            let (from, to) = (words(&p.description), words(&e.description));
            turned(UIA_FullDescriptionPropertyId, from, to);
        }
        if let (Some(from), Some(to)) = (&p.value, &e.value) {
            // The editor reports what a person types in it.
            if from != to && node.editor().is_none() {
                turned(UIA_ValueValuePropertyId, words(from), words(to));
            }
        }
        if let (Some([from, ..]), Some([to, ..])) = (p.range, e.range) {
            if from != to {
                turned(UIA_RangeValueValuePropertyId, from.into(), to.into());
            }
        }
        if p.enabled != e.enabled {
            turned(UIA_IsEnabledPropertyId, p.enabled.into(), e.enabled.into());
        }
        let on = |e: &Element, bits| e.state & bits != 0;
        for (kind, bits, property) in [
            (
                Kind::Toggle,
                state::CHECKED,
                UIA_ToggleToggleStatePropertyId,
            ),
            (
                Kind::Tab,
                state::SELECTED,
                UIA_SelectionItemIsSelectedPropertyId,
            ),
            (
                Kind::Radio,
                state::SELECTED | state::CHECKED,
                UIA_SelectionItemIsSelectedPropertyId,
            ),
        ] {
            let (from, to) = (on(p, bits), on(e, bits));
            if e.kind == kind && from != to {
                match kind {
                    Kind::Toggle => turned(property, i32::from(from).into(), i32::from(to).into()),
                    _ => turned(property, from.into(), to.into()),
                }
            }
        }
        if on(p, state::EXPANDED) != on(e, state::EXPANDED) {
            let fold = |open: bool| VARIANT::from(i32::from(open));
            let (from, to) = (on(p, state::EXPANDED), on(e, state::EXPANDED));
            let property = UIA_ExpandCollapseExpandCollapseStatePropertyId;
            turned(property, fold(from), fold(to));
        }
    }
}
