//! A scroller that passes the band passes it to its content against the content's edges (LLP
//! 1123 D9): as UIKit gives the views inside a scroll view's one content view under `never`, a
//! box at the content's end observes the band there and one at the port's end, with content
//! after it, does not, whatever the scroll offset, measured on iOS 27.1 (expo/exact#2203,
//! `ScrollContentIOSTests`).
use super::*;

/// The owner 2, 300 by 400 under a 50-point top and a 30-point bottom band, holding the scroller 3,
/// which fills it, passes the container region on every edge and has the styles `own`, with `rows`
/// rows of 40 from 10, each reading its safe area.
fn scrolled(rows: u32, own: &[(StyleId, &str)]) -> Kernel {
    let mut ops = create(3..=3);
    ops.extend(create(10..=9 + rows));
    let mut scroller = vec![
        (StyleId::SafeAreaIgnore, "container"),
        (StyleId::OverflowY, "scroll"),
        (StyleId::Height, "100%"),
        (StyleId::BoxSizing, "border-box"),
    ];
    scroller.extend_from_slice(own);
    let root = [
        (StyleId::SafeAreaIgnore, "container"),
        (StyleId::Height, "100%"),
    ];
    ops.push(style(2, vec![], &root));
    ops.push(style(3, vec![], &scroller));
    for row in 10..=9 + rows {
        let reads = vec![(StyleId::PaddingLeft, observed(Edge::Bottom, None))];
        ops.push(style(row, reads, &[(StyleId::Height, "40")]));
    }
    ops.extend([
        children(1, &[2]),
        children(2, &[3]),
        children(3, &(10..=9 + rows).collect::<Vec<_>>()),
    ]);
    let mut k = owner(300.0, 400.0, ops);
    k.set_owner_band(2, Some([50.0, 0.0, 30.0, 0.0]), &[])
        .unwrap();
    lay_out(&mut k);
    k
}

/// What `id` observes of the safe area on its top and its bottom.
fn vertical(k: &Kernel, id: ViewId) -> (f32, f32) {
    let o = k.observation(id).unwrap();
    (o[0].unwrap(), o[2].unwrap())
}

#[test]
fn a_row_observes_the_band_against_the_contents_edges() {
    // Row 0 and row 1 lie in the top band, and row 29 at the content's end in the bottom one;
    // row 9, at the port's end with twenty rows after it, observes none of it
    let k = scrolled(30, &[]);
    assert_eq!(vertical(&k, 10), (50.0, 0.0));
    assert_eq!(vertical(&k, 11), (10.0, 0.0));
    assert_eq!(vertical(&k, 19), (0.0, 0.0));
    assert_eq!(vertical(&k, 38), (0.0, 0.0));
    assert_eq!(vertical(&k, 39), (0.0, 30.0));
}

#[test]
fn a_row_appended_after_the_last_takes_the_bottom_band_from_it() {
    // Row 30 makes the content 40 longer and leaves row 29's frame where it was; removing it gives
    // row 29 the band back
    let mut k = scrolled(30, &[]);
    k.apply(0, 2, &create(40..=40)).unwrap();
    let reads = vec![(StyleId::PaddingLeft, observed(Edge::Bottom, None))];
    let rows: Vec<ViewId> = (10..=40).collect();
    k.apply(
        0,
        3,
        &[
            style(40, reads, &[(StyleId::Height, "40")]),
            children(3, &rows),
        ],
    )
    .unwrap();
    lay_out(&mut k);
    assert_eq!(vertical(&k, 39), (0.0, 0.0));
    assert_eq!(vertical(&k, 40), (0.0, 30.0));
    let rows: Vec<ViewId> = (10..=39).collect();
    k.apply(0, 4, &[children(3, &rows)]).unwrap();
    lay_out(&mut k);
    assert_eq!(vertical(&k, 39), (0.0, 30.0));
}

#[test]
fn the_scrollers_padding_at_its_end_clears_what_it_covers() {
    // The scroller's padding lies inside its content, so its last row lies that much short of the
    // content's end; padding as deep as the band leaves it nothing, and short content leaves the
    // band at the port's end, clear of its last row
    let padded = |pad| scrolled(30, &[(StyleId::PaddingBottom, pad)]);
    assert_eq!(vertical(&padded("20"), 39).1, 10.0);
    assert_eq!(vertical(&padded("30"), 39).1, 0.0);
    assert_eq!(vertical(&scrolled(5, &[]), 14).1, 0.0);
}

