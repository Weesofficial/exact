//! The safe document projection: the page the live host builds, as HTML,
//! before browser layout.
//!
//! @ref LLP 1048 D1 (the document is the page) / LLP 1048.000 D1
//!
//! One walk over the kernel tree from the runner's roots. Each element's tag,
//! attributes and inline style come from the live host's own rules —
//! [`super::tag_for`], [`super::props_for`], [`crate::css`] and
//! [`super::host_css`] — and the rules `glue.js` applies imperatively when it
//! creates an element (`applyProps`, `attach`, the canvas wrapper,
//! `renderMarkup`, `navigation.project`) are restated here, each beside the
//! rule it mirrors. A change to one side without the other is what the parity
//! check (a parsed document against the live DOM, in Chrome) exists to catch.
//!
//! The browser decides font loading, focus, scrolling, context positioning
//! and virtualized windows from its layout and activation state.
//!
//! Output the HTML parser would restructure — a link inside a link, a button
//! inside a button, a NUL it drops — is a refusal naming the view, never
//! repaired: the page a reader gets without JavaScript is the page the live
//! host builds, or it is no page.

use super::element::symbol::{document_symbol, SymbolStyle};
use super::element::{
    blocks, contents, css_style_of, folds, host_css_with_assets, props_of, restricts_touch,
    svg_props_of, tag_of,
};
use super::fonts::font_names_for_runner;
use super::{layers, Host};

#[path = "document_assets.rs"]
mod assets;
pub use assets::nodes::{plan_digest, unnamed_digest, NodeMarks};
pub use assets::{rewrite_media_asset, NodeTables};

#[path = "document_url.rs"]
mod document_url;
pub use document_url::{frame_app_source, frame_navigable, navigable};

#[path = "document_bars.rs"]
mod bars;
#[path = "document_markup.rs"]
mod markup;
#[path = "page.rs"]
mod page;
use crate::css;
#[path = "document_before.rs"]
mod before;
pub use before::HeroImage;
use before::{first_prop, Before};
use exact_kernel::paint_order::{self, Child, Facts};
use exact_kernel::{NodeFacts, PropId, SortedMap, SortedSet, ViewId};
use exact_plan::EventKind;
use exact_runner::{DataSource, DocTree, Runner};
pub use markup::dataset;
use markup::{markup_pieces, Json};
pub use page::{
    build_locations, canonical_location, checkpoint, digest, head_tags, read_checkpoint, route_at,
    route_location, route_title, Site,
};
use std::borrow::Cow;
use std::fmt;

/// A projected document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Document {
    /// The document's language (`Runner::page_lang`): resolved strings table, else `app.json`'s `lang` (default `"en"`).
    pub lang: String,
    /// CSS direction (`Runner::direction`): host launch direction where set, else compiled from the table locale, else `"ltr"`.
    pub dir: String,
    /// What `#exact-root` holds: the roots' elements, in order, with no
    /// whitespace between elements (a parser keeps whitespace as text).
    pub root: String,
    /// The first root's `viewport-fit`, which the glue writes into the
    /// viewport meta (`syncViewportFit`).
    pub viewport_fit: Option<String>,
    /// The first root's `interactive-widget`, likewise.
    pub interactive_widget: Option<String>,
    /// The active head's fields: the page's `<head>` (LLP 1048.003 D1). A
    /// head node has no element in the root.
    pub head: exact_runner::Head,
    /// The selected route's header heading (LLP 1115.000 D4.1).
    pub route_title: Option<String>,
    /// Every `@keyframes` rule an element's `animation` names, once each
    /// (LLP 1055 D7), for the head: a reader without JavaScript sees it play.
    pub keyframes: String,
    /// An element is the page's scroller (`scroll document`, LLP 1048.003
    /// D4): `<html data-scrolldocument>`, which the shell's rule reads.
    pub scroll_document: bool,
    /// The first shown, eager image, preloaded on JavaScript pages (LLP 1048.007 D5).
    pub hero_image: Option<HeroImage>,
    /// The views whose elements carry `data-exact-on`, in document order: a
    /// boot document's swap moves a queued event by them (LLP 1048.005).
    pub controls: Vec<ViewId>,
}

/// Why a tree has no document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocumentError {
    /// The view whose element the parser would restructure.
    pub view: ViewId,
    /// What it would do.
    pub reason: String,
}

impl fmt::Display for DocumentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "view {}: {}", self.view, self.reason)
    }
}

impl std::error::Error for DocumentError {}

impl<D: DataSource> Host<D> {
    /// This page's document: [`project`] over the host's runner.
    pub fn document(&self) -> Result<Document, DocumentError> {
        project(&self.runner)
    }
}

/// The document of `runner`'s current tree.
pub fn project<D: DataSource>(runner: &Runner<D>) -> Result<Document, DocumentError> {
    walk(runner, None, true, None).map(|(document, _)| document)
}

/// [`project`], with the JavaScript template's conditional text-style fills
/// (LLP 1115.000 D12.2), so its static styles can become classes at adoption.
pub fn project_for_js<D: DataSource>(runner: &Runner<D>) -> Result<Document, DocumentError> {
    project_for_js_with(runner, None)
}

/// [`project_for_js`], with build-time `data-exact-media` and media asset hash tables.
pub fn project_for_js_with<D: DataSource>(
    runner: &Runner<D>,
    tables: Option<&NodeTables>,
) -> Result<Document, DocumentError> {
    walk(runner, None, false, tables).map(|(document, _)| document)
}

/// [`project`], and what it computed for each view, for the first batch.
pub(crate) fn project_keeping<D: DataSource>(
    runner: &Runner<D>,
) -> Result<(Document, Computed), DocumentError> {
    walk(runner, Some(Computed::new()), true, None).map(|(document, computed)| {
        let mut computed = computed.unwrap_or_default();
        computed.reverse();
        (document, computed)
    })
}

/// A tree a document is written from: a kernel's nodes, or those a render
/// holds without one ([`DocTree`], LLP 1048.004). One walk writes both, so
/// the two documents differ only where the trees do.
pub trait Source {
    /// Whether CSS must resolve text-style fills after the document is adopted.
    fn js_styles(&self) -> bool {
        true
    }
    /// The facts of node `id`, when it is live.
    fn facts(&self, id: ViewId) -> Option<NodeFacts<'_>>;
    /// Its children, in order.
    fn children(&self, id: ViewId) -> Cow<'_, [ViewId]>;
    /// The element an SVG reference from `from` names.
    fn resolve(&self, from: ViewId, id: &str) -> Option<ViewId>;
    /// [`Self::resolve`] among the nodes `keep` admits.
    fn resolve_among(
        &self,
        from: ViewId,
        id: &str,
        keep: &dyn Fn(ViewId) -> bool,
    ) -> Option<ViewId>;
    /// `style`, node `id`'s, with the weight and leading a text style named
    /// on it gives the wasm host (LLP 1115.000 D12.2), and its animation row
    /// held for a prefetched row (LLP 1055 D13). JavaScript's fills and holds
    /// are applied when it adopts the document.
    fn with_style_rows<'s>(
        &self,
        _id: ViewId,
        style: Cow<'s, exact_kernel::StyleProps>,
    ) -> Cow<'s, exact_kernel::StyleProps> {
        style
    }
}

