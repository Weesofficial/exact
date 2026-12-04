//! A host's containing blocks (LLP 1115.002 D8.2): what a block that
//! changes costs, and what the fixtures in Chrome
//! (`tests/it/browser_host_block.rs`) cannot show.
use super::*;
use crate::{BlockAxis, HostBlock, StyleValue, TextMeasureRequest, TextMetrics};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

const OFFER: Offer = Offer::definite(800.0, 600.0);

/// Measurements by the first letter of the text measured: each subtree's
/// rows begin with its own.
struct Count(Rc<RefCell<BTreeMap<char, usize>>>);
impl TextMeasurer for Count {
    fn measure(&mut self, request: &TextMeasureRequest<'_>) -> TextMetrics {
        let first = request.runs[0].text.chars().next().unwrap_or(' ');
        *self.0.borrow_mut().entry(first).or_default() += 1;
        MonospaceMeasurer::default().measure(request)
    }
}

fn t(s: &str) -> StyleValue<'_> {
    StyleValue::Text(s.into())
}
fn n(x: f64) -> StyleValue<'static> {
    StyleValue::Number(x)
}
fn style(id: ViewId, rows: &[(StyleId, StyleValue)]) -> Op {
    let mut patch = StyleProps::default();
    for (row, value) in rows {
        patch.set_dynamic(*row, value).unwrap();
    }
    Op::SetStyle {
        id,
        patch: Box::new(patch),
    }
}
fn view(id: ViewId, node_type: NodeType, rows: &[(StyleId, StyleValue)]) -> [Op; 2] {
    [Op::CreateView { id, node_type }, style(id, rows)]
}
fn text(id: ViewId, value: &str) -> [Op; 2] {
    let prop = Op::SetProp {
        id,
        prop: PropId::Text,
        value: value.into(),
    };
    [
        Op::CreateView {
            id,
            node_type: NodeType::Text,
        },
        prop,
    ]
}
fn children(id: ViewId, children: impl IntoIterator<Item = ViewId>) -> Op {
    Op::SetChildren {
        id,
        children: children.into_iter().collect(),
    }
}
fn is(width: f32, height: f32) -> Option<HostBlock> {
    Some(HostBlock {
        tactic: Default::default(),
        width: BlockAxis::Is(width),
        height: BlockAxis::Is(height),
    })
}
fn at_most(width: f32, height: f32) -> Option<HostBlock> {
    Some(HostBlock {
        tactic: Default::default(),
        width: BlockAxis::AtMost(width),
        height: BlockAxis::AtMost(height),
    })
}
const FILL: [(StyleId, StyleValue); 7] = [
    (
        StyleId::PositionType,
        StyleValue::Text(std::borrow::Cow::Borrowed("absolute")),
    ),
    (StyleId::Left, StyleValue::Number(0.0)),
    (StyleId::Right, StyleValue::Number(0.0)),
    (StyleId::Top, StyleValue::Number(0.0)),
    (StyleId::Bottom, StyleValue::Number(0.0)),
    (
        StyleId::Display,
        StyleValue::Text(std::borrow::Cow::Borrowed("flex")),
    ),
    (
        StyleId::FlexDirection,
        StyleValue::Text(std::borrow::Cow::Borrowed("column")),
    ),
];

/// A page of a title, a stack holding three routes and a footer; each
/// route a column of wrapping paragraphs: two panes' and a sheet's.
const ROWS: u32 = 30;
const ROUTES: [(ViewId, char); 3] = [(10, 'A'), (20, 'B'), (30, 'S')];
fn rows_of(route: ViewId) -> std::ops::Range<ViewId> {
    route * 100..route * 100 + ROWS
}
fn page(counts: &Rc<RefCell<BTreeMap<char, usize>>>) -> Kernel {
    let mut k = Kernel::new(Box::new(Count(counts.clone())));
    let mut ops = Vec::new();
    let column = [
        (StyleId::Display, t("flex")),
        (StyleId::FlexDirection, t("column")),
    ];
    ops.extend(view(1, NodeType::View, &column));
    ops.push(style(1, &[(StyleId::Height, StyleValue::Percent(100.0))]));
    ops.extend(text(2, "Page title, the page's own"));
    let stack = [
        (StyleId::FlexGrow, n(1.0)),
        (StyleId::PositionType, t("relative")),
    ];
    ops.extend(view(3, NodeType::View, &stack));
    ops.extend(text(4, "Page footer"));
    for (route, letter) in ROUTES {
        ops.extend(view(route, NodeType::View, &FILL));
        for row in rows_of(route) {
            let words = "words that wrap at a pane's width and not at a wide one";
            ops.extend(text(row, &format!("{letter}{row} {words}")));
        }
        ops.push(children(route, rows_of(route)));
    }
    ops.extend([
        children(3, ROUTES.map(|r| r.0)),
        children(1, [2, 3, 4]),
        Op::AttachRoot { id: 1 },
    ]);
    k.apply(0, 1, &ops).unwrap();
    k
}

#[test]
fn a_pane_sizes_its_roots_border_box_and_releases_it_to_the_row() {
    let mut k = Kernel::with_monospace();
    let mut ops = Vec::from(view(
        1,
        NodeType::View,
        &[(StyleId::Display, t("flex")), (StyleId::Height, n(400.0))],
    ));
    ops.extend(view(
        2,
        NodeType::View,
        &[(StyleId::Width, n(200.0)), (StyleId::PaddingLeft, n(20.0))],
    ));
    ops.extend([children(1, [2]), Op::AttachRoot { id: 1 }]);
    k.apply(0, 1, &ops).unwrap();
    let size = |k: &mut Kernel| {
        k.compute_layout(1, OFFER).unwrap();
        let rect = k.node(2).unwrap().frame;
        (rect.width, rect.height)
    };
    assert_eq!(size(&mut k), (220.0, 400.0));
    for width in [260.0, 170.0] {
        k.set_host_block(
            2,
            Some(HostBlock {
                tactic: Default::default(),
                width: BlockAxis::Fill(width),
                height: BlockAxis::Fill(500.0),
            }),
        )
        .unwrap();
        assert_eq!(size(&mut k), (width, 500.0));
    }
    k.set_host_block(2, None).unwrap();
    assert_eq!(size(&mut k), (220.0, 400.0));
}

#[test]
fn laid_out_node_ignores_unrelated_host_blocks() {
    use super::block::HELD_COMPARISONS;
    let mut k = Kernel::with_monospace();
    let children_ids = 2..402;
    let mut ops = Vec::from(view(1, NodeType::View, &[]));
    for id in children_ids.clone() {
        ops.extend(view(id, NodeType::View, &[]));
    }
    ops.extend([children(1, children_ids.clone()), Op::AttachRoot { id: 1 }]);
    k.apply(0, 1, &ops).unwrap();
    k.compute_layout(1, OFFER).unwrap();
    let root = k.node(1).unwrap();
    let (key, frame) = (root.key, root.frame);
    let root_comparisons = |k: &Kernel| {
        HELD_COMPARISONS.set(0);
        assert_eq!(k.laid_out_node(key).unwrap().frame, frame);
        HELD_COMPARISONS.get()
    };
    let before = root_comparisons(&k);
    for id in children_ids {
        k.set_host_block(id, is(10.0, 10.0)).unwrap();
    }
    k.compute_layout(1, OFFER).unwrap();
    let after = root_comparisons(&k);
    assert_eq!([before, after], [0, 0]);
}