#[test]
fn the_scrollers_border_covers_its_part_of_the_band() {
    // A 4-point border at the bottom lies under the band outside the scrollport, so the content's
    // end observes the 26 points that reach past it
    let k = scrolled(
        30,
        &[
            (StyleId::BorderWidthBottom, "4"),
            (StyleId::BorderStyleBottom, "solid"),
        ],
    );
    assert_eq!(vertical(&k, 39), (0.0, 26.0));
    assert_eq!(vertical(&k, 38), (0.0, 0.0));
}

#[test]
fn a_reversed_column_lies_against_its_contents_top() {
    // A chat's list: 30 rows of 40 from the bottom up, at offset zero showing its end, so the
    // first row observes the bottom band and the last, at the content's top, the top band
    let rows = (10..=39).collect::<Vec<ViewId>>();
    let mut ops = create(3..=3);
    ops.extend(create(10..=39));
    let scroller = [
        (StyleId::SafeAreaIgnore, "container"),
        (StyleId::OverflowY, "scroll"),
        (StyleId::Height, "100%"),
        (StyleId::Display, "flex"),
        (StyleId::FlexDirection, "column-reverse"),
    ];
    let root = [
        (StyleId::SafeAreaIgnore, "container"),
        (StyleId::Height, "100%"),
    ];
    ops.extend([style(2, vec![], &root), style(3, vec![], &scroller)]);
    for &row in &rows {
        let reads = vec![
            (StyleId::PaddingLeft, observed(Edge::Bottom, None)),
            (StyleId::PaddingRight, observed(Edge::Top, None)),
        ];
        ops.push(style(
            row,
            reads,
            &[(StyleId::Height, "40"), (StyleId::FlexShrink, "0")],
        ));
    }
    ops.extend([children(1, &[2]), children(2, &[3]), children(3, &rows)]);
    let mut k = owner(300.0, 400.0, ops);
    k.set_owner_band(2, Some([50.0, 0.0, 30.0, 0.0]), &[])
        .unwrap();
    lay_out(&mut k);
    assert_eq!(vertical(&k, 10), (0.0, 30.0));
    assert_eq!(vertical(&k, 19), (0.0, 0.0));
    assert_eq!(vertical(&k, 38), (10.0, 0.0));
    assert_eq!(vertical(&k, 39), (50.0, 0.0));
}

/// Ten items of 100 from 10 in a 300-point strip, the scroller 3 laid out in `direction`, under a
/// 22-point left and a 39-point right band, each item reading its left and its right.
fn strip(direction: &str) -> Kernel {
    let items = (10..=19).collect::<Vec<ViewId>>();
    let mut ops = create(3..=3);
    ops.extend(create(10..=19));
    let scroller = [
        (StyleId::SafeAreaIgnore, "container"),
        (StyleId::OverflowX, "scroll"),
        (StyleId::Display, "flex"),
        (StyleId::Direction, direction),
        (StyleId::Height, "100%"),
    ];
    let root = [
        (StyleId::SafeAreaIgnore, "container"),
        (StyleId::Height, "100%"),
    ];
    ops.extend([style(2, vec![], &root), style(3, vec![], &scroller)]);
    for &item in &items {
        let reads = vec![
            (StyleId::PaddingTop, observed(Edge::Left, None)),
            (StyleId::PaddingBottom, observed(Edge::Right, None)),
        ];
        ops.push(style(
            item,
            reads,
            &[(StyleId::Width, "100"), (StyleId::FlexShrink, "0")],
        ));
    }
    ops.extend([children(1, &[2]), children(2, &[3]), children(3, &items)]);
    let mut k = owner(300.0, 400.0, ops);
    k.set_owner_band(2, Some([0.0, 39.0, 0.0, 22.0]), &[])
        .unwrap();
    lay_out(&mut k);
    k
}

/// What `id` observes of the safe area on its left and its right.
fn sides(k: &Kernel, id: ViewId) -> (f32, f32) {
    let o = k.observation(id).unwrap();
    (o[3].unwrap(), o[1].unwrap())
}