/// A kernel's tree; `bare`: the live wasm host's resolved text-style fills.
struct KernelSource<'k> {
    kernel: &'k exact_kernel::Kernel,
    bare: bool,
}

impl Source for KernelSource<'_> {
    fn js_styles(&self) -> bool {
        !self.bare
    }
    fn facts(&self, id: ViewId) -> Option<NodeFacts<'_>> {
        self.kernel.node(id).map(|n| n.facts())
    }
    fn children(&self, id: ViewId) -> Cow<'_, [ViewId]> {
        Cow::Owned(
            self.kernel
                .node(id)
                .map(|n| n.children())
                .unwrap_or_default(),
        )
    }
    fn resolve(&self, from: ViewId, id: &str) -> Option<ViewId> {
        self.kernel.resolve_id(from, id)
    }
    fn resolve_among(
        &self,
        from: ViewId,
        id: &str,
        keep: &dyn Fn(ViewId) -> bool,
    ) -> Option<ViewId> {
        self.kernel.resolve_id_among(from, id, keep)
    }
    fn with_style_rows<'s>(
        &self,
        id: ViewId,
        style: Cow<'s, exact_kernel::StyleProps>,
    ) -> Cow<'s, exact_kernel::StyleProps> {
        match self.kernel.node(id) {
            Some(node) if self.bare => super::element::with_style_rows(
                super::element::animation_style(self.kernel, &node, style),
                self.kernel,
                &node,
            ),
            _ => style,
        }
    }
}

impl Source for DocTree {
    fn facts(&self, id: ViewId) -> Option<NodeFacts<'_>> {
        DocTree::facts(self, id)
    }
    fn children(&self, id: ViewId) -> Cow<'_, [ViewId]> {
        Cow::Borrowed(self.node(id).map_or(&[][..], |n| n.children.as_slice()))
    }
    fn resolve(&self, from: ViewId, id: &str) -> Option<ViewId> {
        self.resolve_id(from, id)
    }
    fn resolve_among(
        &self,
        from: ViewId,
        id: &str,
        keep: &dyn Fn(ViewId) -> bool,
    ) -> Option<ViewId> {
        self.resolve_id_among(from, id, keep)
    }
}

/// How a document is written beyond its tree: in which form, and to whom
/// as it goes.
#[derive(Default)]
pub struct Writing<'w> {
    /// Use the JS runtime's served row keys.
    pub js_target: bool,
    /// The runtime's form (`host/render` `page::for_runtime`): only a link
    /// keeps a `data-view`, which is empty, and each inline style goes
    /// through this with the element's class, which writes what that class
    /// does not carry and says so (`false`: it stays whole). `None`: the
    /// document as the wasm runtime adopts it, ids and all.
    pub style: Option<StyleRewrite<'w>>,
    /// Handed each finished run of the root's HTML of at least
    /// [`STREAM_CHUNK`] bytes, as it is written: a server sends it on.
    pub sink: Option<&'w mut dyn FnMut(&str)>,
    /// Mark a rendered JavaScript page's first eager image at high priority.
    pub prioritize_image: bool,
    /// Build-time `data-exact-media` and media asset hash tables for JS-runtime pages.
    pub tables: Option<&'w NodeTables>,
    /// Region anchors and virtualized wrapper keys for the JavaScript runtime.
    pub anchors: Option<exact_runner::Anchors>,
}

/// How an inline style is written in the runtime's form ([`Writing::style`]).
pub type StyleRewrite<'w> = &'w dyn Fn(Option<&str>, &str, &mut String) -> bool;

/// The run of HTML [`Writing::sink`] is handed at a time.
pub const STREAM_CHUNK: usize = 16 << 10;

/// The document of a render's own tree ([`exact_runner::Runner::document_tree`]),
/// written as [`project`] writes a kernel's, and in `writing`'s form. The
/// head, handlers and first root's policies are the tree's.
pub fn project_tree<D: DataSource>(
    tree: &DocTree,
    runner: &Runner<D>,
    writing: Writing<'_>,
) -> Result<(Document, String), DocumentError> {
    let handlers = tree.handlers(runner.plan());
    let presses = tree
        .nodes()
        .iter()
        .filter_map(|n| {
            exact_runner::press_writes_router(runner.plan(), n.site?).map(|writes| (n.id, writes))
        })
        .collect();
    let lazy = |id: ViewId| {
        tree.node(id)
            .and_then(|n| n.site)
            .is_some_and(|site| exact_runner::rows::repeated(runner.plan(), site))
    };
    let site_of = |id: ViewId| tree.node(id).and_then(|n| n.site);
    let anchors = (writing.js_target || writing.tables.is_some()).then(|| runner.anchors());
    let writing = Writing { anchors, ..writing };
    let (out, keyframes, scroll_document, _, sent, hero_image, controls) = write(
        tree,
        tree.roots(),
        handlers,
        presses,
        &lazy,
        &site_of,
        runner.waiting_routes(),
        font_names_for_runner(runner),
        SymbolStyle::new(runner.direction()),
        None,
        writing,
    )?;
    let document = Document {
        lang: runner.page_lang().into(),
        dir: runner.direction().into(),
        viewport_fit: first_prop(tree, tree.roots(), PropId::ViewportFit),
        interactive_widget: first_prop(tree, tree.roots(), PropId::InteractiveWidget),
        head: tree.head(),
        route_title: page::route_title(tree, tree.roots()),
        keyframes,
        scroll_document,
        hero_image,
        root: out,
        controls,
    };
    Ok((document, sent))
}

/// What a document's head and body need before its root is written, from
/// its tree alone (a streamed page sends them first): the `@keyframes`
/// rules its elements' animations name, whether an element is the page's
/// scroller, and the first eager image — as the walk finds them.
pub fn before_root(tree: &DocTree, plan: &exact_plan::Plan) -> (String, bool, Option<HeroImage>) {
    before_root_with(tree, plan, None)
}

/// [`before_root`], rewriting any hero image preload URL against `tables`.
pub fn before_root_with(
    tree: &DocTree,
    plan: &exact_plan::Plan,
    tables: Option<&NodeTables>,
) -> (String, bool, Option<HeroImage>) {
    let mut keyframes = SortedMap::new();
    let mut scroll = false;
    for node in tree.nodes() {
        if node.node_type.is_metadata() {
            continue;
        }
        animations(&node.style, &mut keyframes);
        // `props_for` names it `data-scrolldocument` but on a filter's
        // elements, which take every prop by its own name.
        scroll |= !matches!(
            node.node_type,
            exact_kernel::NodeType::SvgFe | exact_kernel::NodeType::SvgFilter
        ) && node.props.bool(PropId::ScrollDocument) == Some(true);
    }
    let before = Before::new(
        tree,
        tree.roots(),
        &tree.handlers(plan),
        &|id| {
            tree.node(id)
                .and_then(|n| n.site)
                .is_some_and(|site| exact_runner::rows::repeated(plan, site))
        },
        tables.map(|t| &t.media_assets),
    );
    (
        keyframes.values().map(String::as_str).collect(),
        scroll,
        before.hero.map(|(_, hero)| hero),
    )
}