/// D8.3: when one block's constraints change, the other subtrees and the
/// page around them are not laid out again. Counted four ways: paragraphs
/// measured (by subtree), leaves the engine laid out, nodes publication
/// visited, and the nodes the receipt names (what `perf` counts as moved).
#[test]
fn a_block_that_changes_lays_out_its_subtree_alone() {
    let counts = Rc::new(RefCell::new(BTreeMap::new()));
    let mut k = page(&counts);
    k.set_host_block(10, is(300.0, 500.0)).unwrap();
    k.set_host_block(20, is(480.0, 500.0)).unwrap();
    k.set_host_block(30, at_most(400.0, 300.0)).unwrap();
    let step = |k: &mut Kernel, what: &str, act: &mut dyn FnMut(&mut Kernel)| {
        counts.borrow_mut().clear();
        let before = k.tree().work;
        act(k);
        let receipt = k.compute_layout(1, OFFER).unwrap();
        let after = k.tree().work;
        let measured = counts.borrow().clone();
        // Which route each named node is under ('P': the page's own).
        let mut named = BTreeMap::<char, usize>::new();
        for key in &receipt.updated {
            let id = k.node_by_key(*key).unwrap().id;
            let route = ROUTES
                .iter()
                .find(|(r, _)| id == *r || rows_of(*r).contains(&id));
            *named.entry(route.map_or('P', |r| r.1)).or_default() += 1;
        }
        let (visited, leaves) = (after.0 - before.0, after.1 - before.1);
        println!("{what}: measured {measured:?}, leaves laid out {leaves}, published {visited}, named {named:?}");
        (measured, leaves, visited, named)
    };
    let only = |map: &BTreeMap<char, usize>, letter: char| {
        map.keys().copied().collect::<Vec<_>>() == vec![letter]
    };
    let nodes = k.live_count();
    let (measured, _, visited, _) = step(&mut k, "first layout", &mut |_| {});
    assert_eq!(
        measured.len(),
        4,
        "every subtree's text is measured once: {measured:?}"
    );
    assert_eq!(visited, nodes);
    let still = step(&mut k, "nothing changed", &mut |_| {});
    assert_eq!(still, (BTreeMap::new(), 0, 0, BTreeMap::new()));
    // A divider moves: pane A is narrower, pane B is as it was.
    let (measured, leaves, visited, named) = step(&mut k, "pane A 300 to 240", &mut |k| {
        k.set_host_block(10, is(240.0, 500.0)).unwrap();
    });
    assert!(
        only(&measured, 'A') && only(&named, 'A'),
        "{measured:?} {named:?}"
    );
    assert!(
        leaves >= ROWS as usize && leaves <= 6 * ROWS as usize,
        "{leaves}"
    );
    assert_eq!(visited, ROWS as usize + 1, "pane A's rows and its root");
    assert_eq!(k.host_block_size(10), Some((240.0, 500.0)));
    // The same size again is no change at all.
    let same = step(&mut k, "pane A 240 again", &mut |k| {
        k.set_host_block(10, is(240.0, 500.0)).unwrap();
    });
    assert_eq!(same, (BTreeMap::new(), 0, 0, BTreeMap::new()));
    // The sheet's content grows: the sheet's subtree, and its used size.
    let before = k.host_block_size(30).unwrap();
    let (measured, leaves, _, named) = step(&mut k, "a sheet row's text grows", &mut |k| {
        let longer = "S and now three lines of it, ".repeat(6);
        let grow = Op::SetProp {
            id: 3003,
            prop: PropId::Text,
            value: longer.into(),
        };
        k.apply(0, 2, &[grow]).unwrap();
    });
    assert!(
        only(&measured, 'S') && only(&named, 'S'),
        "{measured:?} {named:?}"
    );
    assert!(leaves > 0 && leaves <= 13 * ROWS as usize, "{leaves}");
    let after = k.host_block_size(30).unwrap();
    assert!(
        after.1 > before.1 || after.1 == 300.0,
        "{before:?} {after:?}"
    );
    // The page's own text changes: no block's subtree is touched.
    let (measured, _, _, named) = step(&mut k, "the page's title changes", &mut |k| {
        let title = Op::SetProp {
            id: 2,
            prop: PropId::Text,
            value: "Page title, changed and longer than it was".into(),
        };
        k.apply(0, 3, &[title]).unwrap();
    });
    assert!(
        only(&measured, 'P') && named.keys().all(|l| *l == 'P'),
        "{measured:?} {named:?}"
    );
    // The window resizes: the page, and no pane.
    let (measured, _, _, named) = {
        counts.borrow_mut().clear();
        let receipt = k.compute_layout(1, Offer::definite(900.0, 700.0)).unwrap();
        let in_route = |key: &NodeKey| {
            let id = k.node_by_key(*key).unwrap().id;
            ROUTES
                .iter()
                .any(|(r, _)| id == *r || rows_of(*r).contains(&id))
        };
        let named = receipt.updated.iter().filter(|key| in_route(key)).count();
        println!(
            "window 800x600 to 900x700: measured {:?}, block nodes named {named}",
            counts.borrow()
        );
        (counts.borrow().clone(), 0, 0, named)
    };
    assert!(
        measured.keys().all(|l| *l == 'P') && named == 0,
        "{measured:?} {named}"
    );
}