#[test]
fn an_item_in_a_sideways_scroller_observes_the_side_bands_at_its_ends() {
    // The first item observes the left band, the last the right and the third, at the port's end,
    // neither; right to left, the content overflows past the port's left, so the first item, at
    // the right, observes the right band and the last the left
    let k = strip("ltr");
    assert_eq!(sides(&k, 10), (22.0, 0.0));
    assert_eq!(sides(&k, 12), (0.0, 0.0));
    assert_eq!(sides(&k, 19), (0.0, 39.0));
    let k = strip("rtl");
    assert_eq!(sides(&k, 10), (0.0, 39.0));
    assert_eq!(sides(&k, 12), (0.0, 0.0));
    assert_eq!(sides(&k, 19), (22.0, 0.0));
}

#[test]
fn a_strip_in_a_list_passes_the_band_where_the_list_does() {
    // A sideways strip of ten items as the last of the list's 30 rows observes the bottom band
    // against the list's content's end; as the tenth, at the port's end, it observes none
    for (at, bottom) in [(29, 30.0), (9, 0.0)] {
        let mut ops = create(3..=4);
        ops.extend(create(10..=38));
        ops.extend(create(50..=59));
        let list = [
            (StyleId::SafeAreaIgnore, "container"),
            (StyleId::OverflowY, "scroll"),
            (StyleId::Height, "100%"),
        ];
        let strip = [
            (StyleId::SafeAreaIgnore, "container"),
            (StyleId::OverflowX, "scroll"),
            (StyleId::Display, "flex"),
            (StyleId::Height, "40"),
        ];
        let root = [
            (StyleId::SafeAreaIgnore, "container"),
            (StyleId::Height, "100%"),
        ];
        ops.extend([
            style(2, vec![], &root),
            style(3, vec![], &list),
            style(4, vec![], &strip),
        ]);
        for row in 10..=38 {
            ops.push(style(row, vec![], &[(StyleId::Height, "40")]));
        }
        for item in 50..=59 {
            let reads = vec![(StyleId::PaddingLeft, observed(Edge::Bottom, None))];
            ops.push(style(
                item,
                reads,
                &[(StyleId::Width, "100"), (StyleId::FlexShrink, "0")],
            ));
        }
        let mut rows: Vec<ViewId> = (10..=38).collect();
        rows.insert(at, 4);
        let items: Vec<ViewId> = (50..=59).collect();
        ops.extend([
            children(1, &[2]),
            children(2, &[3]),
            children(3, &rows),
            children(4, &items),
        ]);
        let mut k = owner(300.0, 400.0, ops);
        k.set_owner_band(2, Some([50.0, 0.0, 30.0, 0.0]), &[])
            .unwrap();
        lay_out(&mut k);
        assert_eq!(vertical(&k, 50).1, bottom);
        assert_eq!(vertical(&k, 59).1, bottom);
    }
}

#[test]
fn the_scrollers_own_reservation_joins_the_area_it_passes() {
    // Its 20 points of safe-area padding join the 30-point band, 50 deep against the content's
    // end, and lay its rows out 20 clear of that end, so the last row observes the band's 30
    let k = scrolled(30, &[(StyleId::SafeAreaPaddingBottom, "20")]);
    assert_eq!(vertical(&k, 39), (0.0, 30.0));
    assert_eq!(vertical(&k, 38), (0.0, 0.0));
}

#[test]
fn a_last_row_that_ignores_the_bottom_takes_the_end_padding_and_settles() {
    // The scroller's end padding follows the row's place, not what it takes, so the row takes the
    // padding between it and the content's end once and settles; padding of 40, deeper than the
    // band, leaves it clear of the area
    for (pad, height) in [
        ("0", 40.0),
        ("10", 50.0),
        ("20", 60.0),
        ("30", 70.0),
        ("40", 40.0),
    ] {
        let mut k = scrolled(30, &[(StyleId::PaddingBottom, pad)]);
        let reads = vec![(StyleId::PaddingLeft, observed(Edge::Bottom, None))];
        let row = [(StyleId::Height, "40"), BOTTOM];
        k.apply(0, 2, &[style(39, reads, &row)]).unwrap();
        lay_out(&mut k);
        assert_eq!(frame(&k, 39).3, height, "padding {pad}");
        assert!(k.safe_area_unsettled().is_empty(), "padding {pad}");
        assert!(k.arena.observations.rounds <= 2, "padding {pad}");
    }
}

