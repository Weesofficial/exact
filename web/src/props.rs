//! Static and live attribute rows share their element scope and value printer.
pub(crate) use super::nodes::Target;
use crate::control_emission::{choose, pick};
use crate::events::Template;
use crate::expr::{lower, Scope};
use crate::plan::Plan;
use crate::sanitize::UrlSink;
use exact_kernel_style::{PropId, PropValue};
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
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Disposition {
    Attribute(&'static str, Printer, Target),
    List(&'static str, Printer),
    GroupedRow(&'static str),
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
        P::AccessibilityControls => Attribute("aria-controls", Printer::References, Target::Any),
        P::AccessibilityDescribedBy => Attribute("aria-describedby", Printer::References, Target::Any),
        P::AccessibilityLabelledBy => Attribute("aria-labelledby", Printer::References, Target::Any),
        P::AccessibilityActiveDescendant => Attribute("aria-activedescendant", Printer::Reference, Target::Any),
        P::Interestfor => Attribute("data-exact-interestfor", Printer::Reference, Target::Any),
        P::Popovertarget => Attribute("popovertarget", Printer::Reference, Target::Button),
        P::Commandfor => Attribute("commandfor", Printer::Reference, Target::Button),
        P::Popovertargetaction => Attribute("popovertargetaction", Printer::String, Target::Button),
        P::Command => Attribute("command", Printer::String, Target::Button),
        P::Closedby => Attribute("closedby", Printer::String, Target::Dialog),
        P::Inert => Attribute("inert", Printer::Presence, Target::Any),
        P::Autofocus => Attribute("autofocus", Printer::Presence, Target::Any),
        P::Disabled => Attribute("disabled", Printer::Presence, Target::Disableable),
        P::Checked => Attribute("checked", Printer::Presence, Target::Input),
        P::Multiple => Attribute("multiple", Printer::Presence, Target::Input),
        P::TabIndex => Attribute("tabindex", Printer::Number, Target::Any),
        P::AccessibilityHeadingLevel => Attribute("aria-level", Printer::Number, Target::Any),
        P::AccessibilityPosInSet => Attribute("aria-posinset", Printer::Number, Target::Any),
        P::AccessibilitySetSize => Attribute("aria-setsize", Printer::Number, Target::Any),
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
        P::InputMode => Attribute("inputmode", Printer::String, Target::Input),
        P::Autocapitalize => Attribute("autocapitalize", Printer::String, Target::Input),
        P::Autocorrect => Attribute("autocorrect", Printer::String, Target::Input),
        P::Spellcheck => Attribute("spellcheck", Printer::String, Target::Input),
        P::DropAccept | P::DropReject => NotYet("local drops require browser drag delivery"),
        P::LiftInset | P::LiftRadius | P::LiftBackground =>
            NotYet("link lifts require browser drag delivery"),
        P::Draggable | P::TransferText | P::TransferHtml | P::TransferType | P::TransferData
        | P::TransferPictures | P::TransferFiles | P::TransferNames =>
            NotYet("link transfers require browser drag delivery"),
        P::Springload =>
            Inert("the browser owns drag navigation for ordinary links"),
        P::SearchResultsPlacement =>
            Inert("the browser lays out the results in the authored tree and exposes aria-controls"),
        P::SmartQuotes | P::SmartDashes | P::TextReplacement =>
            Inert("the browser controls text substitutions in its editor"),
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
        P::Atoms | P::AtomStyles | P::AtomFaces => Elsewhere("the editor projects atoms over source ranges"),
        P::SemanticTag => Element,
        P::NavigationKey => Route,
        P::NavigationSelectedDetent | P::NavigationDetentRequest | P::NavigationGrabber => Inert("the browser has no native sheet detents or grabber"),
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
        P::DisabledStyled => Inert("authored CSS owns disabled paint; the web adds no native dimming overlay"),
        P::Hatch => Inert("a hatch for other hosts keeps the authored element"),
        P::Scope => Attribute("scope", Printer::String, Target::Html("th")),
        P::Editable => Attribute("readonly", Printer::InversePresence, Target::Input),
        P::Datetime => Attribute("data-exact-epoch", Printer::Number, Target::Html("time")),
        P::TimeFormat => Attribute("data-exact-time", Printer::String, Target::Html("time")),
        P::Dataset => Elsewhere("declared data words project to individual HTML attributes"),
        P::ColSpan | P::NativeId | P::RowSpan | P::Sandbox => {
            NotYet("this element or compound value needs its browser cases")
        }
        P::Src => Attribute("src", Printer::Media, Target::Media),
        P::Poster => Attribute("poster", Printer::Image, Target::Video),
        P::Autoplay => Attribute("autoplay", Printer::Presence, Target::Media),
        P::Controls => Attribute("controls", Printer::Presence, Target::Media),
        P::Loop => Attribute("loop", Printer::Presence, Target::Media),
        P::Muted => Attribute("muted", Printer::Presence, Target::Media),
        P::Playsinline => Attribute("playsinline", Printer::Presence, Target::Video),
        P::Disablepictureinpicture => Attribute("disablepictureinpicture", Printer::Presence, Target::Media),
        P::Disableremoteplayback => Attribute("disableremoteplayback", Printer::Presence, Target::Media),
        P::Preload => Attribute("preload", Printer::String, Target::Media),
        P::Crossorigin => Attribute("crossorigin", Printer::String, Target::Media),
        P::Controlslist => Attribute("controlslist", Printer::String, Target::Media),
        P::Volume | P::PlaybackRate | P::CurrentTime | P::Paused | P::PreservesPitch
        | P::PlaybackVisibilityThreshold => {
            Elsewhere("the media controller synchronizes live playback properties")
        }
        P::AllowsPictureInPicturePlayback | P::CanStartPictureInPictureAutomaticallyFromInline
        | P::EntersFullScreenWhenPlaybackBegins | P::ExitsFullScreenWhenPlaybackEnds
        | P::ShowsTimecodes | P::AllowsVideoFrameAnalysis | P::RequiresLinearPlayback
        | P::PreferredPeakBitRate | P::PreferredForwardBufferDuration
        | P::AutomaticallyWaitsToMinimizeStalling | P::PreventsDisplaySleepDuringVideoPlayback
        | P::AudiovisualBackgroundPlaybackPolicy => {
            Behaviour("platform video player hints have no HTML attribute equivalent on the web")
        }
        P::Virtualized => List("data-exact-list", Printer::Boolean),
        P::EstimatedItemHeight => List("data-exact-estimate", Printer::Number),
        P::KeepMounted => Elsewhere("windowed rows retain requested keys"),
        P::IntersectMargin => Attribute("data-exact-intersect-margin", Printer::String, Target::Any),
        P::ReachMargin => List("data-exact-margin", Printer::String),
        P::ButtonStyle => Inert("native button appearance is supplied by authored CSS on the web"),
        P::Destructive => Attribute("data-destructive", Printer::Boolean, Target::HtmlButton),
        P::GroupedRowSeparator => GroupedRow(crate::grouped::ROW),
        P::ListStyle => Attribute(crate::grouped::LIST, Printer::String, Target::Any),
        P::GroupedAction => Inert("the compiler's sheet places and colours the action as a button row"),
        P::ContextPopover => Attribute("data-exact-context", Printer::String, Target::Any),
        P::ContextPreview => Behaviour("contextPreview needs a context-menu preview controller; use authored dialog content"),
        P::ContextTarget => Behaviour("contextTarget needs a context-menu presenter; use a button and showModal"),
        P::TypeSelect => Behaviour("remove `-exact-type-select` and use visible search text outside macOS workspace tables"),
        P::ContextMagnify => Behaviour("contextMagnify needs native preview gesture ownership; use authored dialog content"),
        P::ToolbarPlacement => Inert("the browser lays out the authored toolbar row where it is written"),
        P::BackgroundMaterial => Behaviour("backgroundMaterial needs material and backdrop compositing; use an authored background-color"),
        P::SwipeContent => Behaviour("swipeContent needs a swipe-action presenter and gesture ownership; use explicit buttons"),
        P::SwipeLeading => Behaviour("swipeLeading needs a swipe-action presenter and gesture ownership; use explicit buttons"),
        P::SwipeTrailing => Behaviour("swipeTrailing needs a swipe-action presenter and gesture ownership; use explicit buttons"),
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
        P::KeyboardDismissMode => Inert("the browser controls software keyboard dismissal during scroll"),
        P::Refreshing => Attribute("data-exact-refreshing", Printer::Boolean, Target::Any),
        P::ScrollRestoration => Inert("the session of a site with routes reads it"),
        P::ShowsScrollIndicator | P::Selectable | P::Focusable | P::ScrollLocked | P::NativeViewModuleName |
        P::NativeViewProps | P::ScrollTop | P::ScrollFollowEnd | P::SwipeIndicator |
        P::ScrollLeft | P::EmojiPicker | P::NavigationSource | P::ListItemKey |
        P::EstimatedItemWidth | P::InitialItemCount |
        P::NavigationSplit | P::ScrollStart | P::Action | P::ScrollDocument |
        P::BitmapWidth | P::BitmapHeight | P::SymbolEffectValue | P::SharedElement |
        P::MediaTitle | P::MediaArtist | P::MediaAlbum | P::MediaArtwork | P::SeekbackwardOffset |
        P::SeekforwardOffset | P::ColorSpace | P::ColorType | P::StatusBarStyle | P::StatusBarAnimation |
        P::ListRows | P::Wakelock | P::MidiInputs | P::NavigationInitialDetent |
        P::Start | P::End | P::TextReservation |
        P::Decorations | P::DecorationStyles | P::Partition | P::AppleAllowsBackForwardNavigationGestures | P::AppleAllowsMagnification | P::AppleInactiveSchedulingPolicy |
        P::Orientationlock |
        P::ParagraphDirs | P::NavigationHistory | P::ReturnPresses | P::SystemBarsHidden |
        P::SvgRelativeFontWeight | P::GlassInteractive | P::Tip | P::TipMessage |
        P::TipImage | P::TipDone => Behaviour("this property needs host behaviour beyond an HTML attribute"),
    }
}

pub(crate) fn is_presence(id: PropId) -> bool {
    matches!(
        disposition(id),
        Disposition::Attribute(_, Printer::Presence | Printer::InversePresence, _)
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
                || binding.id == PropId::ToolbarPlacement as u16
                || binding.id == PropId::KeyboardDismissMode as u16
                || binding.id == PropId::ScrollRestoration as u16
                || exact_kernel_style::safe_area::SCROLL_PROPERTIES
                    .iter()
                    .chain(&exact_kernel_style::safe_area::MARGIN_PROPERTIES)
                    .any(|&prop| binding.id == prop as u16)))
}

pub(crate) fn hatch(binding: &exact_plan::BindingsRow) -> bool {
    binding.kind == exact_plan::BindingKind::Prop && binding.id == PropId::Hatch as u16
}

pub(crate) use crate::events::dataset;

pub(crate) const ACTIVE_SITE_WORD: &str = "x";

const DATA_MARKERS: &[&str] = &[
    "control-blank",
    "control-press",
    "exact-app",
    "exact-gesture",
    "exact-preview",
    "preview-origins",
    "exact-inst",
    "exact-world",
    "gesture-slot",
    "head",
    "k",
    "route-col",
    "route-frame",
    "route-list",
    "route-min",
    "route-modal",
    "route-navigate",
    "route-pane",
    "route-split-empty",
    "route-split-fold-hide",
    "route-split-host",
    "route-split-rail",
    "route-split-sep",
    "route-top",
    "route-traverse",
    "route-width",
    "route-window",
    "selection",
    "sheet-width",
    "submit",
    "tooltip-shortcut",
    "window-item",
    "world-cursor",
    "world-options",
    "world-pressed",
    ACTIVE_SITE_WORD,
];

fn reserved_data(word: &str, markers: &[&str]) -> bool {
    contract_lower::dataset::reserved(word)
        || markers.contains(&word)
        || word.strip_prefix("head-").is_some_and(|field| {
            PropId::ALL
                .into_iter()
                .any(|id| crate::head::field(id) == Some(field))
        })
}

#[test]
fn publisher_data_names_are_reserved() {
    use std::{collections::BTreeSet, fs, path::Path};

    fn names(dir: &Path, words: &mut BTreeSet<String>) {
        for file in fs::read_dir(dir).unwrap() {
            let path = file.unwrap().path();
            if path.is_dir() {
                names(&path, words);
                continue;
            }
            if !matches!(
                path.extension().and_then(|ext| ext.to_str()),
                Some("rs" | "js" | "css")
            ) || path
                .file_stem()
                .unwrap()
                .to_string_lossy()
                .ends_with("_tests")
            {
                continue;
            }
            let source = fs::read_to_string(path).unwrap();
            data_words(&source, words);
        }
    }

    fn data_words(source: &str, words: &mut BTreeSet<String>) {
        for (offset, _) in source.match_indices("data-") {
            if offset > 0
                && (source.as_bytes()[offset - 1].is_ascii_alphanumeric()
                    || b"_-".contains(&source.as_bytes()[offset - 1]))
            {
                continue;
            }
            let suffix = &source[offset + 5..];
            let word = suffix
                .split(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
                .next()
                .unwrap();
            if contract_lower::dataset::is_word(word) {
                words.insert(word.into());
            } else if word.starts_with("exact-") && word.ends_with('-') {
                // The host reserves this entire namespace, including numbered markers.
                words.insert(format!("{word}1"));
            } else if word.ends_with('-') {
                assert_eq!(
                    word, "head-",
                    "enumerate the names generated by data-{word}"
                );
                words.extend(
                    PropId::ALL
                        .into_iter()
                        .filter_map(crate::head::field)
                        .map(|field| format!("head-{field}")),
                );
            }
        }
        for suffix in source.split(".dataset.").skip(1) {
            let key = suffix
                .split(|c: char| !c.is_ascii_alphanumeric())
                .next()
                .unwrap();
            let mut word = String::new();
            for c in key.chars() {
                if c.is_ascii_uppercase() {
                    word.push('-');
                }
                word.push(c.to_ascii_lowercase());
            }
            if contract_lower::dataset::is_word(&word) {
                words.insert(word);
            }
        }
    }

    let mut words = BTreeSet::new();
    names(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut words,
    );
    let (_fixture, mut request) = crate::regressions_tests::fixture(
        "component App\n  state count = 0\n  action increment\n    count = count + 1\n  view\n    button press=increment\n      text \u{60}${count}\u{60}\n",
    );
    request.development = false;
    let result = crate::build(&request);
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    let html = fs::read_to_string(request.out.join("index.html")).unwrap();
    let mut emitted = BTreeSet::new();
    data_words(&html, &mut emitted);
    assert!(emitted.contains(ACTIVE_SITE_WORD), "{html}");
    words.remove("ui-focus-cycle"); // Like the Markdown options below, this belongs to the author.
    for option in crate::live_replies::AUTHOR_OPTIONS {
        words.remove(&format!("markdown-{option}"));
    }
    words.extend(emitted);
    assert!(words.len() >= 30, "publisher markers collected: {words:?}");

    let unreserved = |markers: &[&str]| {
        words
            .iter()
            .filter(|word| !reserved_data(word, markers))
            .cloned()
            .collect::<Vec<_>>()
    };
    assert!(
        unreserved(DATA_MARKERS).is_empty(),
        "unreserved publisher markers: {:?}",
        unreserved(DATA_MARKERS),
    );
    let seeded = DATA_MARKERS
        .iter()
        .copied()
        .filter(|&word| word != ACTIVE_SITE_WORD)
        .collect::<Vec<_>>();
    assert_eq!(unreserved(&seeded), [ACTIVE_SITE_WORD]);
}

#[path = "paint_parts.rs"]
mod paint_parts;
pub(crate) use paint_parts::{install_materials, part_rule, pressable_reset, surface_paint};

pub(crate) fn data_name(word: &str) -> Result<String, String> {
    let name = format!("data-{word}");
    if !contract_lower::dataset::is_word(word) {
        return Err(format!("{name} needs lowercase words separated by hyphens"));
    }
    if reserved_data(word, DATA_MARKERS)
        && contract_lower::part_colors::property(word).is_none()
        && !contract_lower::dataset::PAINT_PARTS
            .iter()
            .any(|&(_, key, _)| word == key)
    {
        return Err(format!(
            "{name} is reserved by the web host; choose another data word"
        ));
    }
    Ok(name)
}

pub(crate) fn omitted(id: PropId, value: &str) -> bool {
    match disposition(id) {
        Disposition::Attribute(_, Printer::Presence, _) | Disposition::GroupedRow(_) => {
            value == "false"
        }
        Disposition::Attribute(_, Printer::InversePresence, _) => value == "true",
        _ => false,
    }
}
// Compare with the last request, since user scrolling changes the DOM value.
pub(crate) const SCROLL_OFFSETS: &str = r#"
function scrollOffsets(node,attrs){
  for(const axis of ['scrollLeft','scrollTop']){
    const value=attrs[axis];
    if(value===undefined||node._offsets?.[axis]===value)continue;
    (node._offsets??={})[axis]=value;
    if(node.isConnected){
      if(node[axis]!==value)node[axis]=value;
    }else queueMicrotask(()=>{if(node.isConnected&&node._offsets[axis]===value)node[axis]=value;});
  }
}
"#;

pub(crate) fn offsets(plan: &Plan) -> bool {
    use crate::grouped::is_prop;
    plan.view_bindings()
        .any(|b| is_prop(&b, PropId::ScrollTop) || is_prop(&b, PropId::ScrollLeft))
}

fn state_attribute(node: &exact_plan::NodesRow, binding: &exact_plan::BindingsRow) -> bool {
    use exact_kernel_style::NodeType;
    paint_parts::is_material(binding)
        || binding.kind == exact_plan::BindingKind::Prop
            && matches!(
                NodeType::from_wire(node.node_type),
                Some(NodeType::SvgFilter | NodeType::SvgFe)
            )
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
            node.node_type == exact_kernel_style::NodeType::Image as u8
                && artwork::role_inputs(plan, exact_plan::NodesId(id as u32))
                    .any(|code| crate::active::depends(plan, code))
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

fn row(id: PropId, tag: &str, namespace: &str) -> Result<(&'static str, Printer), String> {
    if namespace == super::nodes::HTML && matches!(tag, "iframe" | "exact-preview") {
        match id {
            PropId::Src => return Ok(("src", Printer::String)),
            PropId::Sandbox => return Ok(("sandbox", Printer::String)),
            _ => {}
        }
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
        let data: std::collections::BTreeMap<String, String> = serde_json::from_str(
            value
                .as_str()
                .ok_or("dataset needs a record of text values")?,
        )
        .map_err(|_| "dataset needs a record of text values")?;
        let mut out = String::new();
        for (word, value) in data {
            if contract_lower::part_colors::property(&word).is_some() {
                continue;
            }
            let name = if word == "exact-gesture" {
                "data-exact-gesture".into()
            } else {
                data_name(&word)?
            };
            if let Some(plan) = plan {
                part_rule(plan, &name, &value)?;
            }
            if value.contains('\0') {
                return Err(format!("{name} needs text without NUL"));
            }
            let escaped = super::escape(&value).replace('\r', "&#13;");
            out.push_str(&format!(" {name}=\"{escaped}\""));
        }
        return Ok(out);
    }
    if inert(id) || id == PropId::ScrollDocument && value.as_bool() == Some(false) {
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
    let text = printer.static_text(plan, text, namespace)?;
    Ok(html_attribute(name, &text))
}

impl Printer {
    pub(crate) fn live_text(
        self,
        plan: &Plan,
        value: &str,
        namespace: &str,
    ) -> Result<String, String> {
        if !matches!(self, Self::Tokens | Self::Image | Self::Media | Self::Href) {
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
    if inert(id) || id == PropId::ScrollDocument && value == "false" {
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
    } else {
        printer.live_text(plan, value, namespace)?
    };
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

pub(crate) fn literal(plan: &Plan, site: usize, id: PropId) -> Option<String> {
    let code = binding(plan, site, id)?.expr;
    if let Some(text) = crate::plan::literal_string(plan, code) {
        return Some(text.to_owned());
    }
    // Calls on literal arguments fold to literals too. A cached or instrumented
    // derive stays a runtime read in the emitted property.
    let inline = !plan.facts.derive_cache.get() && !plan.facts.development;
    for op in crate::active::walk(plan, vec![code]) {
        use exact_plan::Opcode::*;
        match op.op {
            Str | Number | Bool | Call | Return | BindLocal | LoadLocal | DropLocal => {}
            LoadDerive if inline && plan.derives[op.args[0] as usize].owner.is_none() => {}
            _ => return Option::None,
        }
    }
    crate::bindings::constant_value(plan, code)?
        .as_str()
        .map(str::to_owned)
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
    retained: impl FnOnce() -> Result<String, String>,
) -> Result<String, String> {
    if matches!(id, PropId::ScrollTop | PropId::ScrollLeft) {
        return Ok(format!("'{}':{}", id.name(), retained()?));
    }
    if let Disposition::GroupedRow(name) = disposition(id) {
        return crate::grouped::row(plan, site, value.parse().ok())?
            .map(|text| Ok(format!("'{name}':{}", crate::resource::quote(&text))))
            .unwrap_or_else(|| Err(format!("property {} has no site value", id.name())));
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
    if id == PropId::Type
        && plan.router.is_some()
        && plan.node(exact_plan::NodesId(site as u32)).node_type
            == exact_kernel_style::NodeType::TextInput as u8
        && literal(plan, site, id).is_none()
    {
        let typ = binding(plan, site, id).ok_or("a changing input type needs a binding")?;
        crate::expr::finite(plan, typ.expr, scope, &mut |value| match value.as_str() {
            Some("text" | "password") => Ok(String::new()),
            _ => Err("a changing input type needs text or password in every arm".into()),
        })?;
    }
    if id == PropId::ImageSource && artwork::dynamic(plan, code) {
        plan.facts.live_rows.borrow_mut().symbols = true;
        return artwork::live_source(plan, site, code, scope, retained()?);
    }
    if id == PropId::ImageSource && tag == "svg" {
        plan.facts.live_rows.borrow_mut().artwork = true;
        let attributes = |source: &str| artwork::live(plan, site, source, scope);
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
        if part == "actions" {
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
    let value = if inert(id) {
        value.to_owned()
    } else {
        retained()?
    };
    let value = value.as_str();
    if id == PropId::AccessibilityRole && crate::grouped::part(plan, site).wrapper.is_some() {
        match crate::plan::literal_string(plan, code) {
            Some("listitem") => return Ok("...{}".into()),
            None => return Ok(format!("role:(v=>v==='listitem'?null:v)({value})")),
            _ => {}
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
        && plan.node(exact_plan::NodesId(site as u32)).node_type
            == exact_kernel_style::NodeType::Image as u8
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

// An explicit loading hint wins. High priority defaults to eager loading (LLP 1240.006 D2).
fn image_attributes(
    plan: &Plan,
    site: usize,
    tag: &str,
    source: &str,
    attr: impl Fn(&mut String, &str, &dyn Display),
) -> String {
    let mut out = String::with_capacity(source.len() + 64);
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

/// Record up to 2 visible literal `fetchpriority="high"` raster image URLs for `<link rel="preload">`.
pub(crate) fn record_hero_preload(
    plan: &Plan,
    site: usize,
    tag: &str,
    node: &exact_core_engine::SsrNode<'_>,
    preloads: &mut Vec<String>,
) {
    if tag != "img"
        || preloads.len() >= 2
        || node.props.str(PropId::Fetchpriority) != Some("high")
        || literal(plan, site, PropId::ImageSource).is_none()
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

pub(crate) fn dialog_named(plan: &Plan, site: usize) -> bool {
    let given = |id| {
        binding(plan, site, id).is_some_and(|b| {
            crate::mode::literal(plan, b.expr).is_none_or(|s| !s.trim().is_empty())
        })
    };
    given(PropId::AccessibilityLabel)
        || given(PropId::AccessibilityLabelledBy)
        || given(PropId::Title)
        // Only a compiler-marked alert title generates a label reference.
        || alert_parts(plan, site, "title").next().is_some()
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
pub(crate) fn viewport_meta(plan: &Plan, fragment: bool) -> Result<String, (usize, String)> {
    let root = plan.nodes.iter().position(|node| node.parent.is_none());
    let mut content = String::new();
    for (prop, name, choices) in [
        (
            PropId::ViewportFit,
            "viewport-fit",
            ["auto", "contain", "cover"],
        ),
        (
            PropId::InteractiveWidget,
            "interactive-widget",
            ["resizes-content", "resizes-visual", "overlays-content"],
        ),
    ] {
        if fragment && prop == PropId::ViewportFit {
            continue;
        }
        let mut selected = None;
        for (site, node) in plan.nodes.iter().enumerate() {
            for binding in crate::plan::bindings(plan, &node).filter(|binding| {
                binding.kind == exact_plan::BindingKind::Prop && binding.id == prop as u16
            }) {
                if prop == PropId::InteractiveWidget && (fragment || root != Some(site)) {
                    return Err((
                        site,
                        format!("{name} belongs on the first root of a standalone document"),
                    ));
                }
                let value: String = lower(plan, binding.expr, &Scope::default())
                    .ok()
                    .and_then(|value| serde_json::from_str(&value).ok())
                    .ok_or_else(|| (site, format!("{name} needs constant document metadata")))?;
                if !choices.contains(&value.as_str())
                    || selected.as_ref().is_some_and(|old| old != &value)
                {
                    return Err((
                        site,
                        format!(
                            "{name} conflicts or has an invalid value {value:?}; choose one of {}",
                            choices.join(", ")
                        ),
                    ));
                }
                selected = Some(value);
            }
        }
        if let Some(value) = selected {
            content.push_str(&format!(",{name}={value}"));
        }
    }
    Ok(content)
}

impl MountedIds {
    // A reference can precede its target, including in another root.
    pub(super) fn check(
        &self,
        runner: &exact_core_engine::DevStyleSnapshot,
        census: &mut crate::census::Census,
    ) {
        for (name, &(count, site, id)) in &self.names {
            if count > 1 {
                census.refuse(
                    super::property_owner(runner, site, id),
                    format!("id {name:?} matches {count} elements; give each target a distinct id"),
                );
            }
        }
        for (name, site, id) in &self.references {
            if !self.names.contains_key(name) {
                census.refuse(
                    super::property_owner(runner, *site, *id),
                    idref::nonconstant(),
                );
            }
        }
    }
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
        return Ok(" data-exact-atoms data-exact-editor".into());
    }
    if id == PropId::Value && matches!(tag, "select" | "textarea") {
        return Ok(String::new());
    }
    let (source, path) = runner
        .view_site_path(node.id)
        .ok_or("property has no plan site")?;
    let site = source.0 as usize;
    if let Disposition::GroupedRow(name) = disposition(id) {
        return Ok(crate::grouped::row(plan, site, value.as_bool())?
            .map(|text| html_attribute(name, &text))
            .unwrap_or_default());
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
        Ok(resolved)
    };
    if is_reference(id) {
        let (name, printer) = row(id, tag, ns)?;
        let text = value.as_str().ok_or("id references need text")?;
        if printer == Printer::Reference && text.split_ascii_whitespace().count() > 1 {
            return Err(format!("property {} needs one id", id.name()));
        }
        if plan.facts.mounted_refs {
            return Ok(html_attribute(&format!("data-exact-ref-{name}"), text));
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
            if value.as_str() == Some("actions") || node.props.str(PropId::Id).is_some() {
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
        let attr = html_attribute("id", &name);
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
    asset_runtime(plan, crate::sanitize::image_runtime_js, "$imageAssets")
}
pub(crate) fn media_runtime(plan: &Plan) -> String {
    asset_runtime(plan, crate::sanitize::media_runtime_js, "$mediaAssets")
}
/// A web module can create object URLs for picked files and media streams.
fn asset_runtime(plan: &Plan, guard: fn(&[&str]) -> String, name: &str) -> String {
    let base = guard(pick(plan.facts.modules.enabled(), &["blob"]));
    if plan.facts.asset_urls.is_empty() {
        return base;
    }
    let urls = serde_json::to_string(&*plan.facts.asset_urls).unwrap();
    let table = crate::sanitize::escape_inline_script(&urls);
    let guard = base.replacen(
        "return s;}",
        &format!(
            "const p=s.replace(/^\\//,''),i=p.search(/[?#]/),k=i<0?p:p.slice(0,i);return Object.hasOwn({name},k)?'/'+{name}[k]+(i<0?'':p.slice(i)):s;}}"
        ),
        1,
    );
    format!("const {name}={table};{guard}")
}

#[path = "symbol.rs"]
pub(crate) mod artwork;
pub(crate) use artwork::symbol;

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
