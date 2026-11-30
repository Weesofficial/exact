//! A node with `draggable` dragged out of the app on Android (LLP 1094.000
//! D7): a finger held on it for the long-press time asks the reader for the
//! platform's drag, `View.startDragAndDrop`, with what the node's admitted
//! `dataTransfer…` props carry. The reader builds the drag and its shadow;
//! the presenter names the node, its box and the data, each file as the
//! node names it (a shipped `assets/…` name or an `app:/` path), which the
//! reader resolves as it does a `video`'s, with the name it is offered under
//! (D14).
use super::*;
use exact_kernel::NodeKey;

/// A dragged file (LLP 1094.000 D14): the entry the node names it by, and
/// the name a destination is offered for it, the entry's own unless the
/// node's `dataTransferNames` gives one at its place.
#[derive(Debug, Clone, PartialEq)]
pub struct DragFile {
    /// A shipped `assets/…` name or an `app:/` path.
    pub entry: String,
    /// The name a destination is offered.
    pub name: String,
}

/// What the reader drags: the node's box and the finger's point in the
/// view's pixels, whether an assistive service started it, then its text,
/// url, files, formatted text and pictures, and the lift's number, by which
/// the reader says when the platform began and ended it (LLP 1094.000 D16).
#[derive(Debug, Clone, PartialEq)]
pub struct DragOut {
    /// The node.
    pub node: ViewId,
    /// Its box (x, y, width, height) in the view's pixels.
    pub rect: [i32; 4],
    /// The finger, in the view's pixels.
    pub at: [i32; 2],
    /// An assistive service started it, with no finger on the view
    /// (`DRAG_FLAG_ACCESSIBILITY_ACTION`).
    pub service: bool,
    /// `text`, empty for none.
    pub text: String,
    /// `url`, empty for none.
    pub url: String,
    /// Each file as the node names it, with the name it is offered under.
    pub files: Vec<DragFile>,
    /// The formatted text's canonical form, its colour roles as the app
    /// shows them now (LLP 1094.000 D19), empty for none.
    pub html: String,
    /// The pictures the formatted text shows while `files` are empty.
    pub pictures: Vec<String>,
    /// The lift's number.
    pub lift: u32,
}

impl DragOut {
    /// The words the reader reads: the node, the box, the point, 1 for a
    /// service's drag, the text, the url, the files' count and each file's
    /// entry and name, the formatted text, the pictures' count and each
    /// picture, then the lift's number.
    pub(super) fn encode(&self, out: &mut Vec<i32>) {
        out.push(self.node as i32);
        out.extend(self.rect);
        out.extend(self.at);
        out.push(i32::from(self.service));
        requests::string(out, &self.text);
        requests::string(out, &self.url);
        out.push(self.files.len() as i32);
        for file in &self.files {
            requests::string(out, &file.entry);
            requests::string(out, &file.name);
        }
        requests::string(out, &self.html);
        out.push(self.pictures.len() as i32);
        for picture in &self.pictures {
            requests::string(out, picture);
        }
        out.push(self.lift as i32);
    }
}

impl<D: exact_runner::DataSource> Presenter<D> {
    /// The node a long press at (`x`, `y`) would drag: the innermost one
    /// carrying `draggable=true` from the hit up, unless a disabled node, a
    /// text field or a control that follows a finger (a slider, a switch, a
    /// date or time) comes first, which keeps its contact (LLP 1094.000 D8),
    /// as UIKit's do on iOS. A button, a checkbox or a progress bar is a
    /// press or a picture: a rested finger on it lifts the node around it.
    pub(in crate::presenter) fn drag_source_at(&mut self, x: f32, y: f32) -> Option<ViewId> {
        use exact_kernel::ControlKind as Kind;
        if !self.lifts() || self.page_inert() {
            return None;
        }
        let hit = self.hit(x, y)?;
        let kernel = self.host.kernel();
        let mut at = kernel.node(hit);
        while let Some(node) = at {
            if node.props.bool(PropId::Disabled) == Some(true) {
                return None;
            }
            if node.props.bool(PropId::Draggable) == Some(true) {
                return Some(node.id);
            }
            let follows = matches!(
                Kind::of(node.node_type, node.props),
                Some(Kind::Range | Kind::Switch | Kind::Date | Kind::Time | Kind::DateTimeLocal)
            );
            if node.node_type == NodeType::TextInput || follows {
                return None;
            }
            at = node.parent.and_then(|parent| kernel.node(parent));
        }
        None
    }

