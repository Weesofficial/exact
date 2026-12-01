//! A content owner's root laid out in its content root: its allocation less
//! the band its host clears (LLP 1123 D3), and the edges its root takes
//! (D4).
use super::*;

/// The owner 2, whose root clears its band and has the rows `root`,
/// holding 3, which pads its top by its own observation.
fn clearing(root: &[(StyleId, &str)]) -> Kernel {
    let mut rows = vec![(StyleId::SafeAreaIgnore, "none")];
    rows.extend_from_slice(root);
    let pad = vec![(StyleId::PaddingTop, observed(Edge::Top, None))];
    let mut ops = create(3..=3);
    ops.push(style(2, vec![], &rows));
    ops.push(style(3, pad, &[(StyleId::Height, "10")]));
    ops.extend([children(1, &[2]), children(2, &[3])]);
    owner(390.0, 844.0, ops)
}

const BAND: [f32; 4] = [47.0, 10.0, 34.0, 20.0];

#[test]
fn an_owners_root_is_laid_out_in_its_allocation_less_its_band() {
    let mut k = clearing(&[
        (StyleId::Width, "100%"),
        (StyleId::Height, "100%"),
        (StyleId::PaddingLeft, "16"),
        (StyleId::PaddingRight, "16"),
    ]);
    // D3's example: 83 cleared at the bottom of 844 leaves a `height: 100%`
    // root 761 tall, and a `content-box` root's padding overflows its width
    // by 32, as anywhere
    k.set_owner_band(2, Some([0.0, 0.0, 83.0, 0.0]), &[])
        .unwrap();
    lay_out(&mut k);
    assert_eq!(frame(&k, 2), (0.0, 0.0, 422.0, 761.0));
    // The root sits inside a band on every edge, and the box in it, clear
    // of the band, observes 0: padding by its observation pads nothing
    k.set_owner_band(2, Some(BAND), &[]).unwrap();
    lay_out(&mut k);
    assert_eq!(frame(&k, 2), (20.0, 47.0, 392.0, 763.0));
    assert_eq!((frame(&k, 3).1, top(&k, 3)), (47.0, 0.0));
    assert_eq!(k.host_block_size(2), Some((390.0, 844.0)));
    // A host weighing another block measures what layout would give
    let measured = k.measure_block(2, block(BlockAxis::Is(390.0), BlockAxis::Is(600.0)));
    assert_eq!(measured.unwrap().border, (392.0, 519.0));
    // A band that moves the content root without resizing it moves the
    // root's subtree with it
    k.set_owner_band(2, Some([57.0, 10.0, 24.0, 20.0]), &[])
        .unwrap();
    lay_out(&mut k);
    assert_eq!((frame(&k, 2).1, frame(&k, 3).1), (57.0, 57.0));
    // An unavailable band clears nothing, nor does a band once the block
    // is given back, the root laid out in the document again
    k.set_owner_band(2, None, &[]).unwrap();
    lay_out(&mut k);
    assert_eq!(frame(&k, 2), (0.0, 0.0, 422.0, 844.0));
    k.set_owner_band(2, Some(BAND), &[]).unwrap();
    k.set_host_block(2, None).unwrap();
    lay_out(&mut k);
    assert_eq!((frame(&k, 2).0, frame(&k, 2).1), (0.0, 0.0));
}

