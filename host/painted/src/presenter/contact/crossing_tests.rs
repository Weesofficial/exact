use super::crossing::Crossing;

const ROWS: &str =
    include_str!("../../../../android/canvas/src/test/resources/touch-crossings.tsv");

fn point(field: &str) -> (f32, f32) {
    let (x, y) = field.split_once(',').unwrap();
    (x.parse().unwrap(), y.parse().unwrap())
}

#[test]
fn crossing_matches_the_reader_fixture() {
    let rows = ROWS.lines().skip(1);
    assert_eq!(rows.clone().count(), 128);
    for row in rows {
        let fields: Vec<_> = row.split('\t').collect();
        let [name, origin, slop, samples, first, axis, tie, dx_sign, dy_sign] = fields.as_slice()
        else {
            panic!("invalid crossing row: {row}");
        };
        let samples: Vec<_> = samples.split_whitespace().map(point).collect();
        let expected = (*first != "-").then(|| {
            (
                first.parse::<usize>().unwrap(),
                *axis,
                tie.parse::<u8>().unwrap(),
                (
                    dx_sign.parse::<i8>().unwrap(),
                    dy_sign.parse::<i8>().unwrap(),
                ),
            )
        });
        let slop = f64::from(slop.parse::<f32>().unwrap());
        let actual = Crossing::of(point(origin), &samples, slop).map(|(index, crossing)| {
            let axis = if crossing.sideways { "X" } else { "Y" };
            (index, axis, u8::from(crossing.tie), crossing.signs)
        });
        assert_eq!(actual, expected, "{name}");
    }
}

#[test]
fn crossing_matches_pointer_moved_and_ieee_predicates() {
    let slops = [0.0f32, 1.0, 4.0, 8.0, 21.0];
    let origins = [
        (0.0f32, 0.0f32),
        (100.0, 400.0),
        (-113.5, 47.25),
        (88.0, 0.0),
        (52.0, 52.000004),
        (f32::NAN, 400.0),
        (100.0, f32::NAN),
        (f32::NAN, f32::NAN),
    ];
    let deltas = [
        -30.0f32,
        -21.0,
        -16.0,
        -8.5,
        -8.0,
        -1.0,
        -0.0,
        0.0,
        1.0,
        8.0,
        8.5,
        16.0,
        21.0,
        30.0,
        f32::NAN,
        f32::NEG_INFINITY,
        f32::INFINITY,
    ];

    for slop in slops {
        let slop64 = f64::from(slop);
        for (ox, oy) in origins {
            for dx0 in deltas {
                for dy0 in deltas {
                    let x = if dx0.is_finite() { ox + dx0 } else { dx0 };
                    let y = if dy0.is_finite() { oy + dy0 } else { dy0 };

                    // Differential against strict IEEE-754 f32 crossing predicates.
                    let dx32 = f64::from(x - ox);
                    let dy32 = f64::from(y - oy);
                    let (ax32, ay32) = (dx32.abs(), dy32.abs());
                    let got32 = Crossing::of((ox, oy), &[(x, y)], slop64);
                    assert_eq!(got32.is_some(), ax32 > slop64 || ay32 > slop64);
                    if let Some((idx, c)) = got32 {
                        assert_eq!(idx, 0);
                        assert_eq!(c.sideways, ax32 > ay32);
                        assert_eq!(c.vertical(), ay32 > ax32);
                        assert_eq!(c.tie, ax32 == ay32);
                        assert_eq!(c.signs.0, i8::from(dx32 > 0.) - i8::from(dx32 < 0.));
                        assert_eq!(c.signs.1, i8::from(dy32 > 0.) - i8::from(dy32 < 0.));
                    }

                    // Differential against origin/main pointer_moved (f64 subtraction on finite inputs).
                    let dx64 = f64::from(x) - f64::from(ox);
                    let dy64 = f64::from(y) - f64::from(oy);
                    let (ax64, ay64) = (dx64.abs(), dy64.abs());
                    let got64 = Crossing::of(
                        (f64::from(ox), f64::from(oy)),
                        &[(f64::from(x), f64::from(y))],
                        slop64,
                    );
                    if ox.is_finite() && oy.is_finite() && x.is_finite() && y.is_finite() {
                        assert_eq!(got64.is_some(), ax64.max(ay64) > slop64);
                        let moved_skips = ax64.max(ay64) <= slop64;
                        assert_ne!(got64.is_some(), moved_skips);
                    } else {
                        assert_eq!(got64.is_some(), ax64 > slop64 || ay64 > slop64);
                    }
                    if let Some((_, c)) = got64 {
                        assert_eq!(c.sideways, ax64 > ay64);
                        assert_eq!(c.vertical(), ay64 > ax64);
                        assert_eq!(c.tie, ax64 == ay64);
                    }
                }
            }
        }
    }

    // Batched history skips NaN samples and matches Kotlin TouchCrossingTest.
    let (idx, c) = Crossing::of(
        (100.0f32, 400.0),
        &[(100.0, f32::NAN), (100.0, 340.0)],
        16.0,
    )
    .unwrap();
    assert_eq!(
        (idx, c.sideways, c.vertical(), c.tie, c.signs),
        (1, false, true, false, (0, -1))
    );

    // Unordered deltas keep ax > ay = false and ay > ax = false.
    let (idx, c) = Crossing::of((100.0f32, 100.0), &[(140.0, f32::NAN)], 16.0).unwrap();
    assert_eq!(
        (idx, c.sideways, c.vertical(), c.tie, c.signs),
        (0, false, false, false, (1, 0))
    );

    let (idx, c) = Crossing::of((f32::NAN, 400.0f32), &[(220.0, 340.0)], 16.0).unwrap();
    assert_eq!(
        (idx, c.sideways, c.vertical(), c.tie, c.signs),
        (0, false, false, false, (0, -1))
    );

    // stage_move uses !(dx.max(dy) <= SLOP), which diverges from Crossing::of on (NaN, NaN);
    // stage_move therefore remains unwired in change 1a.
    assert!(Crossing::of((200.0f32, 500.0), &[(f32::NAN, f32::NAN)], 8.0).is_none());
    let stage_skips = f32::NAN.max(f32::NAN) <= 8.0;
    assert!(!stage_skips);
}