    /// The held finger moving on past the platform's touch slop after its
    /// long press opened a node's menu: the menu closes and the node's drag
    /// lifts, as a held app icon's and Chrome's held image's do (LLP
    /// 1094.000 §7 item 6). An alert its `contextmenu` opened stays, and so
    /// does the menu of a node that carries nothing now. The slop is the
    /// reader's: a move past it along either axis. Whether it lifted.
    pub(in crate::presenter) fn lift_moved(&mut self, x: f32, y: f32, now_ms: f64) -> bool {
        let Some((source, x0, y0)) = self.top.lift else {
            return false;
        };
        if f64::from((x - x0).abs().max((y - y0).abs())) <= self.slop {
            return false;
        }
        self.top.lift = None;
        if self.dismissible_alert().is_some() || !self.lifts() {
            return false;
        }
        let Some(drag) = self.drag_of(source, x, y, false) else {
            return false;
        };
        match self.surface().map(|shown| shown.kind) {
            Some(top::SurfaceKind::Menu) => self.close_surface(now_ms),
            Some(_) => return false,
            None => {}
        }
        self.ask_drag(drag, (x, y), now_ms);
        true
    }

    /// The node a long press at (`x`, `y`) drags now: the one
    /// [`Self::drag_source_at`] finds, when it carries something. The reader
    /// asks it before the press, to learn whether exact2 will take it.
    pub(in crate::presenter) fn lift_source_at(&mut self, x: f32, y: f32) -> Option<ViewId> {
        let source = self.drag_source_at(x, y)?;
        let kernel = self.host.kernel();
        kernel
            .node(source)
            .filter(|node| Self::drags(node))
            .map(|node| node.id)
    }

    /// Whether this host lifts drags: a shell serves the presenter's
    /// requests, and no agent drives it, whose `tree` says what a drag
    /// would carry (LLP 1094.000 D10) and which lifts none, as on the Mac.
    pub(in crate::presenter) fn lifts(&self) -> bool {
        self.serves_requests() && !self.agent && !exact_runner::agent::carried()
    }

    /// Whether a held press on `node` lifts a drag: it says `draggable` and
    /// carries something. An assistive service starts it by the node's
    /// action (LLP 1094.000 D9).
    pub(in crate::presenter) fn drags(node: &exact_kernel::NodeRef<'_>) -> bool {
        node.props.bool(PropId::Draggable) == Some(true)
            && [
                PropId::DataTransferText,
                PropId::DataTransferUrl,
                PropId::DataTransferFiles,
            ]
            .into_iter()
            .any(|prop| node.props.str(prop).is_some_and(|value| !value.is_empty()))
    }

    /// An assistive service's drag of `id`, held at its middle.
    pub(in crate::presenter) fn access_drag(&mut self, id: ViewId, now_ms: f64) -> bool {
        let Some(painted) = self.box_of(id) else {
            return false;
        };
        let (x, y) = painted.center();
        self.drag_out(id, x, y, now_ms, true)
    }

    /// Whether `inner` lies strictly inside `outer` in the authored tree.
    pub(in crate::presenter) fn inside(&self, inner: ViewId, outer: ViewId) -> bool {
        let kernel = self.host.kernel();
        let mut at = kernel.node(inner).and_then(|node| node.parent);
        while let Some(id) = at {
            if id == outer {
                return true;
            }
            at = kernel.node(id).and_then(|node| node.parent);
        }
        false
    }

