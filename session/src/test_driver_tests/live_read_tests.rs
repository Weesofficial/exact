use super::*;

/// A live read never goes idle, so only the test's own clock steps may ask again.
#[test]
fn a_live_read_asks_again_only_when_the_test_moves_the_clock() {
    let dir = Dir::fresh().unwrap();
    std::fs::write(
        dir.0.join("app.contract"),
        r#"type Note = { title: string }
source load() -> Note:
  url "https://rooms.example/note"
  live
source rename(title: string) -> Note:
  url "https://rooms.example/rename"
  method "POST"
  body json
component App:
  resource feed = load() as shape Note else empty(title="loading")
  mutation saved as shape Note
  action save():
    send saved = rename("mine")
  view:
    column:
      text feed.title testId="title"
      button "Save" press=save testId="save"
"#,
    )
    .unwrap();
    std::fs::write(
        dir.0.join("app.test.contract"),
        r#"test "another user's change":
  answer fetch "https://rooms.example/note" with 200 {"title":"one"}
  reload
  expect text "title" == "one"
  expect request GET "https://rooms.example/note"
  answer fetch "https://rooms.example/note" with 200 {"title":"two"}
  clock settle
  clock +999
  expect text "title" == "one"
  expect no requests
  clock +1
  expect text "title" == "two"
  expect request GET "https://rooms.example/note"
test "the user's own change":
  answer fetch "https://rooms.example/note" with 200 {"title":"one"}
  answer fetch "https://rooms.example/rename" with 200 {"title":"mine"}
  reload
  answer fetch "https://rooms.example/note" with 200 {"title":"mine"}
  tap "save"
  clock settle
  expect text "title" == "mine"
test "a long wait":
  answer fetch "https://rooms.example/note" with 200 {"title":"one"}
  reload
  clock +60000
  expect fetch "https://rooms.example/note" times == 62
  expect no failures
"#,
    )
    .unwrap();
    let out = exact_test(&dir.0, "app.test.contract");
    assert_eq!(out.text, "3 tests, 0 failed", "{:?}", out.findings);
}