/// The owner 2 under a 50-point top and a 30-point bottom band, holding the scroller 3, which
/// fills it and passes the container region, with `rows` rows of `height` from 10, each padding
/// its bottom by what it observes there.
fn padding_rows(rows: u32, height: &str) -> Kernel {
    let ids = (10..10 + rows).collect::<Vec<ViewId>>();
    let mut ops = create(3..=3);
    ops.extend(create(10..10 + rows));
    let scroller = [
        (StyleId::SafeAreaIgnore, "container"),
        (StyleId::OverflowY, "scroll"),
        (StyleId::Height, "100%"),
    ];
    let root = [
        (StyleId::SafeAreaIgnore, "container"),
        (StyleId::Height, "100%"),
    ];
    ops.extend([style(2, vec![], &root), style(3, vec![], &scroller)]);
    for &row in &ids {
        let reads = vec![(StyleId::PaddingBottom, observed(Edge::Bottom, None))];
        ops.push(style(row, reads, &[(StyleId::Height, height)]));
    }
    ops.extend([children(1, &[2]), children(2, &[3]), children(3, &ids)]);
    let mut k = owner(300.0, 400.0, ops);
    k.set_owner_band(2, Some([50.0, 0.0, 30.0, 0.0]), &[])
        .unwrap();
    lay_out(&mut k);
    k
}

#[test]
fn rows_that_pad_by_the_band_grow_the_content_and_settle() {
    // What a row reads moves the content's end; only the last row pads, by the whole band, as
    // where the content ends at the port's end or a few points either side of it
    let k = padding_rows(30, "40");
    assert_eq!(frame(&k, 39).3, 70.0);
    assert_eq!(frame(&k, 38).3, 40.0);
    assert!(k.safe_area_unsettled().is_empty());
    for height in ["38", "39", "40", "41", "42", "43"] {
        let k = padding_rows(10, height);
        let h: f32 = height.parse().unwrap();
        assert_eq!(frame(&k, 19).3, h + 30.0, "rows of {height}");
        assert_eq!(frame(&k, 18).3, h, "rows of {height}");
        assert!(k.safe_area_unsettled().is_empty(), "rows of {height}");
    }
}

#[test]
fn the_top_row_of_a_reversed_column_takes_its_start_padding_and_settles() {
    // A chat's oldest row, at the content's top, ignores the top: it takes the scroller's top
    // padding to the content's edge once and settles, and padding deeper than the 50-point band
    // leaves it clear of the area
    for (pad, height) in [("0", 40.0), ("10", 50.0), ("40", 80.0), ("60", 40.0)] {
        let rows = (10..=39).collect::<Vec<ViewId>>();
        let mut ops = create(3..=3);
        ops.extend(create(10..=39));
        let scroller = [
            (StyleId::SafeAreaIgnore, "container"),
            (StyleId::OverflowY, "scroll"),
            (StyleId::Height, "100%"),
            (StyleId::BoxSizing, "border-box"),
            (StyleId::Display, "flex"),
            (StyleId::FlexDirection, "column-reverse"),
            (StyleId::PaddingTop, pad),
        ];
        let root = [
            (StyleId::SafeAreaIgnore, "container"),
            (StyleId::Height, "100%"),
        ];
        ops.extend([style(2, vec![], &root), style(3, vec![], &scroller)]);
        for &row in &rows {
            let mut own = vec![(StyleId::Height, "40"), (StyleId::FlexShrink, "0")];
            if row == 39 {
                own.push((StyleId::SafeAreaIgnore, "container top"));
            }
            ops.push(style(row, vec![], &own));
        }
        ops.extend([children(1, &[2]), children(2, &[3]), children(3, &rows)]);
        let mut k = owner(300.0, 400.0, ops);
        k.set_owner_band(2, Some([50.0, 0.0, 30.0, 0.0]), &[])
            .unwrap();
        lay_out(&mut k);
        assert_eq!(frame(&k, 39).3, height, "padding {pad}");
        assert!(k.safe_area_unsettled().is_empty(), "padding {pad}");
        assert!(k.arena.observations.rounds <= 2, "padding {pad}");
    }
}

/// What `id` observes of the safe area on each edge now, top right bottom left, whether or not it
/// reads it (D6's reading on demand).
fn now(k: &Kernel, id: ViewId) -> [f32; 4] {
    k.observations_now(id).unwrap()[0].1.map(|v| v.unwrap())
}