/// A route with a block inside a box the host replaced whole (a tab not
/// yet built, LLP 1075.003 §9.12) is not laid out: none of its text is
/// measured. Given back, it is laid out as one never replaced is.
/// A route its host will present with a block of its own waits for it (LLP 1123, "a presented owner waits for its
/// block"): until the host gives the block, none of it is laid out, measured or placed, and its geometry is
/// unavailable; given the block, it is laid out there once, as a layout that had the block from the start lays it out.
#[test]
fn a_pending_route_is_laid_out_only_in_its_block() {
    let counts = Rc::new(RefCell::new(BTreeMap::new()));
    let mut k = page(&counts);
    let (route, letter) = ROUTES[0];
    assert!(k.set_pending(route, true).unwrap());
    k.compute_layout(1, OFFER).unwrap();
    assert!(
        !counts.borrow().contains_key(&letter),
        "{:?}",
        counts.borrow()
    );
    for id in std::iter::once(route).chain(rows_of(route)) {
        assert!(k.laid_out_frame(k.node(id).unwrap().key).is_none(), "{id}");
    }
    counts.borrow_mut().clear();
    k.set_host_block(route, is(300.0, 500.0)).unwrap();
    k.compute_layout(1, OFFER).unwrap();
    assert!(
        counts.borrow().contains_key(&letter),
        "{:?}",
        counts.borrow()
    );
    // The block ended the wait
    assert!(!k.set_pending(route, false).unwrap());
    let mut fresh = page(&Rc::new(RefCell::new(BTreeMap::new())));
    fresh.set_host_block(route, is(300.0, 500.0)).unwrap();
    fresh.compute_layout(1, OFFER).unwrap();
    for id in std::iter::once(route).chain(rows_of(route)) {
        let (a, b) = (k.node(id).unwrap().frame, fresh.node(id).unwrap().frame);
        assert!(a.bits_eq(b), "{id}: {a:?} {b:?}");
    }
    // A route its host has placed does not wait
    assert!(!k.set_pending(route, true).unwrap());
}

#[test]
fn a_block_in_a_box_replaced_whole_waits_for_the_box() {
    let counts = Rc::new(RefCell::new(BTreeMap::new()));
    let mut k = page(&counts);
    k.set_host_cover(3, Some(HostCover::Whole)).unwrap();
    for (route, _) in ROUTES {
        k.set_host_block(route, is(300.0, 500.0)).unwrap();
    }
    k.compute_layout(1, OFFER).unwrap();
    assert_eq!(
        counts.borrow().keys().copied().collect::<String>(),
        "P",
        "{:?}",
        counts.borrow()
    );
    k.set_host_cover(3, None).unwrap();
    counts.borrow_mut().clear();
    k.compute_layout(1, OFFER).unwrap();
    assert_eq!(
        counts.borrow().keys().copied().collect::<String>(),
        "ABS",
        "{:?}",
        counts.borrow()
    );
    let mut fresh = page(&Rc::new(RefCell::new(BTreeMap::new())));
    for (route, _) in ROUTES {
        fresh.set_host_block(route, is(300.0, 500.0)).unwrap();
    }
    fresh.compute_layout(1, OFFER).unwrap();
    for (route, _) in ROUTES {
        for id in std::iter::once(route).chain(rows_of(route)) {
            let (a, b) = (k.node(id).unwrap().frame, fresh.node(id).unwrap().frame);
            assert!(a.bits_eq(b), "{id}: {a:?} {b:?}");
        }
        assert_eq!(k.host_block_size(route), fresh.host_block_size(route));
    }
}

/// A block shown, then replaced whole (its root, then the box holding it),
/// then given back: replaced, its frames and used size are zero and sent;
/// given back, they are what they were, and sent again.
#[test]
fn a_shown_block_replaced_whole_is_hidden_and_given_back_as_it_was() {
    let mut k = laid_out(small());
    k.set_host_block(3, at_most(300.0, 200.0)).unwrap();
    k.compute_layout(1, OFFER).unwrap();
    let shown = k.node(4).unwrap().frame;
    assert_eq!(k.host_block_size(3), Some((150.0, 40.0)));
    let key = k.node(3).unwrap().key;
    for owner in [3, 2] {
        k.set_host_cover(owner, Some(HostCover::Whole)).unwrap();
        let receipt = k.compute_layout(1, OFFER).unwrap();
        assert_eq!(k.host_block_size(3), Some((0.0, 0.0)), "replaced: {owner}");
        assert_eq!(k.node(4).unwrap().frame.width, 0.0, "replaced: {owner}");
        assert_eq!(k.laid_out_frame(k.node(4).unwrap().key), None);
        assert!(receipt.updated.contains(&key), "replaced: {owner}");
        k.set_host_cover(owner, None).unwrap();
        let receipt = k.compute_layout(1, OFFER).unwrap();
        assert_eq!(
            k.host_block_size(3),
            Some((150.0, 40.0)),
            "given back: {owner}"
        );
        assert!(
            k.node(4).unwrap().frame.bits_eq(shown),
            "given back: {owner}"
        );
        assert!(receipt.updated.contains(&key), "given back: {owner}");
    }
}

/// LLP 1141.004 D2: a box a bar replaces takes no space, as one replaced
/// whole does, and what it holds is hidden, but a block its host gives a node
/// inside it is laid out and shown, since the bar shows that node in a view
/// of its own. Replaced whole instead, the block waits; covered by the bar
/// again, it is as it was; taken back, it is hidden with the box.
#[test]
fn a_block_given_inside_a_bars_box_is_laid_out_and_shown() {
    let mut k = laid_out(small());
    let hidden = |k: &Kernel, id| {
        k.arena
            .flags(k.arena.slot_of(id).unwrap())
            .has(NodeFlags::HIDDEN)
    };
    let width = |k: &Kernel, id| k.node(id).unwrap().frame.width;
    k.set_host_cover(2, Some(HostCover::Bar)).unwrap();
    k.compute_layout(1, OFFER).unwrap();
    assert_eq!(width(&k, 4), 0.0, "no block: hidden with the box");
    k.set_host_block(3, at_most(300.0, 200.0)).unwrap();
    k.compute_layout(1, OFFER).unwrap();
    assert_eq!(k.host_block_size(3), Some((150.0, 40.0)));
    assert!(!hidden(&k, 3) && !hidden(&k, 4));
    let shown = k.node(4).unwrap().frame;
    assert_eq!((shown.width, shown.height), (150.0, 40.0));
    assert_eq!(
        k.node(2).unwrap().frame.height,
        0.0,
        "the box takes no space"
    );
    k.set_host_cover(2, Some(HostCover::Whole)).unwrap();
    k.compute_layout(1, OFFER).unwrap();
    assert_eq!(
        k.host_block_size(3),
        Some((0.0, 0.0)),
        "replaced whole: waits"
    );
    assert!(hidden(&k, 4));
    k.set_host_cover(2, Some(HostCover::Bar)).unwrap();
    k.compute_layout(1, OFFER).unwrap();
    assert!(k.node(4).unwrap().frame.bits_eq(shown), "the bar's again");
    assert!(!hidden(&k, 4));
    k.set_host_block(3, None).unwrap();
    k.compute_layout(1, OFFER).unwrap();
    assert_eq!(width(&k, 4), 0.0, "taken back: hidden with the box");
}

fn laid_out(ops: Vec<Op>) -> Kernel {
    let mut k = Kernel::with_monospace();
    k.apply(0, 1, &ops).unwrap();
    k.compute_layout(1, OFFER).unwrap();
    k
}