#[test]
fn a_root_is_not_cleared_where_it_takes_its_container_region() {
    let mut k = clearing(&[(StyleId::Height, "100%")]);
    k.set_owner_band(2, Some(BAND), &[]).unwrap();
    // `end` is the inline end under the direction the root inherits
    let ops = [
        style(1, vec![], &[(StyleId::Direction, "rtl")]),
        style(2, vec![], &[(StyleId::SafeAreaIgnore, "container end")]),
    ];
    k.apply(0, 2, &ops).unwrap();
    lay_out(&mut k);
    assert_eq!(frame(&k, 2), (0.0, 47.0, 380.0, 763.0));
    let mut txn = 2;
    let mut takes = |k: &mut Kernel, ignore: &str, direction: &str| {
        txn += 1;
        let rows = [
            (StyleId::SafeAreaIgnore, ignore),
            (StyleId::Direction, direction),
        ];
        k.apply(0, txn, &[style(2, vec![], &rows)]).unwrap();
        lay_out(k);
        frame(k, 2)
    };
    assert_eq!(takes(&mut k, "none", "ltr"), (20.0, 47.0, 360.0, 763.0));
    assert_eq!(takes(&mut k, "container", "ltr"), (0.0, 0.0, 390.0, 844.0));
    // Naming no region takes both, and the keyboard's leaves the band
    let top = (20.0, 0.0, 360.0, 810.0);
    assert_eq!(takes(&mut k, "container top", "ltr"), top);
    assert_eq!(takes(&mut k, "top", "ltr"), top);
    assert_eq!(takes(&mut k, "keyboard", "ltr"), (20.0, 47.0, 360.0, 763.0));
    // `start` is the inline start: the left, or under `rtl` the right
    let start = takes(&mut k, "container start", "ltr");
    assert_eq!(start, (0.0, 47.0, 380.0, 763.0));
    let start = takes(&mut k, "container start", "rtl");
    assert_eq!(start, (20.0, 47.0, 370.0, 763.0));
    // An ignore on the root applies to its content root, whatever the root's
    // size: half of what is left once the bottom is not cleared
    let rows = [(StyleId::Height, "50%")];
    k.apply(0, 20, &[style(2, vec![], &rows)]).unwrap();
    let half = takes(&mut k, "container bottom", "ltr");
    assert_eq!(half, (20.0, 47.0, 360.0, 398.5));
}

#[test]
fn a_band_change_owes_a_layout_where_it_moves_the_content_root() {
    // No box reads an observation, and the root takes the top
    let rows = [
        (StyleId::SafeAreaIgnore, "container top"),
        (StyleId::Height, "100%"),
    ];
    let mut k = owner(
        390.0,
        844.0,
        vec![children(1, &[2]), style(2, vec![], &rows)],
    );
    let band = |k: &mut Kernel, band| k.set_owner_band(2, Some(band), &[]).unwrap();
    assert!(!band(&mut k, [47.0, 0.0, 0.0, 0.0]), "a taken edge");
    lay_out(&mut k);
    assert!(band(&mut k, [47.0, 0.0, 34.0, 0.0]), "a cleared edge");
    // A measure waits for that layout, which restyles the block
    let whole = block(BlockAxis::Is(390.0), BlockAxis::Is(844.0));
    assert!(k.measure_block(2, whole).is_err());
    lay_out(&mut k);
    assert_eq!(frame(&k, 2), (0.0, 0.0, 390.0, 810.0));
    assert_eq!(k.measure_block(2, whole).unwrap().used, (390.0, 844.0));
    // A band that moves the root without resizing it, where no reader's
    // layout changes, still places it anew
    band(&mut k, [47.0, 10.0, 34.0, 20.0]);
    lay_out(&mut k);
    band(&mut k, [47.0, 20.0, 34.0, 10.0]);
    lay_out(&mut k);
    assert_eq!(frame(&k, 2), (10.0, 0.0, 360.0, 810.0));
}

#[test]
fn a_sheets_content_root_leaves_its_band_inside_its_maximum() {
    let mut k = clearing(&[(StyleId::Height, "300")]);
    let sheet = |most| block(BlockAxis::Is(390.0), BlockAxis::AtMost(most));
    k.set_host_block(2, Some(sheet(800.0))).unwrap();
    k.set_owner_band(2, Some([0.0, 0.0, 34.0, 0.0]), &[])
        .unwrap();
    lay_out(&mut k);
    // The sheet is as tall as its content and the band below it
    assert_eq!(k.host_block_size(2), Some((390.0, 334.0)));
    // Content taller than the maximum stops at the maximum less the band
    let rows = [(StyleId::Height, "900")];
    k.apply(0, 2, &[style(2, vec![], &rows)]).unwrap();
    lay_out(&mut k);
    assert_eq!(frame(&k, 2).3, 766.0);
    assert_eq!(k.host_block_size(2), Some((390.0, 800.0)));
    // A deeper band lowers that ceiling
    k.set_owner_band(2, Some([0.0, 0.0, 50.0, 0.0]), &[])
        .unwrap();
    lay_out(&mut k);
    assert_eq!(frame(&k, 2).3, 750.0);
    // A host weighing another maximum measures what layout would give
    let measured = k.measure_block(2, sheet(600.0)).unwrap();
    assert_eq!(
        (measured.used, measured.border),
        ((390.0, 600.0), (390.0, 550.0))
    );
}

