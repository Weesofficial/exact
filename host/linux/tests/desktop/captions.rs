use super::*;

fn controls<const N: usize>(source: &str, ids: [&str; N]) -> [Control; N] {
    let plan = contract::compile(source).unwrap();
    #[cfg(feature = "reader-trial")]
    let provider = reader::Documents::default();
    #[cfg(not(feature = "reader-trial"))]
    let provider = ();
    let host = Host::boot(plan, "/", (), provider, (240, 240)).unwrap();
    let targets = ids.map(|id| target(&host, id));
    let frames = replies(host, [Action::End]);
    let mut all = frames.into_iter().next().unwrap().controls;
    targets.map(|target| {
        let at = all.iter().position(|c| c.target == target).unwrap();
        all.swap_remove(at)
    })
}

#[test]
fn seeded_hidden_text_gives_a_caption_neither_words_nor_style() {
    let [plain, first, item, strong] = controls(
        r##"component App:
  state n = 0
  action advance:
    n = n + 1
  view:
    column:
      button press=advance testId="plain":
        text "Save"
      button press=advance testId="first":
        text "Cancel" color="#ff0000" display="none"
        text "Save"
      button press=advance role="menuitem" testId="item":
        text "a draft" color="#ff0000" display="none"
        text "Save"
      button press=advance role="menuitem" testId="strong":
        text "a draft" display="none"
        text:
          strong "Sizes"
        text "›" aria-hidden=true
"##,
        ["plain", "first", "item", "strong"],
    );
    let names = [&plain, &first, &item, &strong].map(|c| &*c.name);
    assert_eq!(names, ["Save", "Save", "Save", "Sizes"]);
    assert_eq!((&*item.title, &*plain.title), ("Save", "Save"));
    assert!(item.runs == plain.runs && item.ink == plain.ink);
    assert_eq!(first.ink, plain.ink);
}