fn walk<D: DataSource>(
    runner: &Runner<D>,
    computed: Option<Computed>,
    bare: bool,
    tables: Option<&NodeTables>,
) -> Result<(Document, Option<Computed>), DocumentError> {
    let _roles = runner.bind_roles(); // Its own (LLP 1121 stage 5).
    let src = KernelSource {
        kernel: runner.kernel(),
        bare,
    };
    let roots = runner.roots();
    let handlers = runner.handlers();
    let presses = handlers
        .keys()
        .filter_map(|id| runner.press_writes_router(*id).map(|writes| (*id, writes)))
        .collect();
    let site_of = |id: ViewId| runner.plan_site_of(id);
    let lazy = |id: ViewId| {
        site_of(id).is_some_and(|site| exact_runner::rows::repeated(runner.plan(), site))
    };
    let (out, keyframes, scroll_document, computed, _, hero_image, controls) = write(
        &src,
        &roots,
        handlers,
        presses,
        &lazy,
        &site_of,
        runner.waiting_routes(),
        font_names_for_runner(runner),
        SymbolStyle::new(runner.direction()),
        computed,
        Writing {
            js_target: !bare,
            prioritize_image: !bare,
            tables,
            anchors: (!bare).then(|| runner.anchors()),
            ..Default::default()
        },
    )?;
    let document = Document {
        lang: runner.page_lang().into(),
        dir: runner.direction().into(),
        root: out,
        viewport_fit: first_prop(&src, &roots, PropId::ViewportFit),
        interactive_widget: first_prop(&src, &roots, PropId::InteractiveWidget),
        head: runner.head(),
        route_title: page::route_title(&src, &roots),
        keyframes,
        scroll_document,
        hero_image,
        controls,
    };
    Ok((document, computed))
}

/// The roots' elements; the `@keyframes`, whether an element is the page's
/// scroller, what was computed, what of the HTML the sink has not been
/// handed yet, and [`Document::controls`].
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn write<S: Source>(
    src: &S,
    roots: &[ViewId],
    handlers: SortedMap<ViewId, Vec<EventKind>>,
    presses: SortedMap<ViewId, bool>,
    lazy: &dyn Fn(ViewId) -> bool,
    site_of: &dyn Fn(ViewId) -> Option<exact_plan::NodesId>,
    unbuilt: &[ViewId],
    fonts: Vec<String>,
    symbol_style: SymbolStyle,
    computed: Option<Computed>,
    writing: Writing<'_>,
) -> Result<
    (
        String,
        String,
        bool,
        Option<Computed>,
        String,
        Option<HeroImage>,
        Vec<ViewId>,
    ),
    DocumentError,
> {
    let before = Before::new(
        src,
        roots,
        &handlers,
        lazy,
        writing.tables.map(|t| &t.media_assets),
    );
    let mut walk = Walk {
        src,
        isolation: isolation(src, roots),
        computed,
        fonts,
        handlers,
        first_root: roots.first().copied(),
        presses,
        lazy,
        site_of,
        unbuilt,
        routes: before.routes,
        bars: before.bars,
        sites: SortedSet::new(),
        keyframes: SortedMap::new(),
        out: String::new(),
        links: 0,
        buttons: 0,
        hidden: 0,
        touch: 0,
        select: None,
        scroll_document: false,
        page: before.page,
        hero: before.hero.as_ref().map(|(id, _)| *id),
        keys: crate::document_keys::RowKeys::new(writing.js_target),
        prioritize_image: writing.prioritize_image,
        image_priority_at: None,
        css: std::collections::HashMap::new(),
        style: writing.style,
        tables: writing.tables,
        anchors: writing.anchors,
        sink: writing.sink,
        sent: 0,
        controls: Vec::new(),
    };
    for root in roots {
        walk.element(*root, None, symbol_style, false)?;
    }
    let rest = walk.out[walk.sent..].to_string();
    Ok((
        walk.out,
        walk.keyframes.values().map(String::as_str).collect(),
        walk.scroll_document,
        walk.computed,
        rest,
        before.hero.map(|(_, hero)| HeroImage {
            priority_at: walk.image_priority_at,
            ..hero
        }),
        walk.controls,
    ))
}

/// Decide every list before an opening tag can be streamed. This source may
/// be a DocTree with no kernel; the rule is still the kernel's pure functions.
fn isolation<S: Source>(src: &S, roots: &[ViewId]) -> SortedMap<ViewId, Child> {
    fn walk<S: Source>(
        src: &S,
        id: ViewId,
        beside_exclusion: bool,
        parent_display: Option<exact_kernel::Display>,
        out: &mut SortedMap<ViewId, Child>,
    ) -> Child {
        let node = src.facts(id).expect("live document node");
        let children = src.children(id);
        let exclusion = children.iter().any(|c| {
            src.facts(*c).is_some_and(|c| {
                c.style.position_type.is_out_of_flow()
                    && c.style.wrap_flow == exact_kernel::WrapFlow::Both
            })
        });
        let own = paint_order::own_from(Facts {
            style: node.style,
            props: node.props,
            kind: node.node_type,
            root: node.is_root,
            parent_display,
            beside_exclusion,
            holds_layout_transition: children.iter().any(|c| {
                src.facts(*c)
                    .is_some_and(|c| c.style.mask.has(exact_kernel::StyleId::LayoutTransition))
            }),
        });
        let mut records: Vec<_> = children
            .iter()
            .map(|c| walk(src, *c, exclusion, Some(node.style.display), out))
            .collect();
        let facts: Vec<_> = records.iter().map(|c| (c.own, c.potentials)).collect();
        for ((id, child), isolated) in children
            .iter()
            .zip(&mut records)
            .zip(paint_order::decide(&facts))
        {
            child.isolated = isolated;
            out.insert(*id, *child);
        }
        Child {
            own,
            isolated: false,
            potentials: paint_order::potentials(&records),
        }
    }
    let mut out = SortedMap::new();
    for root in roots {
        let child = walk(src, *root, false, None, &mut out);
        out.insert(*root, child);
    }
    out
}