#[test]
fn a_stretched_results_root_bounds_an_auto_height_scroller() {
    let mut ops = Vec::new();
    ops.extend(view(1, NodeType::View, &[]));
    ops.extend(view(
        2,
        NodeType::View,
        &[
            (StyleId::Display, t("flex")),
            (StyleId::FlexDirection, t("column")),
            (StyleId::MarginTop, n(8.0)),
            (StyleId::PaddingTop, n(10.0)),
        ],
    ));
    ops.extend(view(
        3,
        NodeType::ScrollView,
        &[(StyleId::FlexGrow, n(1.0)), (StyleId::MinHeight, n(0.0))],
    ));
    ops.extend(view(4, NodeType::View, &[(StyleId::Height, n(500.0))]));
    ops.extend([
        children(3, [4]),
        children(2, [3]),
        children(1, [2]),
        Op::AttachRoot { id: 1 },
    ]);
    let mut k = laid_out(ops);
    let viewport = |height| HostBlock {
        width: BlockAxis::Stretch(300.0),
        height: BlockAxis::Stretch(height),
        tactic: Default::default(),
    };
    for height in [300.0, 200.0] {
        k.set_host_block(2, Some(viewport(height))).unwrap();
        k.compute_layout(1, OFFER).unwrap();
        assert_eq!(k.node(3).unwrap().frame.height, height - 18.0);
        assert_eq!(k.node(4).unwrap().frame.height, 500.0);
    }
    k.apply(0, 2, &[style(2, &[(StyleId::Height, n(120.0))])])
        .unwrap();
    k.compute_layout(1, OFFER).unwrap();
    assert_eq!(k.node(3).unwrap().frame.height, 120.0);
}

/// A root, a holder and a route with one child, 150 by 40.
fn small() -> Vec<Op> {
    let half = [(StyleId::Width, n(150.0)), (StyleId::Height, n(40.0))];
    let mut ops = Vec::new();
    ops.extend(view(1, NodeType::View, &[(StyleId::Height, n(600.0))]));
    ops.extend(view(2, NodeType::View, &[(StyleId::Height, n(100.0))]));
    ops.extend(view(3, NodeType::View, &[]));
    ops.extend(view(4, NodeType::View, &half));
    ops.extend([
        children(3, [4]),
        children(2, [3]),
        children(1, [2]),
        Op::AttachRoot { id: 1 },
    ]);
    ops
}

#[test]
fn a_hidden_root_lays_nothing_out_and_its_used_size_is_zero() {
    let mut k = laid_out(small());
    k.set_host_block(3, at_most(300.0, 200.0)).unwrap();
    k.compute_layout(1, OFFER).unwrap();
    let shown = k.node(4).unwrap().frame;
    assert_eq!(k.host_block_size(3), Some((150.0, 40.0)));
    assert_eq!((shown.width, shown.height), (150.0, 40.0));
    let hidden = |k: &Kernel, id| {
        k.arena
            .flags(k.arena.slot_of(id).unwrap())
            .has(NodeFlags::HIDDEN)
    };
    // Its own `display: none`, then an ancestor's, which touches no node of
    // the subtree: both hide it, and showing again lays it out as it was.
    for owner in [3, 2] {
        k.apply(0, 2, &[style(owner, &[(StyleId::Display, t("none"))])])
            .unwrap();
        let receipt = k.compute_layout(1, OFFER).unwrap();
        assert!(hidden(&k, 3) && hidden(&k, 4), "hidden by {owner}");
        assert_eq!(k.host_block_size(3), Some((0.0, 0.0)));
        assert_eq!(k.node(4).unwrap().frame.width, 0.0);
        assert!(receipt.updated.contains(&k.node(3).unwrap().key));
        assert_eq!(k.laid_out_frame(k.node(4).unwrap().key), None);
        k.apply(0, 3, &[style(owner, &[(StyleId::Display, t("block"))])])
            .unwrap();
        let receipt = k.compute_layout(1, OFFER).unwrap();
        assert!(!hidden(&k, 3) && !hidden(&k, 4));
        assert_eq!(k.host_block_size(3), Some((150.0, 40.0)));
        assert!(k.node(4).unwrap().frame.bits_eq(shown));
        assert!(receipt.updated.contains(&k.node(3).unwrap().key));
    }
}

#[test]
fn a_cover_applies_inside_a_block() {
    // What a bar covers of a route is padding inside the route's block, as
    // an iPad column's bar will be: the same boxes as that padding written.
    let mut covered = laid_out(small());
    covered.set_host_block(3, is(300.0, 200.0)).unwrap();
    covered
        .set_host_cover(3, Some(HostCover::Edges([44.0, 0.0, 0.0, 10.0])))
        .unwrap();
    covered.compute_layout(1, OFFER).unwrap();
    let mut written = small();
    written.push(style(
        3,
        &[
            (StyleId::PaddingTop, n(44.0)),
            (StyleId::PaddingLeft, n(10.0)),
        ],
    ));
    let mut written = laid_out(written);
    written.set_host_block(3, is(300.0, 200.0)).unwrap();
    written.compute_layout(1, OFFER).unwrap();
    for id in [3, 4] {
        let (a, b) = (
            covered.node(id).unwrap().frame,
            written.node(id).unwrap().frame,
        );
        assert!(a.bits_eq(b), "{id}: {a:?} {b:?}");
    }
    assert_eq!(covered.node(4).unwrap().frame.y, 44.0);
}

#[test]
fn refusals_and_a_destroyed_root() {
    let mut k = laid_out(small());
    let refused = |r: Result<(), KernelError>| matches!(r, Err(KernelError::Layout(_)));
    assert!(
        refused(k.set_host_block(1, is(10.0, 10.0))),
        "a root has its offer"
    );
    assert!(refused(k.set_host_block(99, is(10.0, 10.0))));
    assert!(refused(k.set_host_block(3, is(f32::NAN, 10.0))));
    assert!(refused(k.set_host_block(3, at_most(10.0, -1.0))));
    assert_eq!(k.host_block(3), None);
    k.set_host_block(3, is(300.0, 200.0)).unwrap();
    assert_eq!(k.host_block(3), is(300.0, 200.0));
    // A viewport unit is the window's whatever block the node is in.
    k.apply(0, 2, &[style(4, &[(StyleId::Width, t("50vw"))])])
        .unwrap();
    k.compute_layout(1, OFFER).unwrap();
    assert_eq!(k.node(4).unwrap().frame.width, 400.0);
    assert_eq!(k.env().viewport_width, 800.0);
    // Reads of what layout did are in the block's space, from its root.
    let key = k.node(4).unwrap().key;
    let (frame, _) = k.measure_auto_height(key).unwrap();
    assert_eq!((frame.x, frame.y, frame.width), (0.0, 0.0, 400.0));
    assert_eq!(
        k.fit_content_height(k.node(3).unwrap().key),
        Some(40.0),
        "a block's root fits its content at the block's width"
    );
    // A node that is destroyed takes its block with it.
    k.apply(0, 3, &[children(2, []), Op::DestroyView { id: 3 }])
        .unwrap();
    assert_eq!(k.host_block(3), None);
    assert!(!k.arena.blocks.any());
    k.compute_layout(1, OFFER).unwrap();
}