    /// The reader's drag of `id`, held at (`x`, `y`), by a finger or by an
    /// assistive `service`: asked when the node carries something now.
    /// Whether it was asked.
    pub(in crate::presenter) fn drag_out(
        &mut self,
        id: ViewId,
        x: f32,
        y: f32,
        now_ms: f64,
        service: bool,
    ) -> bool {
        if !self.lifts() {
            return false;
        }
        let Some(drag) = self.drag_of(id, x, y, service) else {
            return false;
        };
        self.ask_drag(drag, (x, y), now_ms);
        true
    }

    /// The reader's drag, held at `at`, asked: the finger is the drag's now,
    /// so nothing it is over presses or scrolls.
    fn ask_drag(&mut self, mut drag: DragOut, at: (f32, f32), now_ms: f64) {
        drag.lift = self.lift_asked(drag.node, at);
        if let Err(e) = self.pointer_cancel(now_ms) {
            self.host.log(e);
        }
        self.request(Request::Drag(drag));
    }

    /// The drag of `id` held at (`x`, `y`): its box as it shows, within its
    /// clip (a card a scroller cuts off is dragged as its shown part).
    fn drag_of(&mut self, id: ViewId, x: f32, y: f32, service: bool) -> Option<DragOut> {
        let rect = self.shown_box(id)?;
        let Carried {
            text,
            url,
            files,
            html,
            pictures,
        } = self.carried_values(id);
        if text.is_empty() && url.is_empty() && files.is_empty() {
            return None;
        }
        let scale = self.brush.scale;
        let px = |v: f32| (v * scale).round() as i32;
        Some(DragOut {
            node: id,
            rect: [px(rect.0), px(rect.1), px(rect.2), px(rect.3)],
            at: [px(x), px(y)],
            service,
            text,
            url,
            files,
            html,
            pictures,
            lift: 0,
        })
    }
}

impl<D: exact_runner::DataSource> Presenter<D> {
    /// What `id` carries: its `text`, its `url`, each of its files with the
    /// name it is offered under, its formatted text with each colour role as
    /// the node shows it now (LLP 1094.000 D19), and its pictures.
    fn carried_values(&self, id: ViewId) -> Carried {
        let props = |prop| {
            self.host
                .kernel()
                .node(id)
                .and_then(|node| node.props.str(prop))
                .unwrap_or_default()
                .to_string()
        };
        let names = props(PropId::DataTransferNames);
        let mut names = names.split('\n');
        let files = props(PropId::DataTransferFiles)
            .split('\n')
            .filter(|entry| !entry.is_empty())
            .map(|entry| {
                let own = entry.rsplit('/').next().unwrap_or(entry);
                let name = names.next().filter(|name| !name.is_empty()).unwrap_or(own);
                DragFile {
                    entry: entry.to_string(),
                    name: name.to_string(),
                }
            })
            .collect();
        let dark = self.dark_at(id);
        let html = exact_plan::resolve_html_roles(&props(PropId::DataTransferHtml), &mut |token| {
            let role = exact_kernel::style::roles::role(token)?;
            let c = exact_kernel::ColorValue::Role(role).resolve(dark);
            Some(format!("#{:08x}", c.0))
        });
        let pictures = props(PropId::DataTransferPictures)
            .split('\n')
            .filter(|entry| !entry.is_empty())
            .map(str::to_string)
            .collect();
        Carried {
            text: props(PropId::DataTransferText),
            url: props(PropId::DataTransferUrl),
            files,
            html,
            pictures,
        }
    }

    /// `id`'s box as it shows, in points: within its clip, so a card a
    /// scroller cuts off is dragged as its shown part.
    fn shown_box(&mut self, id: ViewId) -> Option<(f32, f32, f32, f32)> {
        self.box_of(id).as_ref().map(clipped)
    }
}

/// What a node carries, as a drag hands it on.
struct Carried {
    text: String,
    url: String,
    files: Vec<DragFile>,
    html: String,
    pictures: Vec<String>,
}