/// Add the rules `style`'s animations name, once each by name, for the
/// head: a reader without JavaScript sees them play (LLP 1055 D7).
fn animations(style: &exact_kernel::StyleProps, keyframes: &mut SortedMap<String, String>) {
    if let Some(link) = crate::link::linked().animations {
        let press = css::press_animations(style);
        for a in style.animation.0.iter().chain(&style.rare.exit_animation.0) {
            let name = (link.name)(a, press);
            if keyframes.get(&name).is_none() {
                let rule = format!(
                    "@keyframes {}{{{}}}",
                    css::keyframes_rule_name(&name),
                    (link.body)(a, press)
                );
                keyframes.insert(name, rule);
            }
        }
    }
}

/// What the router's projection (`navigation.project`) sets on a route.
#[derive(Debug, Clone, Copy)]
struct Route {
    hidden: bool,
    inert: bool,
}

/// What the projection computed for each view's element: its tag, props and
/// CSS (before the document's own additions), which the host's first batch
/// would compute again for the same views of the same tree (`Host::create`).
/// Last visited first: the first batch creates views in the order the
/// projection visits them, and takes each from the end.
pub(crate) type Computed = Vec<(ViewId, String, SortedMap<String, String>, String)>;

/// A navigation root's routes as `navigation.project` marks them when the
/// root has tabs (LLP 1075.003 §3.7), the `tabs` capability's walk:
/// `(view, hidden, inert)` for each tabpanel and each route. Every panel but
/// the selected one is hidden and inert, and each stack shows its own route;
/// without tabs the stack is the root's own rows. Empty when the key names
/// no route, which leaves the stack as it is.
pub type TabRoutes = fn(&dyn Source, &[ViewId], Option<&str>) -> Vec<(ViewId, bool, bool)>;

/// [`TabRoutes`]: the panels are those the root's own tablist's tabs name
/// with `aria-controls`, in tab order — `navigation.js`'s `panelsOf`. A
/// tablist inside a route is that route's, never the root's.
pub fn tab_routes(
    src: &dyn Source,
    children: &[ViewId],
    key: Option<&str>,
) -> Vec<(ViewId, bool, bool)> {
    // The root's tablists and tabpanels in tree order, none inside a route.
    let (mut lists, mut found) = (Vec::new(), Vec::new());
    let mut todo: Vec<ViewId> = children.iter().rev().copied().collect();
    while let Some(id) = todo.pop() {
        let Some(f) = src.facts(id) else { continue };
        match f.props.str(PropId::AccessibilityRole) {
            Some("tablist") => lists.push(id),
            Some("tabpanel") => found.push(id),
            _ => {}
        }
        if f.props.str(PropId::NavigationKey).is_none() {
            todo.extend(src.children(id).iter().rev());
        }
    }
    let mut panels = Vec::new();
    for list in lists {
        for tab in src.children(list).iter() {
            let Some(t) = src.facts(*tab) else { continue };
            let Some(target) = t.props.str(PropId::AccessibilityControls) else {
                continue;
            };
            if t.props.str(PropId::AccessibilityRole) != Some("tab") {
                continue;
            }
            let id = |p: &ViewId| {
                src.facts(*p)
                    .is_some_and(|f| f.props.str(PropId::Id) == Some(target))
            };
            panels.extend(found.iter().find(|p| id(p)));
        }
        if !panels.is_empty() {
            break;
        }
    }
    // Each stack's routes: (view, named by the key, modal).
    let mut stacks = Vec::new();
    let mut stack = |ids: &[ViewId]| {
        let mut routes = Vec::new();
        for id in ids {
            let Some(f) = src.facts(*id) else { continue };
            if let Some(k) = f.props.str(PropId::NavigationKey) {
                let modal = f
                    .props
                    .presentation()
                    .is_some_and(exact_kernel::props::Presentation::sheet_like);
                routes.push((*id, Some(k) == key, modal));
            }
        }
        stacks.push(routes);
    };
    if panels.is_empty() {
        stack(children);
    }
    for panel in &panels {
        stack(&src.children(*panel));
    }
    let mut out = Vec::new();
    let Some(at) = stacks.iter().position(|routes| routes.iter().any(|r| r.1)) else {
        return out;
    };
    for (index, panel) in panels.iter().enumerate() {
        out.push((*panel, index != at, index != at));
    }
    for (index, routes) in stacks.iter().enumerate() {
        let selected = if index == at {
            routes.iter().position(|r| r.1).unwrap_or(0)
        } else {
            routes.len().saturating_sub(1)
        };
        let modal = routes.get(selected).is_some_and(|r| r.2);
        for (i, route) in routes.iter().enumerate() {
            let active = i == selected;
            let shown = active || (modal && i + 1 == selected);
            out.push((route.0, !shown, !active));
        }
    }
    out
}

struct Walk<'r, 'w, S: Source> {
    src: &'r S,
    isolation: SortedMap<ViewId, Child>,
    computed: Option<Computed>,
    fonts: Vec<String>,
    handlers: SortedMap<ViewId, Vec<EventKind>>,
    /// The first root, which hears keys with nothing focused (`tab_stop`).
    first_root: Option<ViewId>,
    presses: SortedMap<ViewId, bool>,
    /// Whether an image's view is a row's, which loads as the row comes into
    /// view (`loading="lazy"`, LLP 1048.007 D5, as the JS build writes it).
    lazy: &'r dyn Fn(ViewId) -> bool,
    site_of: &'r dyn Fn(ViewId) -> Option<exact_plan::NodesId>,
    unbuilt: &'r [ViewId],
    routes: SortedMap<ViewId, Route>,
    /// The headers marked as their route's bar ([`bar_header`]).
    bars: SortedSet<ViewId>,
    /// The routes' headers marked as a site's ([`bars::site_header`]).
    sites: SortedSet<ViewId>,
    keyframes: SortedMap<String, String>,
    out: String,
    /// Open `a` and `button` elements: the parser closes an open one when a
    /// second starts inside it, and a button's containers are `<span>`s.
    links: u32,
    buttons: u32,
    /// Open boxes that restrict touch (`element::restricts_touch`): a folded
    /// text under one is an inline box.
    touch: u32,
    /// Open routes `navigation.project` hides.
    hidden: u32,
    /// The open `select`'s value, consumed by its first matching option.
    select: Option<String>,
    scroll_document: bool,
    /// The page's scroller's ancestors while one element is it:
    /// `data-exact-frame` (host/web-js/document-scroll.js `markDocument`).
    page: SortedSet<ViewId>,
    hero: Option<ViewId>,
    keys: crate::document_keys::RowKeys,
    prioritize_image: bool,
    image_priority_at: Option<usize>,
    /// A shared style's CSS, by the style's address: the nodes of a
    /// repeated template share one style, and its CSS is computed once.
    css: std::collections::HashMap<usize, String>,
    /// [`Writing::style`].
    style: Option<StyleRewrite<'w>>,
    /// [`Writing::tables`].
    tables: Option<&'w NodeTables>,
    /// [`Writing::anchors`].
    anchors: Option<exact_runner::Anchors>,
    /// [`Writing::sink`], and how much of `out` it has been handed.
    sink: Option<&'w mut dyn FnMut(&str)>,
    sent: usize,
    /// [`Document::controls`].
    controls: Vec<ViewId>,
}