#[test]
fn a_hairline_in_a_block_is_the_displays_and_a_new_scale_lays_that_subtree_out() {
    // The display's scale is the window's fact, as the root font size is
    // (LLP 1115.000 D10.3), resolved into rows at a commit: no block scopes
    // it. A sheet as tall as its content, its route under a hairline edge.
    let mut ops = small();
    let edge = [
        (StyleId::BorderWidthTop, t("-exact-hairline")),
        (StyleId::BorderStyleTop, t("solid")),
    ];
    ops.push(style(3, &edge));
    let mut k = laid_out(ops);
    k.set_host_block(3, at_most(300.0, 200.0)).unwrap();
    k.compute_layout(1, OFFER).unwrap();
    assert_eq!(k.host_block_size(3), Some((150.0, 41.0)));
    assert_eq!(k.set_display_scale(2.0), Ok(true));
    k.apply(0, 2, &[]).unwrap();
    let receipt = k.compute_layout(1, OFFER).unwrap();
    assert_eq!(k.host_block_size(3), Some((150.0, 40.5)));
    assert_eq!(k.node(4).unwrap().frame.y, 0.5);
    // The page around the block is not named: its boxes did not move.
    let named = receipt.updated.iter();
    let mut named: Vec<_> = named.map(|key| k.node_by_key(*key).unwrap().id).collect();
    named.sort();
    assert_eq!(named, [3, 4]);
}

#[test]
fn an_authored_height_is_measured_inside_a_block_while_another_is_presented() {
    let mut ops = small();
    ops.push(style(4, &[(StyleId::BoxSizing, t("border-box"))]));
    let mut k = laid_out(ops);
    k.set_host_block(3, at_most(300.0, 200.0)).unwrap();
    let key = k.node(4).unwrap().key;
    let shown = PresentedHeight {
        node: key,
        epoch: k.epoch(),
        px: 90.0,
    };
    k.compute_layout_presented(1, OFFER, &[shown]).unwrap();
    assert_eq!(k.node(4).unwrap().frame.height, 90.0);
    assert_eq!(k.host_block_size(3), Some((150.0, 90.0)));
    let targets = k.measure_height_targets(1, OFFER, &[key]).unwrap();
    assert_eq!(
        targets[0].px, 40.0,
        "the authored height, read in its block's layout"
    );
    assert_eq!(
        k.node(4).unwrap().frame.height,
        90.0,
        "and nothing published"
    );
}

#[test]
fn block_limits_and_padding_resolve_math_in_the_window_environment() {
    let mut ops = small();
    ops.push(style(
        3,
        &[
            (StyleId::BoxSizing, t("border-box")),
            (StyleId::Width, n(300.0)),
            (StyleId::Height, n(300.0)),
            (StyleId::MaxWidth, t("min(90%, 50vw)")),
            (StyleId::MaxHeight, t("min(90%, 50vh)")),
            (StyleId::PaddingLeft, t("min(50%, 10vw)")),
            (StyleId::PaddingTop, t("max(5%, env(safe-area-inset-top))")),
        ],
    ));
    let mut k = Kernel::with_monospace();
    k.apply(0, 1, &ops).unwrap();
    k.set_host_block(3, at_most(300.0, 200.0)).unwrap();
    for (window, inset, size, padding) in [
        ((400.0, 200.0), 10.0, (200.0, 100.0), (40.0, 15.0)),
        ((200.0, 100.0), 30.0, (100.0, 50.0), (20.0, 30.0)),
        ((800.0, 400.0), 10.0, (270.0, 180.0), (80.0, 15.0)),
    ] {
        k.set_env(Env::new(inset, 0.0, 0.0, 0.0)).unwrap();
        k.compute_layout(1, Offer::definite(window.0, window.1))
            .unwrap();
        assert_eq!(k.host_block_size(3), Some(size));
        let child = k.node(4).unwrap().frame;
        assert_eq!((child.x, child.y), padding);
    }
}

#[test]
fn route_fitting_tracks_retained_sizes_clears_and_its_own_basis() {
    let mut k = laid_out(small());
    let fit = |width, height| {
        Some(HostBlock {
            tactic: Default::default(),
            width: BlockAxis::Fit(width),
            height: BlockAxis::Fit(height),
        })
    };
    k.set_host_block(3, fit(400.0, 200.0)).unwrap();
    k.compute_layout(1, OFFER).unwrap();
    assert_eq!(k.host_block_size(3), Some((150.0, 40.0)));
    let size = StyleMask::of(StyleId::Width).union(StyleMask::of(StyleId::Height));
    let own_size = |width, height| {
        let mut op = style(3, &[(StyleId::Width, width), (StyleId::Height, height)]);
        if let Op::SetStyle { patch, .. } = &mut op {
            patch.written = patch.mask;
        }
        op
    };
    let changed = |k: &mut Kernel, ops: &[Op], expected| {
        k.apply(0, k.epoch() + 1, ops).unwrap();
        let receipt = k.compute_layout(1, OFFER).unwrap();
        assert_eq!(k.host_block_size(3), Some(expected));
        assert!(receipt
            .updated
            .iter()
            .all(|key| matches!(k.node_by_key(*key).unwrap().id, 3 | 4)));
    };
    changed(&mut k, &[own_size(n(480.0), n(300.0))], (480.0, 300.0));
    changed(
        &mut k,
        &[own_size(
            StyleValue::Percent(125.0),
            StyleValue::Percent(150.0),
        )],
        (500.0, 300.0),
    );
    k.set_host_block(3, fit(200.0, 100.0)).unwrap();
    changed(&mut k, &[], (250.0, 150.0));
    // Clearing an authored dimension returns to fitting, while its
    // declaration intent remains distinct from removing the row.
    changed(
        &mut k,
        &[Op::ClearStyle {
            id: 3,
            mask: size,
            written: true,
        }],
        (150.0, 40.0),
    );
    assert_eq!(
        k.node(3).unwrap().style.mask.intersect(size),
        StyleMask::EMPTY
    );
    assert_eq!(k.node(3).unwrap().style.written.intersect(size), size);
    changed(&mut k, &[own_size(n(480.0), n(300.0))], (480.0, 300.0));
    changed(
        &mut k,
        &[own_size(StyleValue::Auto, StyleValue::Auto)],
        (150.0, 40.0),
    );
    changed(
        &mut k,
        &[Op::ClearStyle {
            id: 3,
            mask: size,
            written: false,
        }],
        (150.0, 40.0),
    );
    assert_eq!(
        k.node(3).unwrap().style.written.intersect(size),
        StyleMask::EMPTY
    );
    let work = k.tree().work;
    k.set_host_block(3, fit(200.0, 100.0)).unwrap();
    assert!(k.compute_layout(1, OFFER).unwrap().updated.is_empty());
    assert_eq!(
        k.tree().work,
        work,
        "an unchanged block does no layout work"
    );
}

