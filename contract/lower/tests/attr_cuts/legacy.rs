use super::{compile, digest, lower, refused, sha, svg};
use exact_kernel_style::PropId;
use exact_plan::BindingKind;

#[test]
fn incompatible_replacements_keep_the_legacy_plan() {
    // These are the legacy digests for spellings whose semantics remain distinct.
    let legacy = [
        (
            "image \"/icon.png\" -exact-tint-color=\"red\"",
            "359dd23656b4af7973885087872b3ada42ff722c5cd9118c3cad9b47dc30816e",
        ),
        (
            "image \"/icon.png\" accent-color=\"red\"",
            "6e0d43234bafed038128fb575f545b5ca1752c4d16aa3c3fc729e4d2a222e5a6",
        ),
        (
            "image \"/icon.png\" accent-color=\"auto\"",
            "68280f44223e5ce96322d5919b87c51e0ab54b2a9ef51b4f83fc78bce02777a8",
        ),
        (
            "image \"symbol:add\" -exact-tint-color=\"red\"",
            "da76cac9d7ed790a8e2625c40d62dfcf40cd9799e7dff2e6d44990a81f40254f",
        ),
        (
            "button \"OK\" -exact-tint-color=\"red\"",
            "960c175037d2e84135e49fb569acb120fcf0f0b90df19e23c795a6536a02db62",
        ),
        (
            "svg width=32 height=32 -exact-tint-color=\"red\"",
            "e5787fbf66b3e639119f975e357fe58844dbce4d2861aa464194f9d1b31dcad9",
        ),
        (
            "button \"OK\" appearance=\"none\" -exact-press-opacity=0.5",
            "eb7498d9d12d8e824e0507b61cd60f079c1677e9346a4086d43e1a74877dea06",
        ),
        (
            "video \"/clip.mp4\" preventsDisplaySleepDuringVideoPlayback=true",
            "b99096152842410fa3d3cc45353ee1222720755e5c9563ba63144a10e01c5c44",
        ),
    ];
    for mapped in [false, true] {
        let outcomes: Vec<_> = legacy
            .iter()
            .filter_map(|(view, expected)| match lower(view, mapped) {
                Ok(plan) if sha(&plan) == *expected => None,
                Ok(plan) => Some(format!("{view}: {} != {expected}", sha(&plan))),
                Err(errors) => Some(format!("{view}: {errors:?}")),
            })
            .collect();
        assert!(outcomes.is_empty(), "{}", outcomes.join("\n"));
        refused(
            "button \"OK\" -exact-press-opacity-to=0.5",
            "`:active`",
            mapped,
        );
    }
}

#[test]
fn grouped_list_requires_list_style_directly() {
    for style in ["inset-grouped", "grouped", "plain"] {
        let view = format!("list listStyle=\"{style}\"");
        for mapped in [false, true] {
            let plan = lower(&view, mapped).unwrap();
            let row = plan
                .nodes
                .iter()
                .flat_map(|node| node.bindings.iter())
                .map(|id| plan.binding(id))
                .find(|row| row.kind == BindingKind::Prop && row.id == PropId::ListStyle as u16)
                .unwrap();
            assert!(row.written, "{view}");
        }
    }
}

#[test]
fn proposed_replacements_select_different_bindings() {
    for (old, new) in [
        (
            "image \"/icon.png\" -exact-tint-color=\"red\"",
            "image \"/icon.png\" accent-color=\"red\"",
        ),
        (
            "image \"symbol:add\" -exact-tint-color=\"red\"",
            "image \"symbol:add\" color=\"red\"",
        ),
        (
            "button \"OK\" -exact-tint-color=\"red\"",
            "button \"OK\" accent-color=\"red\"",
        ),
        (
            "svg width=32 height=32 -exact-tint-color=\"red\"",
            "svg width=32 height=32 color=\"red\"",
        ),
        (
            "button \"OK\" appearance=\"none\" -exact-press-opacity=0.5",
            "button \"OK\" appearance=\"none\"\n      :active\n        opacity=0.5",
        ),
        (
            "video \"/clip.mp4\" preventsDisplaySleepDuringVideoPlayback=true",
            "video \"/clip.mp4\" wakelock=\"screen\"",
        ),
    ] {
        for mapped in [false, true] {
            assert_ne!(digest(old, mapped), digest(new, mapped), "{old}\n{new}");
        }
    }
}

#[test]
fn tint_keeps_motion_and_the_shared_and_disabled_values() {
    let source = r#"keyframes Tint
  from -exact-tint-color="red"
  to -exact-tint-color="blue"

style Ink
  -exact-tint-color="red"

component App
  state muted = true
  view
    image "/icon.png" class=Ink disabled=muted transition="-exact-tint-color 1s" animation="Tint 1s"
      :disabled
        -exact-tint-color="gray"
"#;
    for mapped in [false, true] {
        assert_eq!(
            sha(&compile(source, mapped).unwrap()),
            "373da765946159ca8d663113cdea675534f1f7eba457e03de05a00da3b55c89c",
        );
    }
}

#[test]
fn svg_names_keep_their_legacy_rows_elsewhere() {
    let text = [
        (
            "feRadius",
            "3253737903f8a9546755a7b99b8b73146fdff7a7b4fd67215044687e57bc9db3",
        ),
        (
            "feOrder",
            "08dcc062e241e41036cd28e8820840395e3469fd993643d1ddc3a16048e5622d",
        ),
        (
            "textX",
            "578e55c080473a5125cc39602e766cf41098ed0e41bd603eeec2ec5f2ffc56ab",
        ),
        (
            "textY",
            "f7f759efb54cd192eac754f32610784171c3c11a5ff07d51fb3512b77d33b371",
        ),
        (
            "textDx",
            "9e5325da30e8ff890a110dc6330a71209756e38a67ebc8d5c243ac60ad759afd",
        ),
        (
            "textDy",
            "7882b6e4a706836f427c6f329ba459456db9a234a9330f469110aebf10970776",
        ),
    ];
    let lights = [
        (
            "lightX",
            "bd293758ebd88d791f9990eb68a1c12ec61a119cd2c1d8d3dd67eb2b5378de4d",
        ),
        (
            "lightY",
            "8b0682998941e649d2df07f00de4c1246466da6ad1828fff0be9510308adcd5d",
        ),
        (
            "lightZ",
            "dc004090af26ecd9efbd1fc9ee622578d487e71301296f646e82911aaf3a49c6",
        ),
    ];
    for mapped in [false, true] {
        for (old, prior) in text {
            assert_eq!(
                digest(&format!("text \"Words\" {old}=\"2\""), mapped),
                prior,
                "{old}"
            );
        }
        for (old, prior) in lights {
            assert_eq!(digest(&svg("feOffset", old, "2"), mapped), prior, "{old}");
        }
    }
}