impl<S: Source> Walk<'_, '_, S> {
    /// The element and its subtree, with isolation already decided.
    fn element(
        &mut self,
        id: ViewId,
        up: Option<ViewId>,
        symbol_style: SymbolStyle,
        folded: bool,
    ) -> Result<(), DocumentError> {
        let src = self.src;
        let node = src.facts(id).expect("the runner's tree names live views");
        let above = up.and_then(|u| src.facts(u));
        if node.node_type.is_metadata() {
            // The page's `<head>`, never an element (as the live host). The JavaScript runtime keeps its place
            // in the tree with an empty comment (mount.js `hd`), which its document carries.
            self.anchor(|_| 1);
            return Ok(());
        }
        let refuse = |reason: &str| DocumentError {
            view: id,
            reason: reason.to_owned(),
        };
        let tag = tag_of(&node, self.buttons > 0);
        match tag {
            "a" if self.links > 0 => return Err(refuse("a link inside a link")),
            "button" if self.buttons > 0 => return Err(refuse("a button inside a button")),
            _ => {}
        }
        // The runtime's template names a reference's target among the literal ids, each for its plan node
        // (`NodeTables::binds_id`, `NodeTables::view`).
        let site = |v| self.tables.zip((self.site_of)(v));
        let own = |v| site(v).is_some_and(|(t, site)| t.binds_id(site));
        let named = |v| site(v).map_or(v, |(_, site)| NodeTables::view(site));
        let resolve = |from: ViewId, target: &str| match src.resolve(from, target) {
            Some(to) if own(to) => src.resolve_among(from, target, &|v| !own(v)).map(named),
            to => to.map(named),
        };
        let mut props = props_of(&node);
        let symbol_style = symbol_style.at(&node, tag, &props);
        // A decoration's and an atom kind's paint rows as CSS text by name (LLP 1114.007, 1045.000 D3).
        for name in ["data-decoration-styles", "data-atom-styles"] {
            if let Some(raw) = props.get(name) {
                let css = crate::css::decoration_styles(raw, &self.fonts);
                props.insert(name.into(), css);
            }
        }
        super::element::router_press(&mut props, self.presses.get(&id).copied());
        svg_props_of(&resolve, &node, &mut props, (!own(id)).then(|| named(id)));
        // A page scroller in a route `navigation.project` hides is off the
        // page (`markDocument`): an inner scroller, not the document's.
        let route_hidden = self.routes.get(&id).is_some_and(|r| r.hidden);
        let page_scroller = props
            .get("data-scrolldocument")
            .is_some_and(|v| v == "true");
        let offpage = page_scroller && (route_hidden || self.hidden > 0);
        self.scroll_document |= page_scroller && !offpage;
        let mut text = match src.with_style_rows(id, css_style_of(&resolve, &node)) {
            Cow::Borrowed(style) => {
                let fonts = &self.fonts;
                self.css
                    .entry(style as *const exact_kernel::StyleProps as usize)
                    .or_insert_with(|| {
                        if src.js_styles() {
                            css::css_text_relative(style, fonts).0
                        } else {
                            css::css_text(style, fonts).0
                        }
                    })
                    .clone()
            }
            Cow::Owned(style) if src.js_styles() => css::css_text_relative(&style, &self.fonts).0,
            Cow::Owned(style) => css::css_text(&style, &self.fonts).0,
        };
        if src.js_styles() {
            css::text_style::fills(&node, &mut text);
        }
        animations(node.style, &mut self.keyframes);
        let children = src.children(id);
        let paint = self.isolation.get(&id).copied().unwrap_or_default();
        let isolated = paint.isolated || paint.own.policy;
        let holds = children.len() == 1
            && src.facts(children[0]).is_some_and(|c| {
                let handled = self
                    .handlers
                    .get(&children[0])
                    .is_some_and(|k| !k.is_empty());
                folds(&c, &node, above.as_ref(), true, handled)
            });
        let css = blocks(
            contents(
                host_css_with_assets(
                    &node,
                    above.as_ref(),
                    text,
                    tag,
                    self.tables.map(|t| &t.media_assets),
                ),
                folded,
                self.touch > 0,
            ),
            holds,
            &node,
        );
        let mut style = layers::with_isolation(css, isolated);
        let kept = self.computed.is_some().then(|| style.clone());
        // `glue.js` create: a canvas is a `div` holding the surface element.
        let element = if tag == "canvas" { "div" } else { tag };
        bars::mark_sites(self.src, &node, &children, &mut self.sites);
        let chosen = (element == "select").then(|| props.get("value").cloned());
        // A waiting keyed row is opaque to adoption. Its complete paint
        // summary lets the JS target decide siblings without visiting it.
        // Its parent and siblings can change before it adopts: keep inputs,
        // not their current effects on z applicability or text-flow policy.
        let holds_layout = children.iter().any(|c| {
            src.facts(*c)
                .is_some_and(|c| c.style.mask.has(exact_kernel::StyleId::LayoutTransition))
        });
        let waiting = paint_order::own_from(Facts {
            style: node.style,
            props: node.props,
            kind: node.node_type,
            root: node.is_root,
            parent_display: None,
            beside_exclusion: false,
            holds_layout_transition: holds_layout,
        });
        // Bits mirror paint.js's template facts, plus descendant potentials.
        let flags = u16::from(waiting.positioned)
            | (u16::from(waiting.stacks && !waiting.policy) << 1)
            | (u16::from(waiting.policy) << 2)
            | (u16::from(waiting.outside) << 3)
            | (u16::from(paint.potentials.z) << 4)
            | (u16::from(paint.potentials.level0) << 5)
            | (u16::from(node.style.isolation == exact_kernel::Isolation::Isolate) << 6)
            | (u16::from(node.is_root) << 7)
            | (u16::from(node.style.mask.has(exact_kernel::StyleId::LayoutTransition)) << 8)
            | (u16::from(node.style.position_type.is_out_of_flow()) << 9)
            | (u16::from(node.style.wrap_flow == exact_kernel::WrapFlow::Both) << 10)
            | (u16::from(node.node_type == exact_kernel::NodeType::Text) << 11)
            | (u16::from(matches!(
                node.style.display,
                exact_kernel::Display::Flex | exact_kernel::Display::Grid
            )) << 12);
        let z = assets::nodes::z_index(node.style).map_or_else(|| "null".into(), |z| z.to_string());
        let mut attrs: Vec<(String, Option<String>)> = Vec::new();
        if element == "img" {
            let decoding = match props.get("decoding").map(String::as_str) {
                Some(w @ ("sync" | "auto" | "async")) => w,
                _ => "async",
            };
            attrs.push(("decoding".into(), Some(decoding.into())));
            if decoding != "sync" && (self.lazy)(id) {
                attrs.push(("loading".into(), Some("lazy".into())));
            }
        }
        let mut content: Option<String> = None;
        let mut markup: Option<String> = None;
        for (name, value) in &props {
            match name.as_str() {
                "decoding" if element == "img" => {}
                "aria-keyshortcuts" if exact_plan::shortcut::portable(value) => {}
                "data-listitemkey" => attrs.push(self.keys.attr(id, &self.anchors, node, value)?),
                // As the JavaScript runtime keeps it (focus.js `autofocusProp`): the browser
                // focuses the served field at load, and a false one is kept for the agent's tree.
                "autofocus" if self.tables.is_some() => attrs.push(if value == "true" {
                    (name.clone(), None)
                } else {
                    ("data-autofocus".into(), Some("false".into()))
                }),
                // Browser-owned state the glue keeps in JavaScript.
                "scrollFollowEnd" | "scrollTop" | "scrollLeft" | "autofocus" => {}
                "src" if element == "img" && value.starts_with("symbol:") => attrs.push((
                    name.clone(),
                    Some(document_symbol(value, &props, symbol_style, &mut style)),
                )),
                // `el.textContent = value` while it has no element children:
                // a canvas already holds its surface.
                "text" => {
                    if tag != "canvas" && !value.is_empty() {
                        content = Some(value.clone());
                    }
                }
                "markupPieces" => markup = Some(value.clone()),
                "data-action" => {
                    attrs.push((name.clone(), Some(value.clone())));
                    style.push_str("touch-action:none;");
                }
                // `writeValue`: an input's value and a button's (a reflected
                // attribute) are the element's; a textarea's is its text.
                "value" => match element {
                    // `progress` is HTML's `<progress value max>` (LLP 1116 D8): without
                    // its value a determinate bar is written indeterminate.
                    "input" | "button" | "option" | "progress" => {
                        attrs.push((name.clone(), Some(value.clone())));
                    }
                    "textarea" => content = Some(value.clone()),
                    _ => {}
                },
                "checked" | "inert" | "disabled" | "readonly" | "multiple" => {
                    if value == "true" {
                        attrs.push((name.clone(), None));
                    }
                }
                "autoplay"
                | "controls"
                | "loop"
                | "muted"
                | "playsinline"
                | "disablepictureinpicture"
                | "disableremoteplayback"
                    if element == "video" || element == "audio" =>
                {
                    if value == "true" {
                        attrs.push((name.clone(), None));
                    }
                }
                // `navigates` + `navigableURL`, `frameURL`: a refused link
                // loses its href; a refused frame shows about:blank.
                "href" if !navigable(value) => {}
                "src" if element == "iframe" && frame_app_source(value) => {
                    attrs.push(("data-app-src".into(), Some(value.clone())));
                }
                "src"
                    if element == "iframe"
                        && !frame_navigable(value, props.get("sandbox").map(String::as_str)) =>
                {
                    attrs.push((name.clone(), Some("about:blank".into())));
                }
                _ => {
                    let value = self
                        .tables
                        .map(|t| rewrite_media_asset(&t.media_assets, element, name, value))
                        .map(Cow::into_owned)
                        .unwrap_or_else(|| value.clone());
                    attrs.push((name.clone(), Some(value)));
                }
            }
        }
        if element == "option" {
            if let Some(selected) = &self.select {
                let value = props
                    .get("value")
                    .cloned()
                    .unwrap_or_else(|| option_label(src, id));
                if &value == selected {
                    attrs.push(("selected".into(), None));
                    self.select = None;
                }
            }
        }
        if let (Some(computed), Some(css)) = (self.computed.as_mut(), kept) {
            computed.push((id, tag.into(), props, css));
        }
        // `navigation.project`: routes other than the selected one (and the
        // one under a selected modal) are hidden; every route but the
        // selected one is inert.
        if let Some(route) = self.routes.get(&id).copied() {
            if route.hidden {
                style.push_str("visibility:hidden;");
            }
            if route.inert && !attrs.iter().any(|(n, _)| n == "inert") {
                attrs.push(("inert".into(), None));
            }
        }
        if offpage {
            attrs.push(("data-exact-offpage".into(), None));
        }
        if self.page.contains(&id) {
            attrs.push(("data-exact-frame".into(), None));
        }
        if self.bars.contains(&id) {
            attrs.push(("data-exact-bar".into(), None));
        }
        if self.sites.contains(&id) {
            attrs.push(("data-exact-site".into(), None));
        }
        if self.unbuilt.contains(&id) {
            attrs.push(("data-exact-unbuilt".into(), None));
        }
        if let Some(media_id) = self
            .tables
            .and_then(|t| (self.site_of)(id).and_then(|site| t.media.get(&site.0).copied()))
        {
            attrs.push(("data-exact-media".into(), Some(media_id.to_string())));
        }
        if let (Some(tables), Some(site)) = (self.tables, (self.site_of)(id)) {
            tables.write(site.0, &node, &mut attrs, &mut style);
        }
        // `attach`: the view id, and a tab stop for an element that hears
        // focus, blur or keys and is not one already.
        attrs.push(("data-view".into(), Some(id.to_string())));
        if let Some(kinds) = self.handlers.get(&id).filter(|kinds| !kinds.is_empty()) {
            self.controls.push(id);
            attrs.push((
                "data-exact-on".into(),
                Some({
                    let mut names = String::new();
                    for (i, kind) in kinds.iter().enumerate() {
                        if i > 0 {
                            names.push(' ');
                        }
                        names.push_str(kind.name());
                    }
                    names
                }),
            ));
        }
        let hears = self.handlers.get(&id).map_or(&[][..], Vec::as_slice);
        // An authored `tabindex` is explicit and wins, a negative one
        // included (LLP 1088 D7.3), as the runtimes' `hasAttribute` checks do.
        if super::element::tab_stop(element, self.first_root == Some(id), hears)
            && !attrs.iter().any(|(n, _)| n == "tabindex")
        {
            attrs.push(("tabindex".into(), Some("0".into())));
        }
        if !style.is_empty() {
            attrs.push(("style".into(), Some(style)));
        }
        // `paintWait` takes a summary left out as the template facts with no
        // z-index, which it is in most elements.
        let said = attrs
            .iter()
            .filter(|(n, _)| n == "data-exact-f" || n.starts_with("data-exact-f-"))
            .filter_map(|(_, v)| v.as_deref()?.parse::<u32>().ok())
            .fold(0, |bits, f| bits | f);
        // With the build's facts (the node table) the summary is paint.js's own: those facts
        // and the potentials. The kernel's bits name no control and count a z-index as stacking.
        let flags = match self.tables.is_some() && attrs.iter().any(|(n, _)| n == "data-exact-f") {
            true => {
                // A bound row's fact is in no attribute (tree.js `Pf`), and a row that waits to adopt is
                // decided by this summary alone. So it says what the kernel, which holds the bound rows,
                // decided of the node and the template's facts do not: that it is positioned, out of flow or
                // an exclusion, that it stacks (by a row other than a z-index that applies, which paint.js `own`
                // decides from the summary's z-index), or that it stacks by the host's policy (`given`: the
                // policy `own` reads from the facts).
                let given = said & 4 != 0
                    || said & 24576 == 24576 && (said & 32768 != 0 || said & 196608 == 196608);
                let bound = u32::from(waiting.positioned)
                    | u32::from(waiting.stacks && !waiting.policy && waiting.z.is_none()) << 1
                    | u32::from(waiting.policy && !given) << 2
                    | u32::from(node.style.position_type.is_out_of_flow()) << 9
                    | u32::from(node.style.wrap_flow == exact_kernel::WrapFlow::Both) << 10;
                said | bound
                    | u32::from(paint.potentials.z) << 4
                    | u32::from(paint.potentials.level0) << 5
                    | u32::from(holds_layout) << 2
            }
            false => u32::from(flags),
        };
        if flags != said || z != "null" {
            // As paint.js writes it: `JSON.stringify` of the bits and the `data-exact-zi` text.
            let z = if z == "null" { z } else { format!("\"{z}\"") };
            attrs.push(("data-exact-paint".into(), Some(format!("[{flags},{z}]"))));
        }
        // paint.js `paintFlush` marks a node that stacks by the host's policy alone; the node table may hold the
        // mark too.
        if self.tables.is_some()
            && paint.own.policy
            && !attrs.iter().any(|(name, _)| name == "data-exact-policy")
        {
            attrs.push(("data-exact-policy".into(), None));
        }
        self.open(id, element, &attrs)?;
        if matches!(element, "img" | "input" | "hr") {
            // Void: no content, no end tag.
            return Ok(());
        }
        if tag == "canvas" {
            self.open(
                id,
                "canvas",
                &[
                    ("data-surface".into(), None),
                    ("style".into(), Some(SURFACE_STYLE.into())),
                ],
            )?;
            self.out.push_str("</canvas>");
        }
        if let (Some(json), true) = (&markup, children.is_empty()) {
            // `renderMarkup`; a node's children replace its pieces.
            self.markup(id, json)?;
        } else if let Some(text) = &content {
            // The parser drops a newline right after `<textarea>`.
            if element == "textarea" && text.starts_with('\n') {
                self.out.push('\n');
            }
            escape(&mut self.out, text, false).map_err(refuse)?;
        }
        let (link, button) = (element == "a", element == "button");
        self.links += u32::from(link);
        self.buttons += u32::from(button);
        let touch = restricts_touch(&node);
        self.touch += u32::from(touch);
        self.hidden += u32::from(route_hidden);
        let outer = chosen.map(|value| std::mem::replace(&mut self.select, value));
        let only = children.len() == 1;
        let list = node.node_type == exact_kernel::NodeType::List
            && node.props.bool(PropId::Virtualized) != Some(true);
        for child in children.iter().copied() {
            self.anchor(|anchors| anchors.before(child));
            let item = if list {
                src.facts(child)
                    .filter(|c| !c.node_type.is_metadata())
                    .map(|c| {
                        let role = if node
                            .props
                            .str(PropId::AccessibilityRole)
                            .is_some_and(|r| !role_is(r, "list") && !role_is(r, "directory"))
                            || c.props
                                .str(PropId::AccessibilityRole)
                                .is_some_and(|r| role_is(r, "listitem"))
                        {
                            "presentation"
                        } else {
                            "listitem"
                        };
                        // Top layers do not count as modal-card body rows (navigation.js).
                        let layer = tag_of(&c, self.buttons > 0) == "dialog"
                            || c.props.str(PropId::Popover).is_some();
                        (role, if layer { "=\"layer\"" } else { "" })
                    })
            } else {
                None
            };
            if let Some((role, marker)) = item {
                self.out.push_str(&format!(
                    "<div role=\"{role}\" data-exact-list-item{marker} style=\"display:contents\">"
                ));
            }
            let handled = self.handlers.get(&child).is_some_and(|k| !k.is_empty());
            let fold = only
                && src
                    .facts(child)
                    .is_some_and(|c| folds(&c, &node, above.as_ref(), true, handled));
            self.element(child, Some(id), symbol_style, fold)?;
            if item.is_some() {
                self.out.push_str("</div>");
            }
        }
        self.anchor(|anchors| anchors.after(id));
        if let Some(outer) = outer {
            self.select = outer;
        }
        self.links -= u32::from(link);
        self.buttons -= u32::from(button);
        self.touch -= u32::from(touch);
        self.hidden -= u32::from(route_hidden);
        self.out.push_str("</");
        self.out.push_str(element);
        self.out.push('>');
        self.stream();
        Ok(())
    }