/// A sheet whose content decides its height (the `fit-content` detent,
/// LLP 1075.003 §9.11) fits its content once its route is laid out in its
/// block (LLP 1123 D2): measured at the block's width, so text wraps as it
/// will in the block, and whatever the block's height, which the
/// measurement is for.
#[test]
fn a_blocks_root_fits_its_content_at_the_blocks_width() {
    let mut ops = Vec::new();
    ops.extend(view(1, NodeType::View, &[(StyleId::Height, n(600.0))]));
    ops.extend(view(3, NodeType::View, &FILL));
    ops.extend(view(4, NodeType::View, &[(StyleId::PaddingTop, n(10.0))]));
    ops.extend(text(5, &"word ".repeat(40)));
    ops.extend([
        children(4, [5]),
        children(3, [4]),
        children(1, [3]),
        Op::AttachRoot { id: 1 },
    ]);
    let mut k = laid_out(ops);
    let fit = |k: &mut Kernel| k.fit_content_height(k.node(3).unwrap().key).unwrap();
    let page = fit(&mut k);
    k.set_host_block(3, is(300.0, 200.0)).unwrap();
    k.compute_layout(1, OFFER).unwrap();
    let wide = fit(&mut k);
    assert!(
        wide > page,
        "narrower than the page, the text wraps more: {wide} > {page}"
    );
    k.set_host_block(3, is(150.0, 900.0)).unwrap();
    k.compute_layout(1, OFFER).unwrap();
    let narrow = fit(&mut k);
    assert!(
        narrow > wide,
        "and more at half the width: {narrow} > {wide}"
    );
    assert!(narrow < 900.0, "the block's height is not the content's");
    k.set_host_block(3, is(300.0, 50.0)).unwrap();
    k.compute_layout(1, OFFER).unwrap();
    assert_eq!(fit(&mut k), wide, "nor its own measure");
    let sheet = HostBlock {
        width: BlockAxis::Is(300.0),
        height: BlockAxis::Fit(20.0),
        tactic: Default::default(),
    };
    k.set_host_block(3, Some(sheet)).unwrap();
    k.compute_layout(1, OFFER).unwrap();
    assert_eq!(
        fit(&mut k),
        wide,
        "a dialog can grow beyond its current detent"
    );
    k.apply(
        0,
        k.epoch() + 1,
        &[style(3, &[(StyleId::MaxHeight, n(30.0))])],
    )
    .unwrap();
    k.compute_layout(1, OFFER).unwrap();
    assert_eq!(fit(&mut k), 30.0, "the author's maximum still applies");
}

