//! Which scroll boxes a route session saves and places.
use crate::{plan, projection, regressions_tests::fixture, route_scroll};

#[test]
fn scroll_restoration_manual_opts_out_of_scroll_kinds() {
    let source = r#"component App
  view
    column
      scroll height=120 testId="default"
        text "Default"
      scroll height=120 scroll-restoration="auto" testId="auto"
        text "Auto"
      scroll height=120 scroll-restoration="manual" testId="manual"
        text "Manual"
      box overflow-x="auto" scroll-restoration="manual" testId="manual-box"
        text "Carousel"
"#;
    let compiled = contract::compile(source).unwrap();
    let plan = plan::Plan::new(&compiled);
    let ids: Vec<_> = route_scroll::scroll_kinds(&plan)
        .into_iter()
        .map(|i| projection::props::literal(&plan, i, exact_kernel_style::PropId::TestId).unwrap())
        .collect();
    assert_eq!(ids, ["default", "auto"]);
}

#[test]
fn scroll_restoration_takes_one_of_two_words() {
    for (word, admitted) in [
        ("\"auto\"", true),
        ("\"manual\"", true),
        ("\"none\"", false),
        ("(own ? \"manual\" : \"auto\")", false),
        ("mode", false),
    ] {
        let mode = if word == "mode" {
            "  derive mode = \"manual\"\n"
        } else {
            ""
        };
        let source = format!(
            "component App:\n  state own = true\n{mode}  action flip:\n    own = !own\n  view:\n    column:\n      button \"Flip\" press=flip\n      scroll height=100 scroll-restoration={word}:\n        text `${{own}}`\n      if own:\n        scroll height=100 scrollTop=(own ? 9 : 0) scroll-restoration={word}:\n          text \"Shown\"\n"
        );
        for development in [false, true] {
            let (_temp, mut request) = fixture(&source);
            request.development = development;
            match crate::prepare(&request) {
                Ok(site) => {
                    let page = String::from_utf8_lossy(&site.files["index.html"]);
                    assert!(admitted && !page.contains("...{}"), "{word}: {page}");
                }
                Err(e) => assert!(
                    !admitted && format!("{e:?}").contains("scroll-restoration is"),
                    "{word}: {e:?}"
                ),
            }
        }
    }
}
