//! Text the platform shapes: the glyph runs of the first delta, and the revision that a changed environment raises.
use super::*;

#[test]
fn tier2_android_session_emits_exgl_v3_tail_and_invalidates_env() {
    use exact_text_android::{AndroidShaperBridge, HostGlyph, HostShapeRequest, HostShapedRun};

    struct MockBridge;
    impl AndroidShaperBridge for MockBridge {
        fn shape_run(&mut self, req: &HostShapeRequest<'_>) -> HostShapedRun {
            let utf16: Vec<u16> = req.context.encode_utf16().collect();
            let end = (req.target_utf16_start + req.target_utf16_len).min(utf16.len());
            let mut glyphs = Vec::with_capacity(end.saturating_sub(req.target_utf16_start));
            let mut total = 0.0f32;
            let scale = if req.weight >= 600 { 0.62 } else { 0.55 };
            for (i, &u) in utf16[req.target_utf16_start..end].iter().enumerate() {
                let adv = if u == b' ' as u16 {
                    req.size * 0.3
                } else {
                    req.size * scale
                };
                glyphs.push(HostGlyph {
                    id: u32::from(u),
                    face_key: req.face_key.to_owned(),
                    advance: adv,
                    x_offset: 0.0,
                    y_offset: 0.0,
                    utf16_index: (req.target_utf16_start + i) as u32,
                });
                total += adv;
            }
            HostShapedRun {
                total_advance: total,
                glyphs,
            }
        }
        fn font_metrics(
            &mut self,
            _face_key: &str,
            size: f32,
            _weight: u16,
        ) -> exact_layout::FontMetrics {
            exact_layout::FontMetrics {
                ascent: size * 0.82,
                descent: size * 0.22,
                line_gap: 0.0,
                x_height: size * 0.5,
                alphabetic_baseline: 0.0,
                ideographic_baseline: -(size * 0.22),
                hanging_baseline: size * 0.82,
            }
        }
        fn word_boundaries(&mut self, _text: &str, _lang_tag: &str) -> Option<Vec<usize>> {
            None
        }
        fn provider_version(&self) -> String {
            "mock-android-test".to_owned()
        }
    }

    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/tier2-text/app.contract");
    let plan = contract::compile_path(&path)
        .expect("compile tier2-text")
        .encode();
    let mut session = Session::boot_tier2_with_bridge(
        &plan,
        1,
        Viewport {
            width: 390.0,
            height: 844.0,
            font: 16.0,
        },
        SafeAreaInsets::default(),
        FixedMeasure,
        MockBridge,
    )
    .expect("boot tier2 android session");
    let delta = session
        .take_and_acknowledge_delta()
        .expect("initial tier2 delta")
        .to_vec();
    let magic = crate::tier2_text::GLYPH_TAIL_MAGIC.to_le_bytes();
    let pos = delta
        .windows(4)
        .rposition(|w| w == magic)
        .expect("delta must carry EXGL glyph-lines tail");
    let face_count = u32::from_le_bytes(delta[pos + 4..pos + 8].try_into().unwrap());
    assert!(
        face_count >= 2,
        "expected system + bold/serif/mono faces, got {face_count}"
    );
    assert!(
        delta[pos..].windows(4).any(|w| w == b"RVhH"),
        "expected base64 EXGL payload in Android Tier-2 delta tail"
    );
    // Decode every EXGL v3 payload from the tail and verify the multi-run paragraph.
    let mut at = pos + 8;
    for _ in 0..face_count {
        at += 4;
        let len = u32::from_le_bytes(delta[at..at + 4].try_into().unwrap()) as usize;
        at += 4 + len;
    }
    let glyph_count = u32::from_le_bytes(delta[at..at + 4].try_into().unwrap());
    at += 4;
    let mut found_multirun = None;
    let decode_b64 = |input: &[u8]| -> Vec<u8> {
        let val = |b: u8| -> u8 {
            match b {
                b'A'..=b'Z' => b - b'A',
                b'a'..=b'z' => b - b'a' + 26,
                b'0'..=b'9' => b - b'0' + 52,
                b'+' => 62,
                b'/' => 63,
                _ => 0,
            }
        };
        let mut out = Vec::new();
        for c in input.chunks(4) {
            let a = val(c[0]);
            let b = val(c[1]);
            out.push((a << 2) | (b >> 4));
            if c.len() > 2 && c[2] != b'=' {
                let d = val(c[2]);
                out.push((b << 4) | (d >> 2));
                if c.len() > 3 && c[3] != b'=' {
                    let e = val(c[3]);
                    out.push((d << 6) | e);
                }
            }
        }
        out
    };
    for _ in 0..glyph_count {
        let _node = u32::from_le_bytes(delta[at..at + 4].try_into().unwrap());
        let len = u32::from_le_bytes(delta[at + 4..at + 8].try_into().unwrap()) as usize;
        at += 8;
        let raw = decode_b64(&delta[at..at + len]);
        at += len;
        if raw.len() >= 16 && &raw[0..4] == b"EXGL" {
            let tlen = u32::from_le_bytes(raw[12..16].try_into().unwrap()) as usize;
            let src = std::str::from_utf8(&raw[16..16 + tlen]).unwrap_or("");
            if src.contains("Inline runs:") {
                let mut cur = 16 + tlen;
                let lcount = u32::from_le_bytes(raw[8..12].try_into().unwrap());
                let mut runs_info = Vec::new();
                for li in 0..lcount {
                    cur += 20;
                    let rcount = u32::from_le_bytes(raw[cur..cur + 4].try_into().unwrap());
                    cur += 4;
                    for _ in 0..rcount {
                        let face = u32::from_le_bytes(raw[cur..cur + 4].try_into().unwrap());
                        let color = u32::from_le_bytes(raw[cur + 8..cur + 12].try_into().unwrap());
                        let deco = raw[cur + 12];
                        let gc = u32::from_le_bytes(raw[cur + 13..cur + 17].try_into().unwrap());
                        cur += 17;
                        let mut first_src = u32::MAX;
                        let mut last_src = 0u32;
                        for _ in 0..gc {
                            let s0 =
                                u32::from_le_bytes(raw[cur + 14..cur + 18].try_into().unwrap());
                            let s1 =
                                u32::from_le_bytes(raw[cur + 18..cur + 22].try_into().unwrap());
                            first_src = first_src.min(s0);
                            last_src = last_src.max(s1);
                            cur += 22;
                        }
                        let snippet = src
                            .get(first_src as usize..last_src as usize)
                            .unwrap_or("?");
                        runs_info.push((li, face, color, deco, gc, snippet.to_owned()));
                    }
                }
                found_multirun = Some((src.to_owned(), lcount, runs_info));
            }
        }
    }
    let (src, _lcount, runs_info) = found_multirun.expect("multi-run paragraph EXGL must exist");
    assert_eq!(
        src,
        "Inline runs: bold, serif italic, monospace, underlined, and struck in one paragraph."
    );
    assert!(
        runs_info
            .iter()
            .any(|(_, face, _, _, _, s)| *face != 0 && s == "bold"),
        "expected distinct bold face on strong 'bold' run, got {runs_info:?}"
    );
    assert!(
        runs_info
            .iter()
            .any(|(_, face, _, _, _, s)| *face != 0 && s == "serif italic"),
        "expected serif-italic face on em 'serif italic' run, got {runs_info:?}"
    );
    assert!(
        runs_info
            .iter()
            .any(|(_, face, color, _, _, s)| *face != 0 && *color != 0 && s == "monospace"),
        "expected monospace face + color on 'monospace' run, got {runs_info:?}"
    );
    assert!(
        runs_info
            .iter()
            .any(|(_, _, color, deco, _, s)| *color != 0 && *deco == 1 && s == "underlined"),
        "expected blue underline on 'underlined' run, got {runs_info:?}"
    );
    assert!(
        runs_info
            .iter()
            .any(|(_, _, color, deco, _, s)| *color != 0 && *deco == 2 && s == "struck"),
        "expected gray line-through on 'struck' run, got {runs_info:?}"
    );
    assert!(
        runs_info
            .iter()
            .any(|(_, _, _, _, _, s)| s.contains("paragraph")),
        "expected trailing 'in one paragraph.' glyphs, got {runs_info:?}"
    );
    assert_eq!(session.invalidate_tier2_env(), 1);
    assert_eq!(session.invalidate_tier2_env(), 2);
}