/// The owner 2, 300 by 400 under `band`, holding the scroller 3, which fills it, passes the
/// container region and has the styles `own`, with a box from 10 for each of `boxes`' styles.
fn holding(own: &[(StyleId, &str)], boxes: &[&[(StyleId, &str)]], band: [f32; 4]) -> Kernel {
    let ids = (10..10 + boxes.len() as u32).collect::<Vec<ViewId>>();
    let mut ops = create(3..=3);
    ops.extend(create(ids.iter().copied()));
    let mut scroller = vec![
        (StyleId::SafeAreaIgnore, "container"),
        (StyleId::OverflowY, "scroll"),
        (StyleId::Height, "100%"),
        (StyleId::BoxSizing, "border-box"),
    ];
    scroller.extend_from_slice(own);
    let root = [
        (StyleId::SafeAreaIgnore, "container"),
        (StyleId::Height, "100%"),
    ];
    ops.extend([style(2, vec![], &root), style(3, vec![], &scroller)]);
    for (&id, styles) in ids.iter().zip(boxes) {
        ops.push(style(id, vec![], styles));
    }
    ops.extend([children(1, &[2]), children(2, &[3]), children(3, &ids)]);
    let mut k = owner(300.0, 400.0, ops);
    k.set_owner_band(2, Some(band), &[]).unwrap();
    lay_out(&mut k);
    k
}

#[test]
fn a_reversed_cross_axis_lies_against_the_contents_far_edge() {
    // `wrap-reverse` stacks 30 full-width rows of 40 from the bottom up, so the first observes the
    // bottom band, the last, at the content's top, the top band, and a middle one neither
    let band = [50.0, 39.0, 30.0, 22.0];
    let row: &[(StyleId, &str)] = &[
        (StyleId::Width, "300"),
        (StyleId::Height, "40"),
        (StyleId::FlexShrink, "0"),
    ];
    let wrap = [
        (StyleId::Display, "flex"),
        (StyleId::FlexWrap, "wrap-reverse"),
        (StyleId::AlignContent, "flex-start"),
    ];
    let k = holding(&wrap, &[row; 30], band);
    assert_eq!(now(&k, 10)[0..3], [0.0, 39.0, 30.0]);
    assert_eq!(now(&k, 24)[0..3], [0.0, 39.0, 0.0]);
    assert_eq!(now(&k, 39)[0..3], [50.0, 39.0, 0.0]);
    // Columns of 80 wrap sideways from the right, and right to left from the left
    let column: &[(StyleId, &str)] = &[
        (StyleId::Width, "80"),
        (StyleId::Height, "400"),
        (StyleId::FlexShrink, "0"),
    ];
    for (direction, first, last) in [
        ("ltr", [39.0, 0.0], [0.0, 22.0]),
        ("rtl", [0.0, 22.0], [39.0, 0.0]),
    ] {
        let mut own = wrap.to_vec();
        own.extend([
            (StyleId::FlexDirection, "column"),
            (StyleId::OverflowX, "scroll"),
            (StyleId::Direction, direction),
        ]);
        let k = holding(&own, &[column; 30], band);
        let sides = |id| [now(&k, id)[1], now(&k, id)[3]];
        assert_eq!(sides(10), first, "{direction}");
        assert_eq!(sides(39), last, "{direction}");
        assert_eq!(sides(24), [0.0, 0.0], "{direction}");
    }
}

#[test]
fn a_box_past_a_reversed_axis_end_adds_no_range() {
    // `row-reverse` flows the content from the right, so a box placed past the port's right lies
    // where no scroll reaches and adds no range on the left; one past the port's left adds its
    // distance there
    for (left, range) in [("900", 0.0), ("-900", 900.0)] {
        let boxes: &[&[(StyleId, &str)]] = &[
            &[
                (StyleId::Width, "300"),
                (StyleId::Height, "40"),
                (StyleId::FlexShrink, "0"),
            ],
            &[
                (StyleId::PositionType, "absolute"),
                (StyleId::Left, left),
                (StyleId::Width, "40"),
                (StyleId::Height, "40"),
            ],
        ];
        let own = [
            (StyleId::Display, "flex"),
            (StyleId::FlexDirection, "row-reverse"),
            (StyleId::PositionType, "relative"),
            (StyleId::OverflowX, "scroll"),
        ];
        let k = holding(&own, boxes, [0.0, 39.0, 0.0, 22.0]);
        let ranges = crate::scroll_extent::scroll_ranges(&k.arena, k.arena.slot_of(3).unwrap());
        assert_eq!([ranges[1], ranges[3]], [0.0, range], "left {left}");
    }
}

