//! Static and live attribute rows share their element scope and value printer.
pub(crate) use super::nodes::Target;
use crate::control_emission::{choose, pick};
use crate::events::Template;
use crate::expr::{lower, Scope};
use crate::plan::Plan;
use crate::sanitize::UrlSink;
use exact_kernel_style::{NodeType, PropId, PropValue};
use std::fmt::{Display, Write};

#[path = "destructive.rs"]
pub(crate) mod destructive;
#[path = "idref.rs"]
pub(crate) mod idref;
use idref::instance_id;
pub(crate) use idref::MountedIds;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Printer {
    String,
    Number,
    Boolean,
    Presence,
    InversePresence,
    Tokens,
    Reference,
    References,
    Image,
    Media,
    Href,
    Frame,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Disposition {
    Attribute(&'static str, Printer, Target),
    List(&'static str, Printer),
    GroupedRow,
    Text,
    Element,
    Route,
    Metadata(&'static str),
    Elsewhere(&'static str),
    Inert(&'static str),
    Behaviour(&'static str),
    NotYet(&'static str),
}

#[rustfmt::skip]
pub(crate) fn disposition(id: PropId) -> Disposition {
    use Disposition::*;
    use PropId as P;
    let named = |name, tags| Attribute(name, Printer::String, Target::Svg(tags));
    let svg = |tags| named(id.name(), tags);
    let cell = Target::Html(&["th", "td"]);
    let media = Target::Html(&["video", "audio"]);
    match id {
        P::Id => Attribute("id", Printer::String, Target::Any),
        P::TestId => Attribute("data-testid", Printer::String, Target::Any),
        P::Title => Attribute("title", Printer::String, Target::Any),
        P::Lang => Attribute("lang", Printer::String, Target::Any),
        P::AccessibilityRole => Attribute("role", Printer::String, Target::Any),
        P::AccessibilityLabel => Attribute("aria-label", Printer::String, Target::Any),
        P::AccessibilityHint => Attribute("aria-description", Printer::String, Target::Any),
        P::AccessibilityValueText => Attribute("aria-valuetext", Printer::String, Target::Any),
        P::AccessibilityLive => Attribute("aria-live", Printer::String, Target::Any),
        P::AccessibilityPressed => Attribute("aria-pressed", Printer::String, Target::Any),
        P::AccessibilityHasPopup => Attribute("aria-haspopup", Printer::String, Target::Any),
        P::AccessibilityCurrent => Attribute("aria-current", Printer::String, Target::Any),
        P::AccessibilityInvalid => Attribute("aria-invalid", Printer::String, Target::Any),
        P::AccessibilityOrientation => Attribute("aria-orientation", Printer::String, Target::Any),
        P::AccessibilitySort => Attribute("aria-sort", Printer::String, Target::Any),
        P::AccessibilityValueNow => Attribute("aria-valuenow", Printer::String, Target::Any),
        P::AccessibilityValueMin => Attribute("aria-valuemin", Printer::String, Target::Any),
        P::AccessibilityValueMax => Attribute("aria-valuemax", Printer::String, Target::Any),
        P::AccessibilityKeyShortcuts => Attribute("aria-keyshortcuts", Printer::Tokens, Target::Any),
        P::AnchorName => Attribute("data-exact-anchor", Printer::String, Target::Any),
        P::PositionAnchor => Attribute("data-exact-position", Printer::String, Target::Any),
        P::Popover => Attribute("popover", Printer::String, Target::Any),
        P::AccessibilityChecked => Attribute("aria-checked", Printer::Boolean, Target::Any),
        P::AccessibilitySelected => Attribute("aria-selected", Printer::Boolean, Target::Any),
        P::AccessibilityExpanded => Attribute("aria-expanded", Printer::Boolean, Target::Any),
        P::AccessibilityDisabled => Attribute("aria-disabled", Printer::Boolean, Target::Any),
        P::AccessibilityBusy => Attribute("aria-busy", Printer::Boolean, Target::Any),
        P::AccessibilityElementsHidden => Attribute("aria-hidden", Printer::Boolean, Target::Any),
        P::AccessibilityModal => Attribute("aria-modal", Printer::Boolean, Target::Any),
        P::AccessibilityRequired => Attribute("aria-required", Printer::Boolean, Target::Any),
        P::AccessibilityAtomic => Attribute("aria-atomic", Printer::Boolean, Target::Any),
        P::AccessibilityActions => Attribute("aria-actions", Printer::References, Target::Any),
        P::AccessibilityDetails => Attribute("aria-details", Printer::References, Target::Any),
        P::AccessibilitySpeakAs => Attribute("data-exact-speak-as", Printer::String, Target::Any),
        P::AppRegion => Attribute("data-exact-app-region", Printer::String, Target::Any),
        P::AccessibilityControls => Attribute("aria-controls", Printer::References, Target::Any),
        P::AccessibilityDescribedBy => Attribute("aria-describedby", Printer::References, Target::Any),
        P::AccessibilityLabelledBy => Attribute("aria-labelledby", Printer::References, Target::Any),
        P::AccessibilityActiveDescendant => Attribute("aria-activedescendant", Printer::Reference, Target::Any),
        P::Interestfor => Attribute("data-exact-interestfor", Printer::Reference, Target::Any),
        P::Popovertarget => Attribute("popovertarget", Printer::Reference, Target::Button),
        P::Commandfor => Attribute("commandfor", Printer::Reference, Target::Button),
        P::List => Attribute("list", Printer::Reference, Target::Html(&["input"])),
        P::Popovertargetaction => Attribute("popovertargetaction", Printer::String, Target::Button),
        P::Command => Attribute("command", Printer::String, Target::Button),
        P::Closedby => Attribute("closedby", Printer::String, Target::Dialog),
        P::Inert => Attribute("inert", Printer::Presence, Target::Any),
        P::Autofocus => Attribute("autofocus", Printer::Presence, Target::Any),
        P::Disabled => Attribute("disabled", Printer::Presence, Target::Disableable),
        P::Checked => Attribute("checked", Printer::Presence, Target::Input),
        P::Multiple => Attribute("multiple", Printer::Presence, Target::Html(&["input", "select"])),
        P::TabIndex => Attribute("tabindex", Printer::Number, Target::Any),
        P::AccessibilityHeadingLevel => Attribute("aria-level", Printer::Number, Target::Any),
        P::AccessibilityMultiSelectable | P::AccessibilityReadOnly =>
            Attribute(id.widget_aria().unwrap().name, Printer::Boolean, Target::Any),
        P::AccessibilityRoleDescription => Attribute(id.widget_aria().unwrap().name, Printer::String, Target::Any),
        P::AccessibilityPosInSet | P::AccessibilitySetSize | P::AccessibilityRowCount |
        P::AccessibilityColCount | P::AccessibilityRowIndex | P::AccessibilityColIndex =>
            Attribute(id.widget_aria().unwrap().name, Printer::Number, Target::Any),
        P::ImageSource => Attribute("src", Printer::Image, Target::Image),
        P::Decoding => Attribute("decoding", Printer::String, Target::Image),
        P::DefaultSurface => Inert("the browser paints its default popover surface"),
        P::ProgressiveBlurRadius => Elsewhere("a rule sets the radius of the material's layer"),
        P::GlassGroup => Inert("a glass group draws nothing and changes no layout off Apple hosts"),
        P::SafeAreaExtend => Inert("the browser paints the image within its authored box"),
        P::Loading => Attribute("loading", Printer::String, Target::Image),
        P::Fetchpriority => Attribute("fetchpriority", Printer::String, Target::Image),
        P::Placeholder => Attribute("placeholder", Printer::String, Target::Input),
        P::Value => Attribute("value", Printer::String, Target::Value),
        P::Type => Attribute("type", Printer::String, Target::Type),
        P::InputMode => Attribute("inputmode", Printer::String, Target::Html(&["input", "textarea", "div"])),
        P::Autocapitalize => Attribute("autocapitalize", Printer::String, Target::Input),
        P::Autocorrect => Attribute("autocorrect", Printer::String, Target::Input),
        P::Spellcheck => Attribute("spellcheck", Printer::String, Target::Input),
        P::WritingSuggestions => Attribute("writingsuggestions", Printer::String, Target::Input),
        P::DropAccept => Attribute("data-exact-drop", Printer::String, Target::Any),
        P::DropReject => NotYet("the web starts no drags inside the app, so no item can be refused"),
        P::LiftInset | P::LiftRadius | P::LiftBackground =>
            NotYet("link lifts require browser drag delivery"),
        P::Draggable | P::TransferText | P::TransferHtml | P::TransferType | P::TransferData
        | P::TransferPictures | P::TransferFiles | P::TransferNames | P::TransferEffect =>
            NotYet("link transfers require browser drag delivery. Put a button beside the link, such as Move or Copy"),
        P::Springload =>
            Inert("the browser owns drag navigation for ordinary links"),
        P::SearchBarPlacement | P::SearchScopeActivation | P::HidesNavigationBar =>
            Inert("the page shows the authored control"),
        P::SearchResultsPlacement =>
            Inert("the browser lays out the results in the authored tree and exposes aria-controls"),
        P::AcceptsFirstClick => NotYet("Remove `-exact-accepts-first-click` outside macOS."),
        P::AccessibilityAction => NotYet("Remove `-exact-accessibility-action` and keep the visible button."),
        P::ConfirmLeave => NotYet("Replace `-exact-confirm-leave` with a pending move in root state and apply it on Discard."),
        P::NavigationBackDisplay => NotYet("Remove `navigationBackDisplay` outside iOS."),
        P::ListRotor => NotYet("Remove `-exact-rotor` outside iOS."),
        P::TabPlacement => NotYet("Remove `tabPlacement` outside iOS."),
        P::VideoStart => NotYet("Remove `-exact-video-start` on the web. The browser chooses the rendition of a stream."),
        P::VisibilityPriority => NotYet("Remove `-exact-visibility-priority` outside iOS and macOS."),
        P::BarAxis => NotYet("Remove `-exact-bar-axis` outside iOS."),
        P::DeferredGestureEdges => NotYet("Remove `-exact-defer-system-gestures` outside iOS."),
        P::SelectWheel => NotYet("Remove `appearance=\"-exact-wheel\"` to show the menu."),
        P::ListOnly => NotYet("Remove `-exact-list-only` and check the chosen date in the change action. The browser offers listed days as suggestions."),
        P::KeyboardContext => NotYet("Only iOS remembers keyboards by role. Omit `-exact-keyboard-context` on this host."),
        P::KeyboardAccessory => NotYet("Only iOS presents `-exact-keyboard-accessory`. Omit it and put a Done button beside the editor."),
        P::TextAxis =>
            NotYet("only Android wraps an `input` with `-exact-text-axis`; put a `text` with the same value and `overflow-wrap=\"break-word\"` below it"),
        P::Screencapture =>
            NotYet("only Android keeps a window out of screenshots with `screencapture`; put the element under `if page.platform == \"android\":`, and here show the private value only after a press"),
        P::Screenbrightness =>
            NotYet("only Android and standalone iOS apps set the brightness with `screenbrightness`; put the element under `if page.platform == \"android\":` or `if page.platform == \"ios\":`, and here show the code large, dark on white"),
        P::SmartQuotes | P::SmartDashes | P::SmartInsertDelete | P::TextReplacement =>
            Inert("the browser controls text substitutions in its editor"),
        P::Webkitdirectory => Attribute("webkitdirectory", Printer::Presence, Target::Input),
        P::Accept => Attribute("accept", Printer::String, Target::Input),
        P::Min => Attribute("min", Printer::String, Target::Input),
        P::Max => Attribute("max", Printer::String, Target::Value),
        P::Step => Attribute("step", Printer::String, Target::Input),
        P::EnterKeyHint => Attribute("enterkeyhint", Printer::String, Target::Input),
        P::Autocomplete => Attribute("autocomplete", Printer::String, Target::Field),
        P::Name => Attribute("name", Printer::String, Target::FormControl),
        P::Rows => Attribute("rows", Printer::Number, Target::Input),
        P::Maxlength => Attribute("maxlength", Printer::Number, Target::Input),
        P::Target => Attribute("target", Printer::String, Target::Link),
        P::Rel => Attribute("rel", Printer::String, Target::Link),
        P::Href => Attribute("href", Printer::Href, Target::Link),
        P::ViewBox => svg("svg symbol marker pattern"),
        P::PreserveAspectRatio => svg("svg symbol image marker pattern"),
        P::Points => svg("polyline polygon"),
        P::D => svg("path"),
        P::X1 | P::X2 | P::Y1 | P::Y2 => svg("line linearGradient"),
        P::Fx | P::Fy | P::Fr => svg("radialGradient"),
        P::GradientUnits | P::GradientTransform | P::SpreadMethod => svg("linearGradient radialGradient"),
        P::Offset => svg("stop feFuncR feFuncG feFuncB feFuncA"),
        P::ClipPathUnits => svg("clipPath"),
        P::TextX => named("x", "text tspan"),
        P::TextY => named("y", "text tspan"),
        P::TextDx => named("dx", "text tspan"),
        P::TextDy => named("dy", "text tspan"),
        P::MarkerWidth | P::MarkerHeight | P::RefX | P::RefY | P::Orient | P::MarkerUnits => svg("marker"),
        P::MaskUnits | P::MaskContentUnits => svg("mask"),
        P::PatternUnits | P::PatternContentUnits | P::PatternTransform => svg("pattern"),
        P::FilterUnits | P::PrimitiveUnits => svg("filter"),
        P::Fe => Element,
        P::In => svg("feBlend feColorMatrix feComponentTransfer feComposite feConvolveMatrix \
             feDiffuseLighting feDisplacementMap feDropShadow \
             feGaussianBlur feMergeNode feMorphology feOffset feSpecularLighting feTile"),
        P::In2 => svg("feBlend feComposite feDisplacementMap"),
        P::Result => svg("feBlend feColorMatrix feComponentTransfer feComposite feConvolveMatrix \
             feDiffuseLighting feDisplacementMap feDropShadow feFlood \
             feGaussianBlur feMerge feMorphology feOffset feSpecularLighting feTile feTurbulence"),
        P::StdDeviation => svg("feGaussianBlur feDropShadow"),
        P::FeDx => named("dx", "feOffset feDropShadow"),
        P::FeDy => named("dy", "feOffset feDropShadow"),
        P::Operator => svg("feComposite feMorphology"),
        P::K1 | P::K2 | P::K3 | P::K4 => svg("feComposite"),
        P::Mode => svg("feBlend"),
        P::Values => svg("feColorMatrix"),
        P::EdgeMode => svg("feGaussianBlur feConvolveMatrix"),
        P::FeRadius => named("radius", "feMorphology"),
        P::TableValues | P::Slope | P::Intercept | P::Amplitude | P::Exponent => svg("feFuncR feFuncG feFuncB feFuncA"),
        P::BaseFrequency | P::NumOctaves | P::Seed | P::StitchTiles => svg("feTurbulence"),
        P::FeScale => named("scale", "feDisplacementMap"),
        P::XChannelSelector | P::YChannelSelector => svg("feDisplacementMap"),
        P::FeOrder => named("order", "feConvolveMatrix"),
        P::KernelMatrix | P::Divisor | P::Bias | P::TargetX | P::TargetY | P::PreserveAlpha => svg("feConvolveMatrix"),
        P::KernelUnitLength => svg("feConvolveMatrix feDiffuseLighting feSpecularLighting"),
        P::SurfaceScale => svg("feDiffuseLighting feSpecularLighting"),
        P::DiffuseConstant => svg("feDiffuseLighting"),
        P::SpecularConstant => svg("feSpecularLighting"),
        P::SpecularExponent => svg("feSpecularLighting feSpotLight"),
        P::Azimuth | P::Elevation => svg("feDistantLight"),
        P::LightX => named("x", "fePointLight feSpotLight"),
        P::LightY => named("y", "fePointLight feSpotLight"),
        P::LightZ => named("z", "fePointLight feSpotLight"),
        P::PointsAtX | P::PointsAtY | P::PointsAtZ | P::LimitingConeAngle => svg("feSpotLight"),
        P::PathLength => Attribute("pathLength", Printer::Number, Target::Svg("path circle ellipse rect line polyline polygon")),
        P::Text => Text,
        P::Markup => Elsewhere("constant reader pieces lower into ordinary child elements"),
        P::Atoms | P::AtomStyles | P::AtomFaces => Elsewhere("the editor projects atoms over source ranges, and read text draws them as labels"),
        P::Decorations | P::DecorationStyles => Elsewhere("custom highlights paint the ranges of a field's text, and the styled editor draws those that change its letters"),
        P::SemanticTag => Element,
        P::NavigationKey => Route,
        P::NavigationSelectedDetent | P::NavigationDetentRequest | P::NavigationGrabber => Inert("the browser has no native sheet detents or grabber"),
        P::NavigationFullSizeContent => Inert("the browser has no status bar over a sheet"),
        P::NavigationBack => Inert("browser history owns Back; the native bar hint emits no element"),
        P::FocusGuide => Inert("browser focus and activation own the web path; the native focus guide emits no element"),
        P::FontShorthand => Elsewhere("the compiler expands font shorthand into its style rows"),
        P::HeadCanonical | P::HeadDescription | P::HeadEdited | P::HeadImage | P::HeadRobots |
        P::HeadStatus | P::HeadTitle => Metadata("document metadata needs its supported head field projection"),
        P::ViewportFit | P::InteractiveWidget => Elsewhere("the standalone document owns viewport metadata"),
        P::AlertPart => Elsewhere("alert parts supply the dialog label and description"),
        P::TabBarMinimize => Inert("the browser draws the authored tabs without a native tab bar"),
        P::NavigationBar => Inert("the browser presents the author's header, not a platform navigation bar"),
        P::NavigationScroll => Inert("the browser scrolls the author's document; no platform bar follows this scroller"),
        P::DisabledStyled => Elsewhere("a plain button without this mark takes a dimming rule while it is disabled"),
        P::Hatch => Inert("a hatch for other hosts keeps the authored element"),
        P::Scope => Attribute("scope", Printer::String, Target::Html(&["th"])),
        P::ColSpan => Attribute("colspan", Printer::Number, cell),
        P::RowSpan => Attribute("rowspan", Printer::Number, cell),
        P::Editable => Attribute("readonly", Printer::InversePresence, Target::Input),
        P::Datetime => Attribute("data-exact-epoch", Printer::Number, Target::Html(&["time"])),
        P::TimeFormat => Attribute("data-exact-time", Printer::String, Target::Html(&["time"])),
        P::Dataset => Elsewhere("declared data words project to individual HTML attributes"),
        P::NativeId | P::Sandbox => NotYet("this element or compound value needs its browser cases"),
        P::Src => Attribute("src", Printer::Media, Target::Html(&["video", "audio", "source"])),
        P::Poster => Attribute("poster", Printer::Image, Target::Html(&["video"])),
        P::Autoplay => Attribute("autoplay", Printer::Presence, media),
        P::Controls => Attribute("controls", Printer::Presence, media),
        P::Loop => Attribute("loop", Printer::Presence, media),
        P::Muted => Attribute("muted", Printer::Presence, media),
        P::Playsinline => Attribute("playsinline", Printer::Presence, Target::Html(&["video"])),
        P::Disablepictureinpicture => Attribute("disablepictureinpicture", Printer::Presence, media),
        P::Disableremoteplayback => Attribute("disableremoteplayback", Printer::Presence, media),
        P::Preload => Attribute("preload", Printer::String, media),
        P::Crossorigin => Attribute("crossorigin", Printer::String, media),
        P::Controlslist => Attribute("controlslist", Printer::String, media),
        P::Volume | P::PlaybackRate | P::CurrentTime | P::StartTime | P::EndTime | P::Paused | P::PreservesPitch
        | P::PlaybackVisibilityThreshold | P::AudiovisualBackgroundPlaybackPolicy => {
            Elsewhere("the media controller synchronizes live playback properties")
        }
        P::AllowsPictureInPicturePlayback | P::CanStartPictureInPictureAutomaticallyFromInline
        | P::EntersFullScreenWhenPlaybackBegins | P::ExitsFullScreenWhenPlaybackEnds
        | P::ShowsTimecodes | P::AllowsVideoFrameAnalysis | P::RequiresLinearPlayback
        | P::PreferredPeakBitRate | P::PreferredForwardBufferDuration
        | P::AutomaticallyWaitsToMinimizeStalling | P::PreventsDisplaySleepDuringVideoPlayback => {
            Behaviour("platform video player hints have no HTML attribute equivalent on the web")
        }
        P::MediaTitle | P::MediaArtist | P::MediaAlbum | P::MediaArtwork => {
            Elsewhere("the media controller passes them to the system's controls")
        }
        P::Virtualized => List("data-exact-list", Printer::Boolean),
        P::EstimatedItemHeight => List("data-exact-estimate", Printer::Number),
        P::EstimatedItemWidth => Elsewhere("each row that the browser skips in a row list takes it as its width"),
        P::KeepMounted => Elsewhere("windowed rows retain requested keys"),
        P::IntersectMargin => Attribute("data-exact-intersect-margin", Printer::String, Target::Any),
        P::ReachMargin => List("data-exact-margin", Printer::String),
        P::TextReservation => {
            Attribute("data-exact-titles", Printer::String, Target::Html(&["div"]))
        }
        P::ButtonStyle => Inert("native button appearance is supplied by authored CSS on the web"),
        P::Destructive => Attribute("data-destructive", Printer::Boolean, Target::Html(&["button"])),
        P::GroupedRowSeparator => GroupedRow,
        P::ListStyle => Attribute(crate::grouped::LIST, Printer::String, Target::Any),
        P::GroupedAction => Inert("the compiler's sheet places and colours the action as a button row"),
        P::ContextPopover => Attribute("data-exact-context", Printer::String, Target::Any),
        P::ContextPreview => Behaviour("contextPreview needs a context-menu preview controller; use authored dialog content"),
        P::ContextTarget => Behaviour("contextTarget needs a context-menu presenter; use a button and showModal"),
        P::ScrollerStyle => Behaviour("Remove `-exact-scroller-style` to use the browser’s default scrollbars"),
        P::TypeSelect => Behaviour("remove `-exact-type-select` and use visible search text outside macOS workspace tables"),
        P::ContextMagnify => Behaviour("contextMagnify needs native preview gesture ownership; use authored dialog content"),
        P::ToolbarPlacement => Inert("the browser lays out the authored toolbar row where it is written"),
        P::BackgroundMaterial => Behaviour("backgroundMaterial needs material and backdrop compositing; use an authored background-color"),
        P::SwipeContent => Elsewhere("the content of a swipe is the first child of its scroll"),
        P::SwipeLeading => Behaviour("swipeLeading needs a row that starts at the end of its leading actions; use swipeTrailing"),
        P::SwipeTrailing => Attribute(crate::swipes::ATTRIBUTE, Printer::String, Target::Any),
        P::SharedElement => Attribute("data-exact-shared", Printer::String, Target::Any),
        P::MenuRemove => Behaviour("menuRemove needs a menu controller; use authored dialog buttons"),
        P::MenuKeys => Behaviour("menuKeys needs a menu keyboard controller; use authored dialog buttons"),
        P::MenuOrder => Inert("the browser keeps authored menu rows in document order"),
        P::MenuPlacement => Inert("desktop menu placement retains the ordinary button on the web"),
        P::RetainFocus => Attribute("data-exact-retain-focus", Printer::Presence, Target::Any),
        P::HeightDragFor => Inert("the validated target site supplies the drag attachment"),
        P::TransformDragFor => Attribute("data-transformdragfor", Printer::Reference, Target::Any),
        P::ReorderFor => Attribute("data-reorderfor", Printer::String, Target::Any),
        P::ReorderGroup => Attribute("data-reordergroup", Printer::String, Target::Any),
        P::NavigationDetent => Attribute("navigationdetent", Printer::String, Target::Any),
        P::NavigationPresentation => Attribute("navigationpresentation", Printer::String, Target::Any),
        P::LayoutMargins | P::DirectionalLayoutMargins | P::PreservesSuperviewLayoutMargins |
        P::InsetsLayoutMarginsFromSafeArea | P::RespectsSystemMinimumLayoutMargins => Inert("native view margins have no browser counterpart"),
        P::ScrollInsetAdjustment | P::ScrollIndicatorAdjustment | P::ScrollContentInset |
        P::ScrollVerticalIndicatorInsets | P::ScrollHorizontalIndicatorInsets =>
            Inert("the browser owns native scroll and indicator adjustment"),
        P::NavigationSource => Inert("a browser opens the page without growing it out of its source"),
        P::KeyboardDismissMode => Inert("the browser controls software keyboard dismissal during scroll"),
        P::Refreshing => Attribute("data-exact-refreshing", Printer::Boolean, Target::Any),
        P::Orientationlock => Attribute(crate::orientation_lock::ATTRIBUTE, Printer::String, Target::Any),
        P::ImagePlaceholder => Attribute(crate::image_fade::STAND_IN, Printer::Image, Target::Image),
        P::FadeDuration => Attribute(crate::image_fade::FADE, Printer::Number, Target::Image),
        P::MaxZoom => Attribute(crate::scroll_zoom::ATTRIBUTE, Printer::Number, Target::Any),
        P::ListRows => Inert("a browser has no list cell; the rows are drawn as authored"),
        P::ScrollRestoration => Inert("the session of a site with routes reads it"),
        P::ScrollDocument => Attribute("data-exact-scroll-document", Printer::Presence, Target::Any),
        P::ScrollFollowEnd | P::ScrollStart => {
            Inert("a list's window or a scroll's own script reads it, and admission refuses it elsewhere")
        }
        P::ScrollClipMargin => Inert("the page's own rule widens the clip of the scroll it names"),
        P::ShowsScrollIndicator | P::Selectable | P::Focusable | P::ScrollLocked | P::NativeViewModuleName |
        P::NativeViewProps | P::ScrollTop | P::SwipeIndicator |
        P::ScrollLeft | P::EmojiPicker | P::ListItemKey |
        P::InitialItemCount |
        P::NavigationSplit | P::Action |
        P::BitmapWidth | P::BitmapHeight | P::SymbolEffectValue |
        P::SeekbackwardOffset |
        P::SeekforwardOffset | P::ColorSpace | P::ColorType | P::StatusBarStyle | P::StatusBarAnimation |
        P::Wakelock | P::MidiInputs | P::NavigationInitialDetent |
        P::Start | P::End |
        P::Partition | P::MessageOrigins | P::AppleAllowsBackForwardNavigationGestures | P::AppleAllowsMagnification | P::AppleInactiveSchedulingPolicy |
        P::ParagraphDirs | P::NavigationHistory | P::ReturnPresses | P::SystemBarsHidden |
        P::AccessibilityDefaultFocus | P::AccessibilityInputLabels | P::AccessibilityActivationPoint | P::AccessibilityValue | P::ButtonRole | P::NeutralValue | P::EnabledMin | P::EnabledMax | P::SliderThumbless | P::Severity | P::Alpha |
        P::SvgRelativeFontWeight | P::GlassInteractive | P::Tip | P::TipMessage |
        P::TipImage | P::TipDone => Behaviour("this property needs host behaviour beyond an HTML attribute"),
    }
}

pub(crate) fn is_presence(plan: &Plan, site: usize, id: PropId) -> bool {
    matches!(
        written(plan, site, id),
        Some((_, Printer::Presence | Printer::InversePresence))
    )
}

pub(crate) fn editor_scope(control: bool, editable: bool) -> Result<(), String> {
    if control && editable {
        Err("readonly needs a text input or textarea; use disabled on this control".into())
    } else {
        Ok(())
    }
}
pub(crate) fn inert_binding(binding: &exact_plan::BindingsRow) -> bool {
    hatch(binding)
        || (binding.kind == exact_plan::BindingKind::Prop
            && (binding.id == PropId::FocusGuide as u16
                || binding.id == PropId::GlassGroup as u16
                || binding.id == PropId::ListRows as u16
                || binding.id == PropId::ToolbarPlacement as u16
                || binding.id == PropId::HidesNavigationBar as u16
                || binding.id == PropId::KeyboardDismissMode as u16
                || binding.id == PropId::ScrollRestoration as u16
                || binding.id == PropId::ScrollStart as u16
                || binding.id == PropId::ScrollFollowEnd as u16
                || binding.id == PropId::ScrollClipMargin as u16
                || exact_kernel_style::safe_area::SCROLL_PROPERTIES
                    .iter()
                    .chain(&exact_kernel_style::safe_area::MARGIN_PROPERTIES)
                    .any(|&prop| binding.id == prop as u16)))
}

pub(crate) fn hatch(binding: &exact_plan::BindingsRow) -> bool {
    binding.kind == exact_plan::BindingKind::Prop && binding.id == PropId::Hatch as u16
}

pub(crate) use crate::events::dataset;

#[path = "data_names.rs"]
mod data_names;
pub(crate) use data_names::{data_name, ACTIVE_SITE_WORD};

#[path = "paint_parts.rs"]
mod paint_parts;
pub(crate) use paint_parts::{
    fills_slider, install_rules, part_rule, pressable_reset, slider_paint, surface_paint,
    SCRIPT_ROOT,
};

pub(crate) fn omitted(plan: &Plan, site: usize, id: PropId, value: &str) -> bool {
    match written(plan, site, id) {
        Some((_, Printer::Presence)) => value == "false",
        Some((_, Printer::InversePresence)) => value == "true",
        _ => false,
    }
}
/// Compare with the last request, since user scrolling changes the DOM value. The browser places
/// a page that it reloads or opens at a part, also when the first patch meets the printed box
/// without an adoption, and a covered page moves no window.
///
/// A new scroller starts at its offsets, whatever its `scroll-behavior`. A slide from 0 would also
/// displace the next jump: Chromium adds a frame of a slide to a jump made before the slide's first
/// `scroll` event. Both axes move in one `scrollTo`, because a second one ends the slide of the first.
/// The next frame of another smooth scroll can move this scroller too, so it is placed again there
/// (`gliding` in `focus-turn.js`).
pub(crate) fn scroll_offsets(plan: &Plan) -> String {
    let source = concat!("\n", include_str!("scroll-offsets.js"));
    crate::page_scroll::select(plan, "page", source)
}

pub(crate) fn offsets(plan: &Plan) -> bool {
    use crate::grouped::is_prop;
    plan.view_bindings()
        .any(|b| is_prop(&b, PropId::ScrollTop) || is_prop(&b, PropId::ScrollLeft))
}

fn state_attribute(node: &exact_plan::NodesRow, binding: &exact_plan::BindingsRow) -> bool {
    paint_parts::is_material(binding)
        || binding.kind == exact_plan::BindingKind::Prop
            && (PropId::from_wire(binding.id)
                .is_some_and(|id| id == PropId::AccessibilityRole || id.widget_aria().is_some())
                || matches!(
                    NodeType::from_wire(node.node_type),
                    Some(NodeType::SvgFilter | NodeType::SvgFe)
                )
                || binding.id == PropId::Rows as u16 && node.node_type == NodeType::Text as u8)
}

/// The document's markup already holds everything this binding can show.
pub(crate) fn fixed_markup(
    plan: &Plan,
    node: &exact_plan::NodesRow,
    binding: &exact_plan::BindingsRow,
) -> bool {
    inert_binding(binding)
        || dataset(binding)
        || crate::bindings::fixed_style(plan, binding)
        || state_attribute(node, binding)
            && !crate::active::reads_changing_state(plan, binding.expr)
}

pub(crate) fn live(plan: &Plan) -> bool {
    offsets(plan)
        || plan.view_nodes().any(|(id, node)| {
            artwork::redraws(plan, id, &node)
                || crate::plan::bindings(plan, &node).any(|b| {
                    (b.kind == exact_plan::BindingKind::Prop
                        && matches!(
                            PropId::from_wire(b.id),
                            Some(PropId::Editable | PropId::RetainFocus)
                        )
                        && crate::active::reads_state(plan, b.expr))
                        || state_attribute(&node, &b)
                            && crate::active::reads_changing_state(plan, b.expr)
                        || (dataset(&b) && crate::active::depends(plan, b.expr))
                })
        })
}

/// An attribute that only this element has for the property.
fn own_attribute(id: PropId, tag: &str) -> Option<(&'static str, Printer)> {
    match (id, tag) {
        (PropId::AccessibilityLabel, "optgroup") => Some(("label", Printer::String)),
        (PropId::Checked, "option") => Some(("selected", Printer::Presence)),
        _ => crate::disclosure::attribute(id, tag),
    }
}

fn row(id: PropId, tag: &str, namespace: &str) -> Result<(&'static str, Printer), String> {
    if namespace == super::nodes::HTML && matches!(tag, "iframe" | "exact-preview") {
        match id {
            PropId::Src if tag == "iframe" => return Ok(("src", Printer::Frame)),
            // `preview.js` reads the source as written.
            PropId::Src => return Ok(("src", Printer::String)),
            PropId::Sandbox => return Ok(("sandbox", Printer::String)),
            _ => {}
        }
    }
    if let Some(row) = own_attribute(id, tag) {
        return Ok(row);
    }
    match disposition(id) {
        Disposition::List(name, printer)
            if matches!(tag, "div" | "ul" | "ol") && namespace == super::nodes::HTML =>
        {
            Ok((name, printer))
        }
        Disposition::Attribute(name, printer, target) if target.accepts(tag, namespace) => {
            Ok((name, printer))
        }
        Disposition::Attribute(..) if id == PropId::Disabled => Err(format!(
            "property disabled is not supported on {tag}. Put it on a form control or use `fieldset` to disable a group."
        )),
        Disposition::Attribute(..) => Err(format!(
            "property {} is not supported on {tag}; use its declared element",
            id.name()
        )),
        Disposition::Behaviour(why) | Disposition::NotYet(why) | Disposition::Metadata(why) => {
            Err(format!("property {} projection: {why}", id.name()))
        }
        _ => Err(format!(
            "property {} needs its structural projection",
            id.name()
        )),
    }
}

pub(crate) fn html_attribute(name: &str, text: &str) -> String {
    format!(" {name}=\"{}\"", super::escape(text))
}

fn inert(id: PropId) -> bool {
    matches!(
        disposition(id),
        Disposition::Elsewhere(_) | Disposition::Inert(_)
    )
}

/// The compiler marks an option with two lines for the native menus. HTML shows both on one.
fn unprinted(id: PropId, tag: &str) -> bool {
    inert(id) || id == PropId::Rows && tag == "option"
}

/// HTML has no `rel` on a button. The compiler accepts one there only with `role="tab"`.
fn search_tab(id: PropId, tag: &str, rel: &str) -> bool {
    id == PropId::Rel && tag == "button" && exact_core_plan::rel_search(rel)
}

pub(crate) fn attribute(
    plan: Option<&Plan>,
    id: PropId,
    value: &PropValue,
    tag: &str,
    namespace: &str,
) -> Result<String, String> {
    if matches!(id, PropId::ScrollTop | PropId::ScrollLeft) && plan.is_some() {
        return Ok(String::new());
    }
    if paint_parts::MATERIAL.contains(&id) {
        return paint_parts::material_attribute(plan, id, value, tag);
    }
    if id == PropId::Dataset {
        return crate::expr::dataset::attributes(plan, value, &mut String::new());
    }
    if unprinted(id, tag)
        || id == PropId::ScrollDocument && value.as_bool() == Some(false)
        || value.as_str().is_some_and(|rel| search_tab(id, tag, rel))
    {
        return Ok(String::new());
    }
    let (name, printer) = row(id, tag, namespace)?;
    let bad = || format!("property {} needs a {printer:?} value", id.name());
    let text = match printer {
        Printer::Presence | Printer::InversePresence => {
            return match value.as_bool() {
                Some(v) if v == (printer == Printer::Presence) => Ok(format!(" {name}")),
                Some(_) => Ok(String::new()),
                None => Err(bad()),
            }
        }
        Printer::Boolean => value.as_bool().ok_or_else(bad)?.to_string(),
        Printer::Number => match value {
            PropValue::Int(n) => n.to_string(),
            PropValue::Float(n) if n.is_finite() => n.to_string(),
            _ => return Err(bad()),
        },
        _ => value.as_str().ok_or_else(bad)?.to_string(),
    };
    if printer == Printer::Media && tag != "source" && text.is_empty() {
        return Ok(String::new());
    }
    let text = printer.static_text(plan, text, namespace)?;
    if id == PropId::AccessibilityKeyShortcuts && text.contains("Mod") {
        if let Some(plan) = plan {
            return Ok(crate::shortcuts::markup(plan, &text));
        }
    }
    Ok(html_attribute(name, &text))
}

impl Printer {
    pub(crate) fn live_text(
        self,
        plan: &Plan,
        value: &str,
        namespace: &str,
    ) -> Result<String, String> {
        if !matches!(
            self,
            Self::Tokens | Self::Image | Self::Media | Self::Href | Self::Frame
        ) {
            return Ok(value.into());
        }
        if let Ok(text) = serde_json::from_str::<String>(value) {
            let text = self.static_text(Some(plan), text, namespace)?;
            return Ok(crate::resource::quote(&text));
        }
        Ok(match self {
            Self::Tokens => format!("String({value}).trim().split(/\\s+/).join(' ')"),
            Self::Image => plan.facts.live_rows.borrow_mut().image(value),
            Self::Media => plan.facts.live_rows.borrow_mut().media(value),
            Self::Href => plan.facts.live_rows.borrow_mut().href(value),
            // Only a literal source has a plain `iframe` (`preview::managed`).
            Self::Frame => value.into(),
            _ => unreachable!(),
        })
    }

    fn static_text(
        self,
        plan: Option<&Plan>,
        text: String,
        namespace: &str,
    ) -> Result<String, String> {
        match self {
            Self::Tokens => return Ok(text.split_ascii_whitespace().collect::<Vec<_>>().join(" ")),
            Self::Href => {
                let sink = if namespace == super::nodes::SVG {
                    UrlSink::SvgHref
                } else {
                    UrlSink::Href
                };
                browser_url(&text, sink)?;
                return Ok(text);
            }
            Self::Frame => return Ok(crate::preview::local_document(&text).unwrap_or(text)),
            Self::Image => image_url(&text)?,
            Self::Media => media_url(&text)?,
            _ => return Ok(text),
        }
        let url = match plan {
            Some(plan) => crate::assets::url_for(plan, &text),
            None => crate::assets::url(&text),
        };
        Ok(url.into_owned())
    }
}

fn is_reference(id: PropId) -> bool {
    matches!(
        disposition(id),
        Disposition::Attribute(_, Printer::Reference | Printer::References, _)
    )
}

/// A live row uses native attribute semantics too. `null` removes a presence
/// attribute, while false ARIA states remain the string `false`.
fn expression(
    plan: &crate::plan::Plan,
    code: exact_plan::Code,
    id: PropId,
    value: &str,
    tag: &str,
    namespace: &str,
) -> Result<String, String> {
    if unprinted(id, tag)
        || id == PropId::ScrollDocument && value == "false"
        || serde_json::from_str::<String>(value).is_ok_and(|rel| search_tab(id, tag, &rel))
    {
        return Ok("...{}".into());
    }
    if id == PropId::Href && namespace == super::nodes::HTML && crate::routes::enabled(plan) {
        use crate::routes;
        if let Ok(raw) = serde_json::from_str::<String>(value) {
            href_url(&raw)?;
            if raw.contains('#') {
                plan.facts.fragment_href.set(true);
            }
            let base = raw.trim_start_matches(' ');
            let href = if base.starts_with(['/', '\\']) && !routes::is_scheme_relative(base) {
                routes::href(plan, &raw)?
            } else {
                return Ok(format!("href:{}", crate::resource::quote(&raw)));
            };
            let mut attrs = format!("href:{}", crate::resource::quote(&href));
            attrs.push_if(
                raw != href && routes::external(plan, &href),
                ",'data-exact-local':1",
            );
            return Ok(attrs);
        }
        plan.facts.route_href.set(true);
        if !plan.facts.fragment_href.get() && routes::fragment_link(plan, code) {
            plan.facts.fragment_href.set(true);
        }
        return Ok(routes::link(plan, code, value).0);
    }
    let (name, printer) = row(id, tag, namespace)?;
    let value = if matches!(printer, Printer::Presence | Printer::InversePresence) {
        let (yes, no) = if printer == Printer::Presence {
            ("\"\"", "null")
        } else {
            ("null", "\"\"")
        };
        match value {
            "true" => yes.into(),
            "false" => no.into(),
            _ => format!("({value}?{yes}:{no})"),
        }
    } else if let Some(attr) = id.widget_aria() {
        match (super::nodes::widget_literal(plan, code), attr.min) {
            (false, Some(min)) => format!(
                "(v=>Number.isInteger(v)&&v>={min}&&v<={}?v:null)({value})",
                i32::MAX
            ),
            (false, None) if printer == Printer::String => {
                format!("(v=>v?.trim()?v:null)({value})")
            }
            _ => value.into(),
        }
    } else {
        printer.live_text(plan, value, namespace)?
    };
    // A browser reports an error for an empty `src`, and none for a player without one. `mediaSync`
    // takes the attribute away from a player that had a file.
    if printer == Printer::Media && tag != "source" && (value == r#""""# || !value.starts_with('"'))
    {
        return Ok(format!("...(v=>v&&{{{name}:v}})({value})"));
    }
    Ok(script_attribute(name, &value))
}

fn script_attribute(name: &str, value: &str) -> String {
    if name.contains('-') {
        format!("'{name}':{value}")
    } else {
        format!("{name}:{value}")
    }
}

/// Sources from app data may name browser network URLs or relative paths.
/// Other schemes require a separate publication policy.
pub(crate) fn image_url(source: &str) -> Result<(), String> {
    if source.starts_with("symbol:") {
        return Err(format!("imageSource {source} has no licensed web symbol asset; supply licensed application SVG art or a browser image URL"));
    }
    browser_url(source, UrlSink::ImageSrc)
}

pub(crate) fn media_url(source: &str) -> Result<(), String> {
    browser_url(source, UrlSink::MediaSrc)
}

pub(crate) fn href_url(source: &str) -> Result<(), String> {
    browser_url(source, UrlSink::Href)
}

fn browser_url(source: &str, sink: UrlSink) -> Result<(), String> {
    crate::sanitize::admit_url_scheme(source, sink, &[]).map_err(|why| {
        let (name, allowed) = match sink {
            UrlSink::ImageSrc => (
                "imageSource",
                "http, https, a raster base64 data:image/* URL, or a relative browser URL",
            ),
            UrlSink::MediaSrc => ("media src", "http, https or a relative browser URL"),
            UrlSink::Href | UrlSink::SvgHref => {
                ("href", "http, https, mailto, tel or a relative browser URL")
            }
        };
        match why {
            crate::sanitize::UrlRefusal::ControlCharacter => {
                format!("{name} contains control characters; use a browser URL")
            }
            _ => format!("{name} scheme in {source:?} is refused; use {allowed}"),
        }
    })
}

pub(crate) fn binding(
    plan: &exact_plan::Plan,
    site: usize,
    id: PropId,
) -> Option<exact_plan::BindingsRow> {
    let node = plan.node(exact_plan::NodesId(site as u32));
    crate::plan::first_prop(plan, &node, id)
}
/// Read direct string operands without lowering. Control admission runs before lowering.
pub(crate) fn direct(plan: &exact_plan::Plan, site: usize, id: PropId) -> Option<&str> {
    crate::plan::literal_string(plan, binding(plan, site, id)?.expr)
}

/// The attribute that a write to the property changes on this element.
pub(crate) fn written(plan: &Plan, site: usize, id: PropId) -> Option<(&'static str, Printer)> {
    let tag = direct(plan, site, PropId::SemanticTag).unwrap_or_default();
    let common = || match disposition(id) {
        Disposition::Attribute(name, printer, _) => Some((name, printer)),
        _ => None,
    };
    own_attribute(id, tag).or_else(common)
}

pub(crate) fn literal(plan: &Plan, site: usize, id: PropId) -> Option<String> {
    // A cached or instrumented derive stays a runtime read in the emitted property.
    let inline = !plan.facts.derive_cache.get() && !plan.facts.development;
    constant(plan, site, id, inline)
}

/// `derives` admits global derives whose bodies are constant.
pub(crate) fn constant(plan: &Plan, site: usize, id: PropId, derives: bool) -> Option<String> {
    let code = binding(plan, site, id)?.expr;
    if let Some(text) = crate::plan::literal_string(plan, code) {
        return Some(text.to_owned());
    }
    // Calls on literal arguments fold to literals too.
    for op in crate::active::walk(plan, vec![code]) {
        use exact_plan::Opcode::*;
        match op.op {
            Str | Number | Bool | Call | Return | BindLocal | LoadLocal | DropLocal => {}
            LoadDerive if derives && plan.derives[op.args[0] as usize].owner.is_none() => {}
            _ => return Option::None,
        }
    }
    crate::bindings::constant_value(plan, code)?
        .as_str()
        .map(str::to_owned)
}

/// A visible password still belongs to the login form.
pub(crate) fn password_type(plan: &Plan, site: usize) -> Result<bool, String> {
    let Some(binding) = binding(plan, site, PropId::Type) else {
        return Ok(false);
    };
    if let Some(value) = literal(plan, site, PropId::Type) {
        return Ok(value.eq_ignore_ascii_case("password"));
    }
    let probe = plan.unselected();
    let mut scope = Scope::at_arm(&probe, plan.node(exact_plan::NodesId(site as u32)).arm);
    scope.finite_items = true;
    let mut password = false;
    crate::expr::finite(&probe, binding.expr, &scope, &mut |value| {
        match value.as_str() {
            Some("password") => password = true,
            Some("text") => {}
            _ => return Err("a changing input type needs text or password in every arm".into()),
        }
        Ok(String::new())
    })?;
    Ok(password)
}

/// Maps internal `link window=` target sentinels lowered onto `PropId::Target`
/// (`LLP 1212.002` D3) to their public `data-route-window` attribute value.
pub(crate) fn exact_link_window(target: &str) -> Option<&'static str> {
    match target {
        "_exact_auto" => Some("auto"),
        "_exact_reuse" => Some("reuse"),
        "_exact_new" => Some("new"),
        _ => None,
    }
}

/// Keep the authored link types when adding `noopener` (LLP 1212.002 D3).
pub(crate) fn merge_noopener(rel: Option<&str>) -> String {
    let mut tokens: Vec<_> = rel.unwrap_or_default().split_ascii_whitespace().collect();
    if !tokens.iter().any(|t| t.eq_ignore_ascii_case("noopener")) {
        tokens.push("noopener");
    }
    tokens.join(" ")
}

pub(crate) fn has_prop(plan: &Plan, site: usize, id: PropId) -> bool {
    binding(plan, site, id).is_some()
}

pub(crate) fn hidden(plan: &Plan, site: usize) -> Option<bool> {
    let binding = binding(plan, site, PropId::AccessibilityElementsHidden)?;
    crate::expr::constant(plan, binding.expr, &Scope::default())?.as_bool()
}

/// Per-site attributes share the same declaration and value printer. References
/// select a lifetime before emission; a repeated target follows its row's key.
#[allow(clippy::too_many_arguments, reason = "Grouping adds a one-use type.")]
pub(crate) fn expression_scoped(
    plan: &crate::plan::Plan,
    site: usize,
    id: PropId,
    code: exact_plan::Code,
    value: &str,
    tag: &str,
    ns: &str,
    scope: &crate::expr::Scope,
    census: &mut crate::census::Census,
    keep: impl FnOnce(&mut crate::census::Census, String) -> Result<String, String>,
) -> Result<String, String> {
    let retained = || keep(census, value.to_owned());
    if matches!(id, PropId::ScrollTop | PropId::ScrollLeft) {
        if value.is_empty() {
            return Ok("...{}".into());
        }
        let expr = retained()?;
        return Ok(if expr.is_empty() {
            "...{}".into()
        } else {
            format!("'{}':{expr}", id.name())
        });
    }
    if matches!(disposition(id), Disposition::GroupedRow) {
        let (name, text) = crate::grouped::row(plan, site, value.parse().ok())?;
        return Ok(format!("'{name}':{}", crate::resource::quote(&text)));
    }
    if paint_parts::MATERIAL.contains(&id) {
        return paint_parts::live_material(plan, site, id, code, scope, tag);
    }
    if tag == "a" && ns == super::nodes::HTML {
        let target_lit = direct(plan, site, PropId::Target);
        let has_rel = has_prop(plan, site, PropId::Rel);
        let window = target_lit.and_then(exact_link_window);
        let blank =
            window.is_some() || target_lit.is_some_and(|t| t.eq_ignore_ascii_case("_blank"));
        if id == PropId::Target {
            if blank {
                let rel = pick(!has_rel, ",rel:'noopener'");
                let mut target = format!("target:'_blank'{rel}");
                if let Some(mode) = window {
                    write!(target, ",'data-route-window':'{mode}'").unwrap();
                }
                return Ok(target);
            }
            if !has_rel && target_lit.is_none() {
                let v = retained()?;
                return Ok(format!(
                    "...((t=>String(t).toLowerCase()==='_blank'?{{target:t,rel:'noopener'}}:{{target:t}})({v}))"
                ));
            }
        }
        if id == PropId::Rel && blank {
            return match serde_json::from_str::<String>(value) {
                Ok(raw) => Ok(format!(
                    "rel:{}",
                    crate::resource::quote(&merge_noopener(Some(&raw)))
                )),
                Err(_) => {
                    let v = retained()?;
                    Ok(format!(
                        "rel:((v)=>/\\bnoopener\\b/i.test(v)?v:(v?v+' ':'')+'noopener')(String({v}??''))"
                    ))
                }
            };
        }
    }
    if id == PropId::ImageSource
        && artwork::dynamic(plan, &plan.node(exact_plan::NodesId(site as u32)))
    {
        plan.facts.live_rows.borrow_mut().symbols = true;
        let alt = pick(
            undescribed(plan, site) && artwork::address(plan, site, code),
            "alt:'',",
        );
        let source = artwork::live_source(plan, site, code, scope, retained()?)?;
        return Ok(format!("{alt}{source}"));
    }
    if id == PropId::ImageSource && tag == "svg" {
        plan.facts.live_rows.borrow_mut().artwork = true;
        let mut attributes = |source: &str| artwork::live(plan, site, source, scope, census);
        if let Ok(source) = serde_json::from_str::<String>(value) {
            return attributes(&source);
        }
        let (choices, _) = crate::expr::finite(plan, code, scope, &mut |value| {
            let source = value
                .as_str()
                .ok_or("a symbol needs a literal image source")?;
            Ok(format!("{{{}}}", attributes(source)?))
        })?;
        return Ok(format!("...({choices})"));
    }
    if is_reference(id) {
        let (name, printer) = row(id, tag, ns)?;
        return idref::expression(plan, site, id, value, name, printer, scope, retained);
    }
    if id == PropId::Id {
        if let Some(name) = idref::repeated_id(plan, site) {
            return Ok(format!("id:{}", instance_id(plan, site, site, &name)));
        }
    }
    if id == PropId::AlertPart {
        let part: String =
            serde_json::from_str(value).map_err(|_| "alertPart needs a compiler literal")?;
        if matches!(part.as_str(), "actions" | "cancel") {
            return Ok("...{}".into());
        }
        let name = idref::alert_id(plan, site)?;
        return Ok(format!("id:{}", instance_id(plan, site, site, &name)));
    }
    if id == PropId::AccessibilityLabel
        && literal(plan, site, PropId::AlertPart).as_deref() == Some("message")
    {
        return Ok("...{}".into());
    }
    let mut value = if inert(id) {
        value.to_owned()
    } else {
        retained()?
    };
    if id == PropId::Id {
        value = idref::field::live(plan, site, value);
    }
    let value = value.as_str();
    if id == PropId::AccessibilityKeyShortcuts {
        if let Some(keys) = crate::shortcuts::live(plan, code, scope, value) {
            return Ok(script_attribute("aria-keyshortcuts", &keys));
        }
    }
    if id == PropId::AccessibilityRole {
        if let Some(role) = crate::press_keys::role_props(plan, site, code, value) {
            return Ok(role);
        }
    }
    let mut out = expression(plan, code, id, value, tag, ns)?;
    if id == PropId::Destructive && tag == "button" && destructive::has_local_color(plan, site) {
        out.push_str(",'data-exact-own-ink':''");
    }
    if id == PropId::AccessibilityRole && value == "\"alertdialog\"" {
        for (attr, target) in alert_targets(plan, site)? {
            let name = idref::alert_id(plan, target)?;
            let target = instance_id(plan, site, target, &name);
            out.push_str(&format!(",'{attr}':{target}"));
        }
    }
    if id == PropId::ImageSource {
        out = image_attributes(plan, site, tag, &out, |out, name, value| {
            write!(out, "{name}:'{value}',").unwrap()
        });
    }
    if id == PropId::AccessibilityLabel && tag == "img" {
        out = out.replacen("'aria-label':", "alt:", 1);
    }
    if id == PropId::AccessibilityLabel
        && tag == "svg"
        && plan.node(exact_plan::NodesId(site as u32)).node_type == NodeType::Image as u8
        && artwork::hide_when_empty(plan, site)
    {
        match serde_json::from_str::<String>(value) {
            Ok(label) if !label.is_empty() => {}
            Ok(_) => out.push_str(",'aria-hidden':true"),
            Err(_) => out.push_str(&format!(",'aria-hidden':({value}==='')")),
        }
    }
    Ok(out)
}

/// Whether an image has no name of its own. The compiler accepts one only where nothing reads it,
/// such as in a named button. HTML asks for an empty `alt` there.
fn undescribed(plan: &Plan, site: usize) -> bool {
    use PropId::*;
    ![
        AccessibilityLabel,
        AccessibilityLabelledBy,
        AccessibilityElementsHidden,
    ]
    .into_iter()
    .any(|id| has_prop(plan, site, id))
}

// An explicit loading hint wins. High priority defaults to eager loading (LLP 1240.006 D2).
fn image_attributes(
    plan: &Plan,
    site: usize,
    tag: &str,
    source: &str,
    attr: impl Fn(&mut String, &str, &dyn Display),
) -> String {
    let mut out = String::with_capacity(source.len() + 64);
    if tag == "img" && undescribed(plan, site) {
        attr(&mut out, "alt", &"");
    }
    if !has_prop(plan, site, PropId::Loading) {
        let high = literal(plan, site, PropId::Fetchpriority).as_deref() == Some("high");
        attr(&mut out, "loading", &choose(high, "eager", "lazy"));
    }
    if !has_prop(plan, site, PropId::Decoding) {
        attr(&mut out, "decoding", &"async");
    }
    if let Some(image) = crate::img_dims::resolve(plan, site, tag) {
        attr(&mut out, "width", &image.dims.0);
        attr(&mut out, "height", &image.dims.1);
    }
    out.push_str(source);
    out
}

/// Record up to 2 visible `fetchpriority="high"` raster image URLs for `<link rel="preload">`.
/// A `fixed` one is literal: a build cannot know an address that state or an answer gives.
pub(crate) fn record_hero_preload(
    plan: &Plan,
    site: usize,
    tag: &str,
    node: &exact_core_engine::SsrNode<'_>,
    fixed: bool,
    preloads: &mut Vec<String>,
) {
    if tag != "img"
        || preloads.len() >= 2
        || node.props.str(PropId::Fetchpriority) != Some("high")
        || fixed && literal(plan, site, PropId::ImageSource).is_none()
    {
        return;
    }
    if let Some(raw) = node
        .props
        .str(PropId::ImageSource)
        .filter(|s| !s.is_empty() && !s.starts_with("symbol:"))
    {
        if image_url(raw).is_ok() {
            let resolved = crate::assets::url_for(plan, raw).into_owned();
            if !preloads.contains(&resolved) {
                preloads.push(resolved);
            }
        }
    }
}

pub(crate) fn dialog(plan: &Plan, node: &exact_plan::NodesRow) -> bool {
    use exact_scene::Role;

    crate::plan::bindings(plan, node).any(|b| {
        if b.kind != exact_plan::BindingKind::Prop {
            return false;
        }
        match PropId::from_wire(b.id) {
            Some(PropId::SemanticTag) => {
                crate::plan::literal_string(plan, b.expr) == Some("dialog")
            }
            Some(PropId::AccessibilityRole) => {
                crate::mode::literal(plan, b.expr).is_some_and(|s| {
                    matches!(
                        Role::authored(&s),
                        Ok(Some(Role::Dialog | Role::Alertdialog))
                    )
                })
            }
            _ => false,
        }
    })
}

fn alert_parts<'a>(
    plan: &'a Plan,
    site: usize,
    part: &'static str,
) -> impl Iterator<Item = usize> + 'a {
    let parent = exact_plan::NodesId(site as u32);
    plan.children(Some(parent), plan.node(parent).arm)
        .0
        .iter()
        .copied()
        .filter(move |&i| literal(plan, i, PropId::AlertPart).as_deref() == Some(part))
}

fn alert_targets(
    plan: &crate::plan::Plan,
    site: usize,
) -> Result<Vec<(&'static str, usize)>, String> {
    let mut out = vec![];
    for (part, attr) in [
        ("title", "aria-labelledby"),
        ("message", "aria-describedby"),
    ] {
        let candidates: Vec<_> = alert_parts(plan, site, part).collect();
        if candidates.len() > 1 {
            return Err(format!(
                "alert {site} has duplicate {part} sites {candidates:?}; keep one marked part"
            ));
        }
        if let Some(&target) = candidates.first() {
            out.push((attr, target));
        }
    }
    Ok(out)
}

pub(crate) fn attribute_at(
    plan: &Plan,
    runner: &exact_core_engine::DevStyleSnapshot,
    node: exact_core_engine::SsrNode<'_>,
    id: PropId,
    value: &PropValue,
    (tag, ns): (&str, &str),
    ids: &mut MountedIds,
) -> Result<String, String> {
    if tag == "input"
        && id == PropId::Type
        && value.as_str() == Some("file")
        && !plan.facts.modules.file_picker
    {
        return Err(super::nodes::FILE_INPUT.into());
    }
    if id == PropId::Atoms {
        return Ok(pick(tag == "textarea", " data-exact-atoms data-exact-editor").into());
    }
    if id == PropId::Value && matches!(tag, "select" | "textarea") {
        return Ok(String::new());
    }
    let (source, path) = runner
        .view_site_path(node.id)
        .ok_or("property has no plan site")?;
    let site = source.0 as usize;
    if id == PropId::DecorationStyles {
        let fonts = crate::decorations::change_letters(plan, site);
        return Ok(pick(fonts, " data-exact-fonts").into());
    }
    if matches!(disposition(id), Disposition::GroupedRow) {
        let (name, text) = crate::grouped::row(plan, site, value.as_bool())?;
        return Ok(html_attribute(name, &text));
    }
    if id == PropId::ImageSource && node.style.mask.has(exact_kernel_style::StyleId::TintColor) {
        return Err(RASTER_TINT.into());
    }
    let target_id = |target: usize, name: &str| -> Result<String, String> {
        if idref::repeated_id(plan, target).is_none() {
            return Ok(name.into());
        }
        let by_site = ids.by_site.get_or_init(|| {
            let mut index = std::collections::BTreeMap::<_, Vec<_>>::new();
            for (view, site, path) in runner.view_sites_all() {
                index.entry(site.0 as usize).or_default().push((view, path));
            }
            index
        });
        let found: Vec<_> = by_site
            .get(&target)
            .into_iter()
            .flatten()
            .filter_map(|(view, scope)| path.starts_with(scope).then_some(*view))
            .collect();
        if found.len() != 1 {
            return Err(format!("id reference {name:?} from site {site} matches {} instances of target site {target}; keep exactly one in this row",found.len()));
        }
        Ok(format!("{name}@{:?}", found[0]))
    };
    let shared = !plan.component_defs.is_empty() && !plan.facts.mounted_refs;
    let mut reference = |target, name: &str| -> Result<String, String> {
        let resolved = target_id(target, name)?;
        if shared {
            ids.references.push((resolved.clone(), source, id));
        }
        Ok(idref::field::published(plan, target, &resolved))
    };
    if is_reference(id) {
        let (name, printer) = row(id, tag, ns)?;
        let text = value.as_str().ok_or("id references need text")?;
        idref::check_spaces(plan, site, id, name, text)?;
        if printer == Printer::Reference && text.split_ascii_whitespace().count() > 1 {
            return Err(format!("property {} needs one id", id.name()));
        }
        if plan.facts.mounted_refs {
            let mut out = html_attribute(&format!("data-exact-ref-{name}"), text);
            let constant = literal(plan, site, id);
            if let Some(copies) = idref::invoked_copies(plan, site, id, constant.as_deref()) {
                out.push_str(&html_attribute("data-exact-copy", &copies));
            }
            return Ok(out);
        }
        let resolved = text
            .split_ascii_whitespace()
            .map(|name| reference(idref::reference_target(plan, site, id, name)?, name))
            .collect::<Result<Vec<_>, _>>()?;
        return Ok(html_attribute(name, &resolved.join(" ")));
    }
    // Keep the first copy's fragment target. Both the dialog and its direct
    // child know the dialog's view ID, so later copies need no row search.
    let mut alert_id = |part, dialog| -> Result<String, String> {
        let name = idref::alert_id(plan, part)?;
        if !has_prop(plan, part, PropId::Id)
            && idref::repeated_site(plan, part)
            && *ids.first_alert.entry(part).or_insert(dialog) != dialog
        {
            return Ok(format!("{name}@{dialog}"));
        }
        Ok(name)
    };
    if matches!(id, PropId::Id | PropId::AlertPart) {
        let name = if id == PropId::AlertPart {
            if matches!(value.as_str(), Some("actions" | "cancel"))
                || node.props.str(PropId::Id).is_some()
            {
                return Ok(String::new());
            }
            let dialog = node.parent.ok_or("alert part has no dialog")?;
            alert_id(site, dialog)?
        } else {
            let name = value.as_str().ok_or("id needs text")?;
            if idref::repeated_id(plan, site).is_some() {
                format!("{name}@{:?}", node.id)
            } else {
                name.to_owned()
            }
        };
        let attr = html_attribute("id", &idref::field::published(plan, site, &name));
        ids.declare(plan, name, source, id);
        return Ok(attr);
    }
    if id == PropId::AccessibilityLabel
        && literal(plan, site, PropId::AlertPart).as_deref() == Some("message")
    {
        return Ok(String::new());
    }
    let tag = paint_parts::layer_tag(plan, site, id, tag);
    let mut out = attribute(Some(plan), id, value, tag, ns)?;
    if id == PropId::Destructive && tag == "button" && destructive::has_local_color(plan, site) {
        out.push_str(" data-exact-own-ink");
    }
    if id == PropId::AccessibilityRole && value.as_str() == Some("alertdialog") {
        for (attr, target) in alert_targets(plan, site)? {
            let name = alert_id(target, node.id)?;
            out.push_str(&html_attribute(attr, &reference(target, &name)?));
        }
    }
    if id == PropId::ImageSource {
        out = image_attributes(plan, site, tag, &out, |out, name, value| {
            write!(out, r#" {name}="{value}""#).unwrap()
        });
    }
    if id == PropId::AccessibilityLabel && tag == "img" {
        out = out.replacen(" aria-label=", " alt=", 1);
    }
    Ok(out)
}

pub(crate) fn image_runtime(plan: &Plan) -> String {
    let blob = plan.facts.modules.enabled() || plan.has_pictures();
    asset_runtime(
        plan,
        crate::sanitize::image_runtime_js,
        "$imageAssets",
        blob,
    )
}
pub(crate) fn media_runtime(plan: &Plan) -> String {
    let blob = plan.facts.modules.enabled();
    asset_runtime(
        plan,
        crate::sanitize::media_runtime_js,
        "$mediaAssets",
        blob,
    )
}
/// `blob` lets object URLs through: a web module can create them for picked files and media
/// streams, and the page for the pictures of sources.
fn asset_runtime(plan: &Plan, guard: fn(&[&str]) -> String, name: &str, blob: bool) -> String {
    let mut base = guard(pick(blob, &["blob"]));
    if crate::modules::shows_picked(plan) {
        base = base.replacen("(s){", "(s){s=r._picked?.get(s)??s;", 1);
        if plan.facts.development {
            let remedy =
                "URL. For a picked file, return path: URL.createObjectURL(file) from pickFiles'";
            base = base.replacen("URL'", remedy, 1);
        }
    }
    if plan.facts.asset_urls.is_empty() {
        return base;
    }
    let urls = serde_json::to_string(&*plan.facts.asset_urls).unwrap();
    let table = crate::sanitize::escape_inline_script(&urls);
    let guard = base.replacen(
        "return s;}",
        &format!(
            "const p=s.replace(/^\\/?(\\.\\/)*/,''),i=p.search(/[?#]/),k=i<0?p:p.slice(0,i);return Object.hasOwn({name},k)?'/'+{name}[k]+(i<0?'':p.slice(i)):s;}}"
        ),
        1,
    );
    format!("const {name}={table};{guard}")
}

#[path = "symbol.rs"]
pub(crate) mod artwork;
#[path = "viewport_meta.rs"]
mod viewport;
pub(crate) use artwork::symbol;
pub(crate) use viewport::{settle_fits, viewport_meta};

pub(crate) const RASTER_TINT: &str = "style tint_color on browser images needs a template image mask; use a symbol or inline SVG with currentColor";

#[cfg(test)]
#[path = "image_hint_tests.rs"]
mod image_hint_tests;

pub(crate) fn stepped_range(plan: &Plan, site: usize) -> bool {
    literal(plan, site, PropId::Type).as_deref() == Some("range")
}
pub(crate) fn range_min(plan: &Plan, site: usize, scope: &Scope) -> Result<String, String> {
    let Some(binding) = binding(plan, site, PropId::Min) else {
        return Ok("0".into());
    };
    let value = lower(plan, binding.expr, scope)?;
    if let Ok(text) = serde_json::from_str::<String>(&value) {
        let mut props = exact_kernel_style::PropList::new();
        props.set(PropId::Min, text.into());
        return Ok(exact_kernel_style::Range::of(&props).min.to_string());
    }
    crate::expr::Helper::Number.require(plan);
    Ok(format!("($num(String({value}))??0)"))
}