    /// The comments at one place among a parent's children ([`Writing::anchors`]): region anchors, or a head's.
    fn anchor(&mut self, count: impl Fn(&exact_runner::Anchors) -> u32) {
        let count = self.tables.and(self.anchors.as_ref()).map_or(0, count);
        (0..count).for_each(|_| self.out.push_str("<!---->"));
    }

    /// Hand the sink what has been written since, once it is a chunk.
    fn stream(&mut self) {
        if let Some(sink) = self.sink.as_mut() {
            if self.out.len() - self.sent >= STREAM_CHUNK {
                sink(&self.out[self.sent..]);
                self.sent = self.out.len();
            }
        }
    }

    fn open(
        &mut self,
        id: ViewId,
        element: &str,
        attrs: &[(String, Option<String>)],
    ) -> Result<(), DocumentError> {
        self.out.push('<');
        self.out.push_str(element);
        if element == "img" && self.hero == Some(id) {
            if self.prioritize_image {
                self.out.push_str(HeroImage::PRIORITY);
            } else {
                self.image_priority_at = Some(self.out.len());
            }
        }
        let runtime = self.style;
        let class = attrs.iter().find(|(n, _)| n == "class");
        let class = class.and_then(|(_, value)| value.as_deref());
        for (name, value) in attrs {
            // The runtime's form (`page::for_runtime`): a link keeps an
            // empty `data-view`, no other element one; a style goes without
            // what the element's class carries.
            if let Some(rewrite) = runtime {
                match (name.as_str(), value) {
                    ("data-view", _) if element == "a" => {
                        self.out.push_str(" data-view");
                        continue;
                    }
                    ("data-view", _) => continue,
                    ("style", Some(css)) if rewrite(class, css, &mut self.out) => continue,
                    _ => {}
                }
            }
            attribute(&mut self.out, name, value.as_deref().unwrap_or_default()).map_err(
                |reason| DocumentError {
                    view: id,
                    reason: format!("attribute `{name}`: {reason}"),
                },
            )?;
        }
        self.out.push('>');
        Ok(())
    }