/// A desktop host that lifts a mouse's drags (LLP 1094.000 D13): which of
/// D1's values it offers, and what it does with a lift, answering whether
/// it took it.
pub struct Lifter {
    /// The values the host offers; a node carrying none of them is not a
    /// source there.
    pub offers: Offers,
    /// Take a lift; false leaves the contact as if nothing had armed.
    pub lift: Box<dyn FnMut(Lift) -> bool>,
}

/// Which of D1's values a host's drag offers.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Offers {
    /// `text`.
    pub text: bool,
    /// `url`.
    pub url: bool,
    /// `files`.
    pub files: bool,
    /// `html`, with `pictures` (LLP 1094.000 D19).
    pub html: bool,
}

impl Offers {
    /// The node props that hold what a host offers.
    fn props(self) -> impl Iterator<Item = PropId> {
        [
            (self.text, PropId::DataTransferText),
            (self.url, PropId::DataTransferUrl),
            (self.files, PropId::DataTransferFiles),
            (self.html, PropId::DataTransferHtml),
        ]
        .into_iter()
        .filter_map(|(offered, prop)| offered.then_some(prop))
    }
}

/// What a desktop host lifts by the mouse (LLP 1094.000 D13): the values it
/// offers from what the node carries, its picture as the frame showed it,
/// and where the press held it in that picture, in the window's logical
/// coordinates.
pub struct Lift {
    /// The lift's number, by which the host says when the platform began
    /// and ended it (LLP 1094.000 D16).
    pub id: u32,
    /// `text`, empty for none or when not offered.
    pub text: String,
    /// `url`, empty for none or when not offered.
    pub url: String,
    /// Each file as the node names it, with the name it is offered under,
    /// none when not offered.
    pub files: Vec<DragFile>,
    /// The formatted text's canonical form, its colour roles as the app
    /// shows them now, empty for none or when not offered (LLP 1094.000 D19).
    pub html: String,
    /// The pictures the formatted text shows while `files` are empty.
    pub pictures: Vec<String>,
    /// The generation whose shipped files `files` names, pinned at the lift
    /// (LLP 1094.000 D3).
    pub assets: crate::image::Assets,
    /// The session's own files, which `files`' `app:/` entries are read
    /// through, as the lift found them pinned (LLP 1094.000 D3).
    #[cfg(any(target_os = "linux", windows))]
    pub app: Option<crate::picker::AppFiles>,
    /// The node's box, within its clip, cut from the frame last shown.
    pub picture: Option<LiftPicture>,
    /// The press, relative to the picture's top left.
    pub hotspot: (f32, f32),
}

/// A lifted node's pixels: premultiplied RGBA rows, `scale` pixels a point.
pub struct LiftPicture {
    /// Its width in pixels.
    pub width: u32,
    /// Its height in pixels.
    pub height: u32,
    /// The frame's pixels a point.
    pub scale: f32,
    /// Its rows, top first.
    pub rgba: Vec<u8>,
}

impl<D: exact_runner::DataSource> Presenter<D> {
    /// Hand the drags a mouse lifts to `lifter`, the desktop host's own
    /// (LLP 1094.000 D13, D20); none lifts nothing by the mouse.
    pub fn set_lifter(&mut self, lifter: Option<Lifter>) {
        self.lifter = lifter;
        self.shown = None;
    }

    /// Update the mouse drag threshold in logical points (e.g. from Windows'
    /// `SM_CXDRAG`/`SM_CYDRAG`, LLP 1094.000 D20).
    #[cfg(windows)]
    pub fn set_drag_slop(&mut self, slop: f64) {
        if slop.is_finite() && slop > 0.0 {
            self.slop = slop;
        }
    }