#[test]
fn a_classic_scrollbar_covers_its_part_of_the_band_and_a_last_row_settles() {
    // A 15-point horizontal scrollbar lies under the 30-point band outside the scrollport, so 15
    // reach the content's end; the last row, 10 short of that end, takes the padding once
    let boxes: &[&[(StyleId, &str)]] = &[
        &[(StyleId::Height, "1160")],
        &[(StyleId::Height, "40"), BOTTOM],
    ];
    let own = [
        (StyleId::PaddingBottom, "10"),
        (StyleId::OverflowX, "scroll"),
    ];
    let mut k = holding(&own, boxes, [0.0, 0.0, 30.0, 0.0]);
    k.set_host_cover(3, Some(crate::HostCover::Gutter([0.0, 15.0])))
        .unwrap();
    lay_out(&mut k);
    assert_eq!(frame(&k, 11).3, 50.0);
    assert_eq!(now(&k, 11)[2], 15.0);
    assert!(k.safe_area_unsettled().is_empty());
}

#[test]
fn an_observed_max_input_follows_the_contents_end_where_the_live_band_stops_short() {
    // The 380-point scroller ends 20 above the owner's foot: the live band of 0 does not reach
    // it, and the largest band, 50, reaches 30 past its port. The last row's input, measured
    // against that band, follows the content's end as an estimated tail grows and shrinks
    let boxes: &[&[(StyleId, &str)]] = &[
        &[(StyleId::Height, "1160")],
        &[(StyleId::Height, "40")],
        &[(StyleId::Height, "0")],
    ];
    let own = [
        (StyleId::Height, "380"),
        (StyleId::SafeAreaIgnore, "container bottom"),
    ];
    let mut k = holding(&own, boxes, [0.0; 4]);
    let reads = vec![(StyleId::PaddingLeft, observed(Edge::Bottom, None))];
    k.apply(
        0,
        2,
        &[style(
            11,
            reads,
            &[(StyleId::SafeAreaTrack, "observed-max")],
        )],
    )
    .unwrap();
    for bottom in [50.0, 0.0] {
        let update = crate::kernel::OwnerUpdate {
            band: Some([0.0, 0.0, bottom, 0.0]),
            configuration: Some(71),
            ..Default::default()
        };
        k.update_owner(2, update).unwrap();
        lay_out(&mut k);
    }
    for (epoch, tail, input) in [(3, "0", 30.0), (4, "80", 0.0), (5, "0", 30.0)] {
        k.apply(0, epoch, &[style(12, vec![], &[(StyleId::Height, tail)])])
            .unwrap();
        lay_out(&mut k);
        assert_eq!(left(&k, 11), input, "tail {tail}");
        assert_eq!(now(&k, 11)[2], 0.0, "tail {tail}");
    }
}

#[test]
fn moves_too_small_alone_add_up_in_what_a_reader_observes() {
    // The port's foot and the end padding each move 0.4 points, under the half-point tolerance,
    // and together move the last row's observation 0.8, which it takes
    let own = [
        (StyleId::SafeAreaIgnore, "container bottom"),
        (StyleId::SafeAreaIgnoreAlign, "top"),
        (StyleId::PaddingBottom, "20"),
    ];
    let mut k = scrolled(30, &own);
    for (epoch, height, pad) in [(2, "399.6", "20.4"), (3, "399.2", "20.8")] {
        let moved = [(StyleId::Height, height), (StyleId::PaddingBottom, pad)];
        k.apply(0, epoch, &[style(3, vec![], &moved)]).unwrap();
        lay_out(&mut k);
        let read = k.observation(39).unwrap()[2].unwrap();
        assert!((read - now(&k, 39)[2]).abs() < 0.01, "{read} at {height}");
    }
}

#[test]
fn an_axis_that_only_clips_keeps_the_side_bands_at_the_ports_edges() {
    // A vertical scroller that clips its 900-point child sideways shows its content at the port's
    // width, so its 300-point row observes the right band there; scrolling sideways, the content's
    // edge lies past the wide child
    let boxes: &[&[(StyleId, &str)]] = &[
        &[(StyleId::Width, "300"), (StyleId::Height, "40")],
        &[(StyleId::Width, "900"), (StyleId::Height, "500")],
    ];
    let band = [0.0, 39.0, 0.0, 22.0];
    for (overflow, narrow, wide) in [
        ("hidden", 39.0, 39.0),
        ("clip", 39.0, 39.0),
        ("scroll", 0.0, 39.0),
    ] {
        let k = holding(&[(StyleId::OverflowX, overflow)], boxes, band);
        assert_eq!(
            [now(&k, 10)[1], now(&k, 11)[1]],
            [narrow, wide],
            "{overflow}"
        );
    }
}