#[test]
fn a_top_layer_box_is_no_owner_and_is_not_cleared() {
    // The popover 3, under a band reported for it
    let rows = [(StyleId::Width, "50"), (StyleId::Height, "10")];
    let mut ops = create(3..=3);
    ops.extend([style(3, vec![], &rows), popover(3)]);
    ops.extend([children(1, &[2]), children(2, &[3])]);
    let mut k = owner(390.0, 844.0, ops);
    k.set_owner_band(3, Some(BAND), &[]).unwrap();
    lay_out(&mut k);
    // Its block is the viewport the kernel implies, no host's
    assert_eq!(frame(&k, 3), (0.0, 0.0, 50.0, 10.0));
    let given = block(BlockAxis::Is(100.0), BlockAxis::Is(100.0));
    k.set_host_block(3, Some(given)).unwrap();
    lay_out(&mut k);
    assert!(k.is_top_layer(3));
    assert_eq!(frame(&k, 3), (0.0, 0.0, 50.0, 10.0));
}

#[test]
fn a_fitted_block_and_a_width_maximum_hold_their_band() {
    // The root asks for 500 by 300, in a width at most 300 and a fitted height
    let mut k = clearing(&[(StyleId::Width, "500"), (StyleId::Height, "300")]);
    let fitted = block(BlockAxis::AtMost(300.0), BlockAxis::Fit(844.0));
    k.set_host_block(2, Some(fitted)).unwrap();
    k.set_owner_band(2, Some(BAND), &[]).unwrap();
    lay_out(&mut k);
    // Its width stops at the maximum less the band, its authored height
    // stands, and the block holds the band around both
    assert_eq!(frame(&k, 2), (20.0, 47.0, 270.0, 300.0));
    assert_eq!(k.host_block_size(2), Some((300.0, 381.0)));
    // In a region its authored width stands; a percentage margin is of the
    // content root's width
    let region = block(BlockAxis::Region(300.0), BlockAxis::Fit(844.0));
    k.set_host_block(2, Some(region)).unwrap();
    let rows = [(StyleId::MarginLeft, "10%")];
    k.apply(0, 2, &[style(2, vec![], &rows)]).unwrap();
    lay_out(&mut k);
    assert_eq!(frame(&k, 2), (47.0, 47.0, 500.0, 300.0));
    assert_eq!(k.host_block_size(2), Some((557.0, 381.0)));
}

#[test]
fn a_root_its_own_placement_sets_in_clears_only_what_it_does_not() {
    // A route set off past an 80-point column beside it, whose host's band holds that column, as UIKit
    // gives a view the safe area its own frame overlaps: it lies where its inset puts it, not past the band
    // and the inset both, and past the band where the band is deeper
    let inset = |rows: &[(StyleId, &str)]| {
        let mut all = vec![
            (StyleId::PositionType, "absolute"),
            (StyleId::Top, "0"),
            (StyleId::Right, "0"),
            (StyleId::Bottom, "0"),
        ];
        all.extend_from_slice(rows);
        clearing(&all)
    };
    let left = |k: &mut Kernel, band: f32| {
        k.set_owner_band(2, Some([47.0, 0.0, 34.0, band]), &[])
            .unwrap();
        lay_out(k);
        frame(k, 2).0
    };
    let mut k = inset(&[(StyleId::Left, "80")]);
    assert_eq!((left(&mut k, 80.0), frame(&k, 2).2), (80.0, 310.0));
    assert_eq!(k.root_offsets(), vec![(2, [0.0, 0.0, 0.0, 80.0])]);
    assert_eq!(left(&mut k, 100.0), 100.0);
    // `fixed` is absolutely positioned too; a margin places it with the inset; a negative sum places
    // nothing, and a percentage, which reads the content root, places nothing either
    for (rows, at) in [
        (
            &[(StyleId::PositionType, "fixed"), (StyleId::Left, "80")][..],
            80.0,
        ),
        (
            &[(StyleId::Left, "60"), (StyleId::MarginLeft, "20")][..],
            80.0,
        ),
        (&[(StyleId::Left, "-20")][..], 60.0),
        (&[(StyleId::Left, "20%")][..], 80.0 + 0.2 * (390.0 - 80.0)),
    ] {
        let mut k = inset(rows);
        assert_eq!(left(&mut k, 80.0), at, "{rows:?}");
    }
    // A root its own width fixes, pinned at its left, lies 80 in from the right edge with nothing
    // cleared: a right band of 80 moves it nowhere and its placement stays as the band comes and goes
    let mut k = clearing(&[
        (StyleId::PositionType, "absolute"),
        (StyleId::Left, "0"),
        (StyleId::Width, "310"),
    ]);
    for band in [0.0, 80.0, 0.0] {
        k.set_owner_band(2, Some([0.0, band, 0.0, 0.0]), &[])
            .unwrap();
        lay_out(&mut k);
        assert_eq!(frame(&k, 2).0 + frame(&k, 2).2, 310.0, "{band}");
        assert_eq!(k.root_offsets(), vec![(2, [0.0, 80.0, 0.0, 0.0])], "{band}");
    }
    // In flow, a margin sets the root in as an inset does, and an automatic width stretches between them
    let mut k = clearing(&[(StyleId::MarginLeft, "80"), (StyleId::Height, "100%")]);
    assert_eq!(left(&mut k, 80.0), 80.0);
    // A root in flow is not placed by its bottom margin, which a fixed or percentage height overflows: it
    // clears the band whole
    let mut k = clearing(&[(StyleId::Height, "100%"), (StyleId::MarginBottom, "16")]);
    k.set_owner_band(2, Some([0.0, 0.0, 34.0, 0.0]), &[])
        .unwrap();
    lay_out(&mut k);
    assert_eq!(frame(&k, 2).3, 844.0 - 34.0);
}