    /// The node a mouse press on `hit` arms, and a digest of what it offers
    /// (LLP 1094.000 D13): the innermost node that drags a value the host
    /// offers, unless a
    /// disabled or inert node, a text input, a control, a link or a node
    /// that hears `press` comes first, each of which takes a mouse press
    /// itself (LLP 1057.001 rule 3), as AppKit's views do.
    pub(in crate::presenter) fn mouse_lift(&self, hit: NodeKey) -> Option<(NodeKey, u64)> {
        let offers = self.lifter.as_ref()?.offers;
        if self.agent || exact_runner::agent::carried() || self.page_inert() {
            return None;
        }
        let kernel = self.host.kernel();
        let mut at = kernel.node_by_key(hit);
        while let Some(node) = at {
            if node.props.bool(PropId::Disabled) == Some(true) || !self.input_live(node.key) {
                return None;
            }
            let offered = |prop| {
                node.props
                    .str(prop)
                    .is_some_and(|value: &str| !value.is_empty())
            };
            // A source hidden by `visibility` lifts nothing, as the Mac's checks
            if node.props.bool(PropId::Draggable) == Some(true) && offers.props().any(offered) {
                return crate::paint::paints(kernel, node.id, None)
                    .then(|| (node.key, Self::carried(&node, offers)));
            }
            let presses = node.props.link().is_some()
                || exact_kernel::ControlKind::of(node.node_type, node.props).is_some()
                || self
                    .host
                    .runner()
                    .handlers_of(node.id)
                    .contains(&EventKind::Press);
            if node.node_type == NodeType::TextInput || presses {
                return None;
            }
            at = node.parent.and_then(|parent| kernel.node(parent));
        }
        None
    }

    /// A digest of what `node` carries that the host offers, to tell at the
    /// lift whether it changed since the press.
    fn carried(node: &exact_kernel::NodeRef<'_>, offers: Offers) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut digest = std::collections::hash_map::DefaultHasher::new();
        for prop in offers.props() {
            node.props.str(prop).hash(&mut digest);
        }
        if offers.files {
            node.props.str(PropId::DataTransferNames).hash(&mut digest);
        }
        if offers.html {
            node.props
                .str(PropId::DataTransferPictures)
                .hash(&mut digest);
        }
        digest.finish()
    }

    /// Lift `source`, armed at the press on `hit` carrying `carried`, held
    /// at `origin`, if the press still arms it as the Mac checks: the hit
    /// still mounted, the search from it finding the same source carrying
    /// the same, painted. Whether the host took it.
    pub(in crate::presenter) fn mouse_lifts(
        &mut self,
        hit: Option<NodeKey>,
        source: NodeKey,
        carried: u64,
        origin: (f32, f32),
        now_ms: f64,
    ) -> bool {
        let Some(mut lift) = self.mouse_lift_of(hit, source, carried, origin) else {
            return false;
        };
        let Some(id) = self.host.kernel().node_by_key(source).map(|node| node.id) else {
            return false;
        };
        let number = self.lift_asked(id, origin);
        lift.id = number;
        let Some(lifter) = self.lifter.as_mut() else {
            return false;
        };
        if !(lifter.lift)(lift) {
            self.drag_in.lifting.retain(|s| s.id != number);
            return false;
        }
        if let Err(e) = self.pointer_cancel(now_ms) {
            self.host.log(e);
        }
        true
    }

    pub(in crate::presenter) fn mouse_lift_of(
        &mut self,
        hit: Option<NodeKey>,
        source: NodeKey,
        carried: u64,
        origin: (f32, f32),
    ) -> Option<Lift> {
        if self.mouse_lift(hit?)? != (source, carried) {
            return None;
        }
        let id = self.host.kernel().node_by_key(source)?.id;
        // The values are the source's now; the picture is the frame's, when
        // it showed the source
        let carried = self.carried_values(id);
        let (picture, hotspot) = self.icon_of(id, origin);
        let offers = self.lifter.as_ref()?.offers;
        Some(Lift {
            id: 0,
            text: if offers.text {
                carried.text
            } else {
                String::new()
            },
            url: if offers.url {
                carried.url
            } else {
                String::new()
            },
            files: if offers.files {
                carried.files
            } else {
                Vec::new()
            },
            html: if offers.html {
                carried.html
            } else {
                String::new()
            },
            pictures: if offers.html {
                carried.pictures
            } else {
                Vec::new()
            },
            assets: self.assets.clone(),
            #[cfg(any(target_os = "linux", windows))]
            app: self.host.app_files(),
            picture,
            hotspot,
        })
    }

