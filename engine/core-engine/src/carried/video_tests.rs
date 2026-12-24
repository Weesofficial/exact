#[test]
fn video_controls_do_not_change_playback_or_source_flags() {
    use exact_core::scene_delta::columns::{link, Value};
    use exact_core_plan::vocab::PropId;
    let mut held = None;
    let write = link(|_, _| unreachable!()).write;
    for id in [PropId::Muted, PropId::Playsinline] {
        write(&mut held, id as u16, Some(&Value::Bool(true))).unwrap();
    }
    // Paused by default, muted, inline, bundled source.
    let base = 1 | 4 | 8 | 16;
    for (value, expected) in [(None, base), (Some(true), base | 32), (Some(false), base)] {
        write(
            &mut held,
            PropId::Controls as u16,
            value.map(Value::Bool).as_ref(),
        )
        .unwrap();
        assert_eq!(
            super::video_flags(held.as_deref().unwrap(), "demo.mp4"),
            expected
        );
    }
}

#[test]
fn video_flags_keep_source_and_playback_independent() {
    use exact_core::scene_delta::columns::{link, Value};
    use exact_core_plan::vocab::PropId;
    let mut held = None;
    let write = link(|_, _| unreachable!()).write;
    for (key, value, paused) in [
        (PropId::Autoplay, false, 1),
        (PropId::Autoplay, true, 0),
        (PropId::Paused, true, 1),
        (PropId::Paused, false, 0),
        (PropId::Autoplay, false, 0),
    ] {
        write(&mut held, key as u16, Some(&Value::Bool(value))).unwrap();
        for (src, source) in [
            ("", 0),
            ("assets/clip.wav", 16),
            ("assets/a:b.mp4", 16),
            ("app:/assets/song.mp3", 0),
            ("HTTP://example.org/clip.wav", 0),
            ("https://example.org/movie.mp4", 0),
        ] {
            assert_eq!(
                super::video_flags(held.as_deref().unwrap(), src),
                paused | source,
                "{key:?}={value} {src}"
            );
        }
    }
}

#[test]
fn playback_values_keep_htmls_defaults_and_the_players_limits() {
    use exact_core::scene_delta::columns::{link, Value};
    use exact_core_plan::vocab::PropId::{self, CurrentTime, PlaybackRate, Volume};
    let write = link(|_, _| unreachable!()).write;
    let number = |n: f64| Value::Float(n.to_bits());
    let media = |values: &[(PropId, Value)], audio| {
        let mut held = None;
        write(&mut held, PropId::Muted as u16, Some(&Value::Bool(true))).unwrap();
        for (id, value) in values {
            write(&mut held, *id as u16, Some(value)).unwrap();
        }
        super::video_playback(held.as_deref().unwrap(), audio)
    };
    let read = |values: &[(PropId, Value)]| media(values, false);
    assert_eq!(read(&[]), [1., 1., -1.]);
    let authored = [
        (Volume, number(0.2)),
        (PlaybackRate, Value::Int(2)),
        (CurrentTime, number(30.5)),
    ];
    assert_eq!(read(&authored), [0.2, 2., 30.5]);
    assert_eq!(media(&authored, true), [1., 1., -1.], "an audio's levels");
    let high = [Volume, PlaybackRate, CurrentTime].map(|id| (id, number(1e300)));
    assert_eq!(read(&high), [1., 4., f32::MAX]);
    let low = [Volume, PlaybackRate, CurrentTime].map(|id| (id, number(-0.5)));
    assert_eq!(read(&low), [0., 0.25, -1.]);
    let unusable = [Volume, PlaybackRate, CurrentTime].map(|id| (id, number(f64::NAN)));
    assert_eq!(read(&unusable), [1., 1., -1.]);
}

#[test]
fn switching_background_playback_changes_only_the_policy_bit() {
    use exact_core::scene_delta::{columns::Kind, Operand};
    use exact_core_plan::vocab::PropId::AudiovisualBackgroundPlaybackPolicy;
    let mut core = exact_core::CoreSession::new(1);
    core.set_layout_factory(Some(exact_core_layout::driver_all_without_inline));
    let node = core.turn(|turn| turn.create_text("")).unwrap();
    for (word, bit) in [
        ("automatic", 0),
        ("continuesIfPossible", 64),
        ("pauses", 0),
        ("unknown", 0),
    ] {
        core.turn(|turn| {
            turn.set_column(
                exact_core_plan::COLUMNS.store,
                node,
                AudiovisualBackgroundPlaybackPolicy as u16,
                Kind::Str,
                Some(Operand::Text(word)),
            )
        })
        .unwrap();
        let properties = core.reader().get(node).unwrap().properties;
        assert_eq!(
            super::video_flags(properties.carried().as_deref().unwrap(), "clip.mp4"),
            17 | bit
        );
    }
}
