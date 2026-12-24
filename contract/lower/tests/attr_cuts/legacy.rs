use super::{compile, digest, lower, refused, sha, svg};
use exact_kernel_style::PropId;
use exact_plan::BindingKind;

#[test]
fn incompatible_replacements_keep_the_legacy_plan() {
    // These are the legacy digests for spellings whose semantics remain distinct.
    let legacy = [
        (
            "image \"/icon.png\" -exact-tint-color=\"red\"",
            "bf975e6bdb9b3037837db5fa0583396f38e2e414d8882afe0d0718aee1ebd412",
        ),
        (
            "image \"/icon.png\" accent-color=\"red\"",
            "406c8c37f011f7397140d648945e8e925a67cc1b4adb1c67409e504625f3e334",
        ),
        (
            "image \"/icon.png\" accent-color=\"auto\"",
            "8845ed0b68d48dd21da52e89af8f3477435bbc9dd0e3a9666d67375e1f7c1873",
        ),
        (
            "image \"symbol:add\" -exact-tint-color=\"red\"",
            "10f6197de98f969c4a8c9eb662dc91f57f7f22aec2631b097047d508432f7c66",
        ),
        (
            "button \"OK\" -exact-tint-color=\"red\"",
            "23f5627a1fda3f690ff6aca5d2beba5df766dcd17afef18caaa0d2fd42c2f19c",
        ),
        (
            "svg width=32 height=32 -exact-tint-color=\"red\"",
            "4578743a013003ac2a8809b121732093ffe5e6cd20f1cb0f75ab84dbbc93449b",
        ),
        (
            "button \"OK\" appearance=\"none\" -exact-press-opacity=0.5",
            "ce69d134cd626d83a7d363ad48ef71eef15563e36cacfaa8d3c2226fa82438cd",
        ),
        (
            "video \"/clip.mp4\" preventsDisplaySleepDuringVideoPlayback=true",
            "3bf031fc807c9dd76e3662fa6f36256993d40587694da5ea467c733d327f291e",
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
            "783c241fec4aaf59b40455f8cc4cbd48c5b870e4b8623085cb0741887ffa7562",
        );
    }
}

#[test]
fn svg_names_keep_their_legacy_rows_elsewhere() {
    let text = [
        (
            "feRadius",
            "29c89a97d7b49010c39bcbbddba85645aca5ad581fb23fd88326d7ba5463275f",
        ),
        (
            "feOrder",
            "bf617d488f895c6b35258180edb9ba5247842e93ca1ac0924a32a15475fff24f",
        ),
        (
            "textX",
            "eb17ef394c2dbbea5e5153fc4e638035fdc449f3e75d609b27e647e7c24ceaea",
        ),
        (
            "textY",
            "92063bb9ad186c01a88aed1bbdc7f8b2778e48f7a4045d7269b9e2c6da3b5f25",
        ),
        (
            "textDx",
            "af587c9ff7da35b9d69b19d87ac4f2049595baf5062e1911da43515e83c026e5",
        ),
        (
            "textDy",
            "985031cb4415167b7947245a369f0c70853245e833c814003521bfc1a674d815",
        ),
    ];
    let lights = [
        (
            "lightX",
            "2fcc6101d6e4b1e1e5f0510053110f1c6906b76d031b6c85b992d74f260eab9a",
        ),
        (
            "lightY",
            "720509f0f315edb157b19ea6353c2ed753dbb4a49f07106b8a9a3d9d237430b7",
        ),
        (
            "lightZ",
            "ce907418ab7875bb728f848c58acb0289d7e27045c7f2ae942de20eb6989ec9d",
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