#[test]
fn overflow_columns_right_to_left_reach_past_the_ports_left() {
    // Two columns of 30 rows of 40 in an 80-point scroller overflow sideways into columns of
    // their own, from its left under `ltr` and its right under `rtl` (the range a scroll
    // timeline runs over too); the last column, at the content's far edge, observes that side's
    // band and a middle one neither
    for (direction, far) in [("ltr", 1), ("rtl", 3)] {
        let row: &[(StyleId, &str)] = &[(StyleId::Height, "40")];
        let own = [
            (StyleId::Display, "block"),
            (StyleId::ColumnCount, "2"),
            (StyleId::ColumnGap, "0"),
            (StyleId::Height, "80"),
            (StyleId::Width, "300"),
            (StyleId::OverflowX, "scroll"),
            (StyleId::Direction, direction),
        ];
        let k = holding(&own, &[row; 30], [0.0, 39.0, 0.0, 22.0]);
        let ranges = crate::scroll_extent::scroll_ranges(&k.arena, k.arena.slot_of(3).unwrap());
        assert_eq!(ranges[far], 1950.0, "{direction}");
        assert_eq!(ranges[4 - far], 0.0, "{direction}");
        assert_eq!(
            now(&k, 39)[far],
            if far == 1 { 39.0 } else { 22.0 },
            "{direction}"
        );
        assert_eq!(now(&k, 24)[far], 0.0, "{direction}");
    }
}

#[test]
fn columns_that_fit_keep_the_side_band_a_classic_scrollbar_leaves() {
    // Four rows of 40 fill two columns of an 80-point scroller; its 15-point vertical scrollbar,
    // on the left under `rtl` and on the right under `ltr`, covers 15 of the 22-point band there,
    // and the second column, against it, observes the other 7
    for (direction, edge) in [("rtl", 3), ("ltr", 1)] {
        for (gutter, observed) in [(0.0, 22.0), (15.0, 7.0)] {
            let row: &[(StyleId, &str)] = &[(StyleId::Height, "40")];
            let own = [
                (StyleId::Display, "block"),
                (StyleId::ColumnCount, "2"),
                (StyleId::ColumnGap, "0"),
                (StyleId::Height, "80"),
                (StyleId::Direction, direction),
            ];
            let mut k = holding(&own, &[row; 4], [0.0, 22.0, 0.0, 22.0]);
            k.set_host_cover(3, Some(crate::HostCover::Gutter([gutter, 0.0])))
                .unwrap();
            lay_out(&mut k);
            assert_eq!(now(&k, 12)[edge], observed, "{direction}, gutter {gutter}");
        }
    }
}

#[test]
fn columns_that_take_the_band_count_their_extent_from_their_columns() {
    // The owner's root pads 12 on the left and 4 on the right, which the column scroller takes;
    // its last row, at the content's far end, observes the whole band on that side
    for (epoch, direction, edge, band) in [(2, "ltr", 1, 39.0), (3, "rtl", 3, 22.0)] {
        let row: &[(StyleId, &str)] = &[(StyleId::Height, "40")];
        let own = [
            (StyleId::Display, "block"),
            (StyleId::Width, "100%"),
            (StyleId::Height, "80"),
            (StyleId::ColumnCount, "2"),
            (StyleId::ColumnGap, "0"),
            (StyleId::OverflowX, "scroll"),
        ];
        let mut k = holding(&own, &[row; 30], [0.0, 39.0, 0.0, 22.0]);
        let root = [
            (StyleId::PaddingLeft, "12"),
            (StyleId::PaddingRight, "4"),
            (StyleId::BoxSizing, "border-box"),
            (StyleId::Direction, direction),
        ];
        k.apply(0, epoch, &[style(2, vec![], &root)]).unwrap();
        lay_out(&mut k);
        assert_eq!(now(&k, 39)[edge], band, "{direction}");
        assert_eq!(now(&k, 24)[edge], 0.0, "{direction}");
    }
}