    /// `id`'s picture held at `origin`, and the press relative to it: its
    /// box, within its clip and the frame, cut from the pixels of the frame
    /// last shown, whose boxes and scale they are. None when that frame did
    /// not show the source: no box, a `visibility` or a transparent subtree
    /// that hid it, or no whole pixel of it.
    pub(in crate::presenter) fn icon_of(
        &mut self,
        id: ViewId,
        origin: (f32, f32),
    ) -> (Option<LiftPicture>, (f32, f32)) {
        // The box by the node's identity among the frame's own, whatever the
        // tree has done since
        let painted = self.boxes.iter().find(|b| b.id == id).filter(|b| b.visible);
        let rect = painted.map(clipped);
        let cut = rect
            .zip(self.shown.as_ref())
            .and_then(|(rect, (pixels, scale))| crop(pixels, *scale, rect));
        #[cfg(windows)]
        let cut = cut.or_else(|| {
            if self.shown.is_some() || rect.is_none() {
                return None;
            }
            let pixels = self.frame_with_canvas_tick(crate::paint::FrameTarget::Pixels, false)?;
            let rect = self
                .boxes
                .iter()
                .find(|b| b.id == id)
                .filter(|b| b.visible)
                .map(clipped)?;
            crop(&pixels, self.brush.scale, rect)
        });
        match cut {
            Some((picture, corner)) => (Some(picture), (origin.0 - corner.0, origin.1 - corner.1)),
            None => (None, (0., 0.)),
        }
    }

    /// Keep the frame `pixels` shown at `scale`, for a lift's picture, while
    /// the plan has a node that drags and a host lifts by the mouse.
    pub(crate) fn keep_shown(&mut self, pixels: Option<&Arc<Pixmap>>, scale: f32) {
        let drags = self.lifter.is_some()
            && *self.plan_drags.get_or_insert_with(|| {
                exact_runner::uses(self.host.runner().plan()).has(exact_runner::Capability::DragOut)
            });
        self.shown = pixels
            .filter(|_| drags)
            .map(|pixels| (pixels.clone(), scale));
    }
}

/// `painted`'s box within its clip, in points.
fn clipped(painted: &crate::paint::PaintedBox) -> (f32, f32, f32, f32) {
    let rect = painted.rect;
    let Some(clip) = painted.clip else {
        return rect;
    };
    let (left, top) = (rect.0.max(clip.0), rect.1.max(clip.1));
    let right = (rect.0 + rect.2).min(clip.0 + clip.2);
    let bottom = (rect.1 + rect.3).min(clip.1 + clip.3);
    (left, top, (right - left).max(0.), (bottom - top).max(0.))
}

/// The pixels of `pixmap`, drawn `scale` pixels a point, within `rect` (in
/// points) and the frame, its edges rounded to whole pixels, and that cut's
/// corner in points; none when no whole pixel of it shows.
fn crop(
    pixmap: &Pixmap,
    scale: f32,
    rect: (f32, f32, f32, f32),
) -> Option<(LiftPicture, (f32, f32))> {
    let (width, height) = (pixmap.width() as usize, pixmap.height() as usize);
    let edge = |v: f32, most: usize| ((v * scale).round().max(0.) as usize).min(most);
    let (left, right) = (edge(rect.0, width), edge(rect.0 + rect.2, width));
    let (top, bottom) = (edge(rect.1, height), edge(rect.1 + rect.3, height));
    if right <= left || bottom <= top {
        return None;
    }
    let (stride, data) = (width * 4, pixmap.data());
    let mut rgba = Vec::with_capacity((right - left) * (bottom - top) * 4);
    for row in top..bottom {
        rgba.extend_from_slice(&data[row * stride + left * 4..row * stride + right * 4]);
    }
    let picture = LiftPicture {
        width: (right - left) as u32,
        height: (bottom - top) as u32,
        scale,
        rgba,
    };
    Some((picture, (left as f32 / scale, top as f32 / scale)))
}