/// A page written at 30 px in red, serif, italic, condensed, light by its
/// `wght` axis, at its own optical size, uppercase, spaced and at twice its
/// line height; a header 2 holding readout 3 (`role="status"`), its text 4,
/// "Updating", and text 6 at `2em`. The readout is the bar's item once
/// `hosted` gives it a block and says so.
fn readout_page() -> Kernel {
    let mut ops = Vec::new();
    ops.extend(view(
        1,
        NodeType::View,
        &[
            (StyleId::FontSize, n(30.0)),
            (StyleId::TextColor, t("#ff0000")),
            (StyleId::FontFamily, n(3.0)),
            (StyleId::FontStyle, t("italic")),
            (StyleId::FontStretch, t("75%")),
            (StyleId::FontVariationSettings, t(r#""wght" 300"#)),
            (StyleId::FontOpticalSizing, t("none")),
            (StyleId::TextTransform, t("uppercase")),
            (StyleId::LetterSpacing, n(2.0)),
            (StyleId::LineHeight, n(2.0)),
        ],
    ));
    ops.extend(view(2, NodeType::View, &[]));
    ops.extend(view(3, NodeType::View, &[]));
    ops.push(Op::SetProp {
        id: 3,
        prop: PropId::AccessibilityRole,
        value: "status".into(),
    });
    ops.extend(text(4, "Updating"));
    ops.extend(text(6, "now"));
    ops.push(style(6, &[(StyleId::FontSize, t("2em"))]));
    ops.extend([
        children(3, [4, 6]),
        children(2, [3]),
        children(1, [2]),
        Op::AttachRoot { id: 1 },
    ]);
    laid_out(ops)
}
fn bar_font(k: &mut Kernel, size: f32, weight: u16) {
    let mut env = k.arena.env().clone();
    env.bar_item_font = Some(crate::ControlFont {
        family: "system-ui".into(),
        family_id: 0,
        size,
        weight,
        style: crate::FontStyle::Normal,
    });
    k.set_env(env).unwrap();
}
/// The header covered by the bar, and readout 3 its item.
fn hosted(k: &mut Kernel) {
    k.set_host_cover(2, Some(HostCover::Bar)).unwrap();
    k.set_host_block(3, at_most(300.0, 44.0)).unwrap();
    k.set_bar_item(3, true).unwrap();
    k.compute_layout(1, OFFER).unwrap();
}
fn computed(k: &Kernel, id: ViewId) -> StyleProps {
    let rows = crate::arena::bar_text::rows();
    k.arena.computed_style(k.arena.slot_of(id).unwrap(), rows)
}

/// LLP 1141.004 D3: what a readout the bar hosts leaves unsaid is the bar's,
/// a plain bar item title's face, size, weight and style, the face's own
/// width, axes and line height, no added spacing or case, and the label
/// colour, not the page's;
/// what is written on it or inside it, an `inherit` included, wins; Bold Text
/// steps the weight once; a new font measures its text and the lengths that
/// read it again; and the host is told which readout to send again.
#[test]
fn a_hosted_readout_takes_the_bars_type_for_what_it_leaves_unsaid() {
    let mut k = readout_page();
    let face_rows = [
        StyleId::FontStretch,
        StyleId::FontVariationSettings,
        StyleId::FontOpticalSizing,
    ];
    let text_rows = |k: &Kernel, id| k.node(id).unwrap().computed_style(crate::StyleMask::TEXT);
    let page = k.node(1).unwrap();
    let unhosted = text_rows(&k, 4);
    let initial = StyleProps::default();
    for row in face_rows {
        assert_eq!(unhosted.get(row), page.style.get(row), "{row:?}");
        assert_ne!(unhosted.get(row), initial.get(row), "{row:?}");
    }
    assert_eq!(computed(&k, 6).font_size, 60.0, "2em of the page's 30");
    bar_font(&mut k, 17.0, 500);
    hosted(&mut k);
    let label = crate::ColorValue::Role(crate::style::roles::role("-exact-label").unwrap());
    let s = computed(&k, 4);
    assert_eq!((s.font_size, s.font_weight, s.font_family), (17.0, 500, 0));
    assert_ne!(unhosted.font_family, 0, "the page's family is another");
    assert_eq!(s.font_style, crate::FontStyle::Normal);
    assert_eq!(s.line_height, crate::LineHeight::Normal);
    assert_eq!(s.letter_spacing, 0.0);
    assert_eq!(s.text_transform, crate::TextTransform::None);
    assert_eq!(s.text_color, label, "the label's, not the page's red");
    let hosted_rows = text_rows(&k, 4);
    for row in face_rows {
        assert_eq!(hosted_rows.get(row), initial.get(row), "{row:?}");
        assert!(hosted_rows.mask.has(row), "{row:?} said, for the hosts");
    }
    for id in [
        StyleId::FontFamily,
        StyleId::FontSize,
        StyleId::FontWeight,
        StyleId::FontStyle,
        StyleId::LineHeight,
        StyleId::LetterSpacing,
        StyleId::TextTransform,
        StyleId::TextColor,
    ] {
        assert!(s.mask.has(id), "{id:?} said, for the hosts");
    }
    assert_eq!(computed(&k, 6).font_size, 34.0, "2em of the bar's 17");
    assert_eq!(
        k.take_bar_text_flips(),
        [3],
        "the host sends the readout again"
    );
    assert!(k.take_bar_text_flips().is_empty());
    let at17 = k.node(4).unwrap().frame.width;
    bar_font(&mut k, 20.0, 500);
    k.compute_layout(1, OFFER).unwrap();
    assert_eq!(computed(&k, 4).font_size, 20.0);
    assert_eq!(computed(&k, 6).font_size, 40.0);
    assert!(
        k.node(4).unwrap().frame.width > at17,
        "measured again at the new size"
    );
    k.apply(
        0,
        2,
        &[
            style(
                3,
                &[
                    (StyleId::FontSize, n(13.0)),
                    (StyleId::FontStretch, t("87.5%")),
                ],
            ),
            style(4, &[(StyleId::TextColor, t("#0000ff"))]),
        ],
    )
    .unwrap();
    k.compute_layout(1, OFFER).unwrap();
    let s = computed(&k, 4);
    assert_eq!(s.font_size, 13.0, "a size written on the readout");
    assert_eq!(text_rows(&k, 4).font_stretch, 87.5);
    assert_ne!(s.text_color, label, "a colour written inside it");
    assert_eq!(
        s.font_weight, 500,
        "a row it does not write is still the bar's"
    );
    let symbol = Op::SetProp {
        id: 5,
        prop: PropId::ImageSource,
        value: "symbol:checkmark".into(),
    };
    let ops = [
        Op::CreateView {
            id: 5,
            node_type: NodeType::Image,
        },
        symbol,
        children(3, [4, 5, 6]),
    ];
    k.apply(0, 3, &ops).unwrap();
    assert!(
        k.node(5).unwrap().symbol_color_said(),
        "a symbol draws in the label colour the bar gives, not the tint"
    );
    let inherit = Op::ClearStyle {
        id: 3,
        mask: crate::StyleMask::of(StyleId::FontSize)
            .union(crate::StyleMask::of(StyleId::FontStretch)),
        written: true,
    };
    k.apply(0, 4, &[inherit]).unwrap();
    k.compute_layout(1, OFFER).unwrap();
    assert_eq!(
        computed(&k, 4).font_size,
        30.0,
        "an `inherit` written on the readout keeps the page's"
    );
    assert_eq!(text_rows(&k, 4).font_stretch, 75.0);
    assert!(k.set_bold_text(true));
    k.apply(0, 5, &[]).unwrap();
    assert_eq!(
        computed(&k, 4).font_weight,
        700,
        "Bold Text steps the bar's weight once"
    );
}

/// Only a readout its host calls a bar item takes the bar's type: none
/// without the host's font, once the host says it no longer is, or once its
/// block is taken back; each change measures it again and is reported. A
/// readout that is itself a symbol is measured again too. No view is an item
/// without a block.
#[test]
fn only_a_hosted_readout_takes_the_bars_type() {
    let mut k = readout_page();
    hosted(&mut k);
    assert_eq!(
        computed(&k, 4).font_size,
        30.0,
        "a host that gives no font: the page's"
    );
    bar_font(&mut k, 17.0, 400);
    k.compute_layout(1, OFFER).unwrap();
    assert_eq!(computed(&k, 4).font_size, 17.0);
    let hosted_width = k.node(4).unwrap().frame.width;
    k.take_bar_text_flips();
    k.set_bar_item(3, false).unwrap();
    assert_eq!(k.take_bar_text_flips(), [3]);
    k.compute_layout(1, OFFER).unwrap();
    assert_eq!(computed(&k, 4).font_size, 30.0, "no item");
    assert_eq!(computed(&k, 6).font_size, 60.0);
    assert!(
        k.node(4).unwrap().frame.width > hosted_width,
        "measured again in the page's type"
    );
    k.set_bar_item(3, true).unwrap();
    k.compute_layout(1, OFFER).unwrap();
    assert_eq!(computed(&k, 4).font_size, 17.0);
    assert_eq!(
        k.node(4).unwrap().frame.width,
        hosted_width,
        "measured again in the bar's"
    );
    k.take_bar_text_flips();
    k.set_host_block(3, None).unwrap();
    assert_eq!(computed(&k, 4).font_size, 30.0, "its block taken back");
    assert_eq!(k.take_bar_text_flips(), [3]);
    k.set_host_cover(2, None).unwrap();
    k.compute_layout(1, OFFER).unwrap();
    assert!(
        k.node(4).unwrap().frame.width > hosted_width,
        "measured again in the page"
    );
    assert!(
        k.set_bar_item(3, true).is_err(),
        "a bar item is a block its host gives"
    );
    let ops = [
        Op::CreateView {
            id: 7,
            node_type: NodeType::Image,
        },
        Op::SetProp {
            id: 7,
            prop: PropId::ImageSource,
            value: "symbol:wifi".into(),
        },
        Op::SetProp {
            id: 7,
            prop: PropId::AccessibilityRole,
            value: "status".into(),
        },
        children(2, [3, 7]),
    ];
    k.apply(0, 2, &ops).unwrap();
    k.compute_layout(1, OFFER).unwrap();
    k.set_host_block(7, at_most(44.0, 44.0)).unwrap();
    let slot = k.arena.slot_of(7).unwrap();
    k.arena.symbols_owed.remove(slot);
    k.set_bar_item(7, true).unwrap();
    assert!(
        k.arena.symbols_owed.contains(slot),
        "a symbol readout is measured again in the bar's size"
    );
}

/// LLP 1141.004 D3: an `em` size written on a hosted readout reads the bar's
/// size, as one on a control reads its own type's, and follows the bar's font
/// and whether the readout is an item.
#[test]
fn an_em_size_on_a_hosted_readout_reads_the_bars() {
    let mut k = readout_page();
    bar_font(&mut k, 17.0, 500);
    hosted(&mut k);
    let half = style(3, &[(StyleId::FontSize, t("0.5em"))]);
    k.apply(0, 2, &[half]).unwrap();
    k.compute_layout(1, OFFER).unwrap();
    assert_eq!(computed(&k, 4).font_size, 8.5, "not the page's 30");
    bar_font(&mut k, 20.0, 500);
    k.compute_layout(1, OFFER).unwrap();
    assert_eq!(computed(&k, 4).font_size, 10.0, "a new bar font");
    k.set_bar_item(3, false).unwrap();
    k.compute_layout(1, OFFER).unwrap();
    assert_eq!(computed(&k, 4).font_size, 15.0, "no item: the page's");
}

/// LLP 1141.004 D3: a hosted readout's unsaid colour is the label's in the
/// bar's traits, so a `color-scheme` it would only inherit from the header or
/// the page does not reach it, and a change to the page's stops at it. One
/// written on it or inside it wins, an `inherit` on it included. A readout
/// the bar gives back takes the page's again.
#[test]
fn a_hosted_readout_takes_no_color_scheme_from_the_page() {
    let mut k = readout_page();
    let dark = style(1, &[(StyleId::ColorScheme, t("dark"))]);
    k.apply(0, 2, &[dark]).unwrap();
    let scheme = |k: &Kernel, id| k.node(id).unwrap().color_scheme_dark();
    assert_eq!(scheme(&k, 4), Some(true), "in the page, the page's");
    bar_font(&mut k, 17.0, 500);
    hosted(&mut k);
    assert_eq!(scheme(&k, 2), Some(true), "the header keeps the page's");
    assert_eq!(scheme(&k, 3), None, "the readout takes the bar's");
    assert_eq!(scheme(&k, 4), None, "its text too");
    k.set_bar_item(3, false).unwrap();
    assert_eq!(scheme(&k, 4), Some(true), "no item: the page's again");
    k.set_bar_item(3, true).unwrap();
    let light = style(6, &[(StyleId::ColorScheme, t("light"))]);
    k.apply(0, 3, &[light]).unwrap();
    assert_eq!(scheme(&k, 6), Some(false), "one written inside it");
    assert_eq!(scheme(&k, 4), None);
    let light = style(3, &[(StyleId::ColorScheme, t("light"))]);
    k.apply(0, 4, &[light]).unwrap();
    assert_eq!(scheme(&k, 4), Some(false), "one written on the readout");
    let unsaid = Op::ClearStyle {
        id: 3,
        mask: crate::StyleMask::of(StyleId::ColorScheme),
        written: false,
    };
    let page = style(1, &[(StyleId::ColorScheme, t("light"))]);
    k.apply(0, 5, &[unsaid, page]).unwrap();
    assert_eq!(scheme(&k, 2), Some(false), "the page's new scheme");
    assert_eq!(scheme(&k, 4), None, "which stops at the readout");
    let inherit = Op::ClearStyle {
        id: 3,
        mask: crate::StyleMask::of(StyleId::ColorScheme),
        written: true,
    };
    k.apply(0, 6, &[inherit]).unwrap();
    assert_eq!(scheme(&k, 4), Some(false), "an `inherit` on the readout");
}

/// The root font size, display scale and Bold Text a host set wait for the
/// next commit, whose receipt names what they changed (LLP 1069.000 D3).
/// What the host changes first resolves only the lengths that read it, at
/// the sizes the last commit applied: a readout made a bar's item, a new bar
/// font, a block taken back.
#[test]
fn what_a_host_sets_for_the_next_commit_waits_through_a_bar_items_claim() {
    use crate::Dimension::Points;
    let mut k = readout_page();
    // 6 in the readout and 7 outside it are `2rem` wide, 7 under a hairline
    let hairline = [
        (StyleId::Width, t("2rem")),
        (StyleId::BorderWidthTop, t("-exact-hairline")),
        (StyleId::BorderStyleTop, t("solid")),
    ];
    let mut ops = Vec::from(view(7, NodeType::View, &hairline));
    ops.extend(view(8, NodeType::View, &[(StyleId::FontSize, t("10cqw"))]));
    ops.push(style(6, &[(StyleId::Width, t("2rem"))]));
    ops.extend([children(3, [4, 6, 8]), children(1, [2, 7])]);
    k.apply(0, 2, &ops).unwrap();
    bar_font(&mut k, 17.0, 500);
    k.set_host_cover(2, Some(HostCover::Bar)).unwrap();
    k.set_host_block(3, is(300.0, 44.0)).unwrap();
    k.compute_layout(1, OFFER).unwrap();
    assert_eq!(computed(&k, 8).font_size, 30.0, "a tenth of its block");
    let slot = |k: &Kernel, id| k.arena.slot_of(id).unwrap();
    let lengths = |k: &Kernel| {
        let rem = [6, 7].map(|id| k.arena.style(slot(k, id)).width.clone());
        (rem, k.arena.style(slot(k, 7)).border_widths()[0])
    };
    let waits = |k: &mut Kernel, px: f32, scale: f32, change: &dyn Fn(&mut Kernel)| {
        let before = lengths(k);
        assert!(k.set_root_font_size(px).unwrap());
        assert!(k.set_display_scale(scale).unwrap());
        change(k);
        assert_eq!(lengths(k), before, "as the last commit left them");
        let receipt = k.apply(0, k.epoch() + 1, &[]).unwrap();
        let rem = Points(2.0 * px);
        assert_eq!(lengths(k), ([rem.clone(), rem], 1.0 / scale));
        for id in [6, 7] {
            let key = k.arena.key(slot(k, id));
            assert!(receipt.touched.contains(&key), "{id} published at {px}");
        }
        assert!(receipt.layout_invalidated);
        receipt
    };
    waits(&mut k, 20.0, 2.0, &|k| {
        crate::txn::relative::RESOLVED.set(0);
        k.set_bar_item(3, true).unwrap();
        let resolved = crate::txn::relative::RESOLVED.get();
        assert_eq!(resolved, 1, "6 alone, whose `2em` reads the bar's size");
        assert_eq!(computed(k, 6).font_size, 34.0, "2em of the bar's 17");
    });
    let bold = waits(&mut k, 24.0, 3.0, &|k| {
        assert!(k.set_bold_text(true));
        bar_font(k, 20.0, 500);
        assert_eq!(computed(k, 6).font_size, 40.0, "2em of the bar's 20");
        assert_eq!(computed(k, 4).font_weight, 500, "Bold Text waits too");
    });
    assert_eq!(computed(&k, 4).font_weight, 700);
    assert!(bold.touched.contains(&k.arena.key(slot(&k, 4))));
    k.set_bar_item(3, false).unwrap();
    waits(&mut k, 16.0, 1.0, &|k| {
        k.set_host_block(3, None).unwrap();
        assert_eq!(computed(k, 8).font_size, 80.0, "of the viewport again");
    });
}