    /// `renderMarkup`: each piece a `span`, or an `a` when it is a link to
    /// a navigable destination; newlines are `<br>`s. A list item's
    /// paragraph is a block `span` padded by its indent, its marker hung in
    /// the gutter by a negative `text-indent` (LLP 1045 D4).
    fn markup(&mut self, id: ViewId, json: &str) -> Result<(), DocumentError> {
        let refuse = |reason: String| DocumentError { view: id, reason };
        // At a paragraph's start; inside a list item's block.
        let (mut start, mut block) = (true, false);
        for piece in markup_pieces(json).map_err(refuse)? {
            let link = piece.flags & 8 != 0 && !piece.href.is_empty() && navigable(&piece.href);
            if link && self.links > 0 {
                return Err(refuse("a Markdown link inside a link".into()));
            }
            let hang = piece.flags & 32 != 0;
            let mut style = String::new();
            if piece.scale != "1" {
                style.push_str(&format!("font-size:{}em;", piece.scale));
            }
            if piece.weight != "0" {
                style.push_str(&format!("font-weight:{};", piece.weight));
            }
            if piece.flags & 1 != 0 {
                style.push_str("font-style:italic;");
            }
            if piece.flags & 2 != 0 {
                style.push_str("font-family:ui-monospace, monospace;");
            }
            if piece.flags & 4 != 0 {
                style.push_str("text-decoration:line-through;");
            }
            if piece.flags & 16 != 0 {
                style.push_str("opacity:0.62;");
            }
            if hang {
                style.push_str(
                    "display:inline-flex;justify-content:flex-end;width:40px;white-space:pre;text-indent:0;",
                );
            }
            let element = if link { "a" } else { "span" };
            let mut attrs = Vec::new();
            if let Some(kind) = &piece.atom {
                attrs.push(("data-exact-atom".to_owned(), Some(kind.clone())));
            }
            if !style.is_empty() {
                attrs.push(("style".to_owned(), Some(style)));
            }
            if link {
                attrs.push(("href".to_owned(), Some(piece.href.clone())));
                // It leaves the app, as natively: renderMarkup's rule (navigation.js).
                if super::element::leaves_app(&piece.href) {
                    attrs.push(("target".to_owned(), Some("_blank".to_owned())));
                    attrs.push(("rel".to_owned(), Some("external noopener".to_owned())));
                }
            }
            let lines: Vec<&str> = if hang {
                vec![piece.text.as_str()]
            } else {
                piece.text.split('\n').collect()
            };
            // One element per paragraph the piece is in, as the page makes them.
            let mut open = false;
            for (n, line) in lines.into_iter().enumerate() {
                if n > 0 {
                    if !open {
                        self.paragraph(id, (&mut start, &mut block), &piece.indent, hang)?;
                        self.open(id, element, &attrs)?;
                    }
                    self.out.push_str("<br></");
                    self.out.push_str(element);
                    self.out.push('>');
                    (open, start) = (false, true);
                }
                if !line.is_empty() {
                    if !open {
                        self.paragraph(id, (&mut start, &mut block), &piece.indent, hang)?;
                        self.open(id, element, &attrs)?;
                        open = true;
                    }
                    escape(&mut self.out, line, false).map_err(|e| refuse(e.to_owned()))?;
                }
            }
            if open {
                self.out.push_str("</");
                self.out.push_str(element);
                self.out.push('>');
            }
        }
        if block {
            self.out.push_str("</span>");
        }
        Ok(())
    }