#[test]
fn a_root_set_in_keeps_its_subtree_out_of_the_band_it_clears() {
    // The scroller 3 fills a root set 80 points in from its block's left: beside an 80-point band it
    // reaches nothing under it (D13), and beside a 100-point band only the 20 points the root clears
    let mut ops = create(3..=3);
    let set_in = [
        (StyleId::SafeAreaIgnore, "none"),
        (StyleId::PositionType, "absolute"),
        (StyleId::Top, "0"),
        (StyleId::Right, "0"),
        (StyleId::Bottom, "0"),
        (StyleId::Left, "80"),
    ];
    ops.push(style(2, vec![], &set_in));
    let fills = [
        (StyleId::OverflowY, "scroll"),
        (StyleId::Width, "100%"),
        (StyleId::Height, "100%"),
    ];
    ops.push(style(3, vec![], &fills));
    ops.extend([children(1, &[2]), children(2, &[3])]);
    let mut k = owner(390.0, 844.0, ops);
    k.set_owner_layout(true);
    let reach = |k: &mut Kernel, left: f32| {
        k.set_owner_band(2, Some([0.0, 0.0, 0.0, left]), &[])
            .unwrap();
        lay_out(k);
        k.scroll_terms(k.arena.key(slot(k, 3))).unwrap().reach[3]
    };
    assert_eq!(reach(&mut k, 80.0), 0.0);
    assert_eq!(reach(&mut k, 100.0), 20.0);
}

#[test]
fn a_block_that_sizes_the_root_or_a_row_that_moves_with_the_band_places_nothing_past_it() {
    // A block that fills its root's width gives way to no end inset: the right band is cleared whole
    let mut k = clearing(&[
        (StyleId::PositionType, "absolute"),
        (StyleId::Left, "0"),
        (StyleId::Right, "80"),
    ]);
    k.set_host_block(2, Some(block(BlockAxis::Fill(390.0), BlockAxis::Is(844.0))))
        .unwrap();
    k.set_owner_band(2, Some([0.0, 80.0, 0.0, 0.0]), &[])
        .unwrap();
    lay_out(&mut k);
    assert_eq!(k.root_offsets(), vec![(2, [0.0; 4])]);
    let (x, _, width, _) = frame(&k, 2);
    assert!(x + width <= 310.0, "{x} {width}");
    // A margin that reads an observation moves as the band does: it places nothing, under any band
    let mut ops = create(3..=3);
    let reads = vec![(StyleId::MarginLeft, observed(Edge::Left, None))];
    let rows = [
        (StyleId::SafeAreaIgnore, "none"),
        (StyleId::PositionType, "absolute"),
        (StyleId::Top, "0"),
        (StyleId::Right, "0"),
        (StyleId::Bottom, "0"),
        (StyleId::Left, "20"),
    ];
    ops.push(style(2, reads, &rows));
    ops.push(style(3, vec![], &[(StyleId::Height, "10")]));
    ops.extend([children(1, &[2]), children(2, &[3])]);
    let mut k = owner(390.0, 844.0, ops);
    for band in [40.0, 80.0] {
        k.set_owner_band(2, Some([0.0, 0.0, 0.0, band]), &[])
            .unwrap();
        lay_out(&mut k);
        assert_eq!(k.root_offsets(), vec![(2, [0.0; 4])], "{band}");
    }
}