    /// A paragraph begins at `state.0`: a list item's (a nonzero indent) is
    /// a block, closing the one before it, and a hung marker pulls its first
    /// line back by the gutter.
    fn paragraph(
        &mut self,
        id: ViewId,
        state: (&mut bool, &mut bool),
        indent: &str,
        hang: bool,
    ) -> Result<(), DocumentError> {
        let (start, block) = state;
        if !std::mem::take(start) {
            return Ok(());
        }
        if std::mem::take(block) {
            self.out.push_str("</span>");
        }
        if indent != "0" {
            let mut css = format!("display:block;padding-left:{indent}px;");
            if hang {
                css.push_str("text-indent:-40px;");
            }
            self.open(id, "span", &[("style".to_owned(), Some(css))])?;
            *block = true;
        }
        Ok(())
    }
}

/// The style of the surface element `glue.js` puts first in a canvas's `div`.
const SURFACE_STYLE: &str =
    "position:absolute;inset:0;width:100%;height:100%;display:block;z-index:-1";

/// An option without `value` uses its text (LLP 1069.001 D2).
fn option_label(src: &impl Source, id: ViewId) -> String {
    let mut text = String::new();
    let mut pending = vec![id];
    while let Some(id) = pending.pop() {
        if let Some(node) = src.facts(id) {
            text.push_str(node.props.str(PropId::Text).unwrap_or(""));
            pending.extend(src.children(id).iter().rev());
        }
    }
    exact_kernel::control::option_label(&text)
}

/// Append ` name`, or ` name="value"` escaped. An empty value is written
/// bare: the HTML parser reads `name` as `name=""`, and the JS render's DOM
/// (`dom.js` `attr`), which keeps no difference between a boolean attribute
/// and an empty one, writes it so.
fn attribute(out: &mut String, name: &str, value: &str) -> Result<(), &'static str> {
    out.push(' ');
    out.push_str(name);
    if !value.is_empty() {
        out.push_str("=\"");
        escape(out, value, true)?;
        out.push('"');
    }
    Ok(())
}

/// Append `text` escaped for HTML text (`attribute` false) or a
/// double-quoted attribute value. A carriage return is a reference (the
/// parser folds a literal one into a newline); a NUL has no spelling the
/// parser keeps.
fn escape(out: &mut String, text: &str, attribute: bool) -> Result<(), &'static str> {
    // Every byte that needs a reference is ASCII, so the runs between them
    // end on character boundaries and are copied whole.
    let mut run = 0;
    for (at, b) in text.bytes().enumerate() {
        let reference = match b {
            b'&' => "&amp;",
            b'<' => "&lt;",
            b'>' => "&gt;",
            b'"' if attribute => "&quot;",
            b'\r' => "&#13;",
            0 => return Err("a NUL character, which the HTML parser does not keep"),
            _ => continue,
        };
        out.push_str(&text[run..at]);
        out.push_str(reference);
        run = at + 1;
    }
    out.push_str(&text[run..]);
    Ok(())
}

// Resolve the first concrete ARIA role before supplying item semantics.
fn role_is(value: &str, wanted: &str) -> bool {
    let mut words = value
        .split(['\t', '\n', '\x0c', '\r', ' '])
        .filter(|r| !r.is_empty());
    let Some(first) = words.next() else {
        return false;
    };
    if first.eq_ignore_ascii_case(wanted) {
        return true;
    }
    let Some(next) = words.next() else {
        return false;
    };
    let known = |word: &str| {
        exact_kernel::ARIA_ROLES
            .iter()
            .any(|r| r.eq_ignore_ascii_case(word))
    };
    !known(first)
        && std::iter::once(next)
            .chain(words)
            .find(|r| known(r))
            .is_some_and(|r| r.eq_ignore_ascii_case(wanted))
}

#[cfg(test)]
#[path = "document_tests.rs"]
mod tests;
