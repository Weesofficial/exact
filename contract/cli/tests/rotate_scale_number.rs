//! `rotate` and `scale` read CSS number tokens: `5.` is not one (motion's
//! `parse_css_number`, which its transform functions already use).

fn compiles(attr: &str, value: &str) -> bool {
    let source = format!("component App\n  view\n    column {attr}=\"{value}\"\n");
    contract::compile(&source).is_ok()
}

#[test]
fn rotate_and_scale_read_css_number_tokens() {
    for (attr, value) in [
        ("rotate", "5.deg"),
        ("rotate", "x 5.e1deg"),
        ("rotate", "1. 0 0 45deg"),
        ("scale", "1."),
        ("scale", "1. 2"),
        ("scale", "50.%"),
    ] {
        assert!(!compiles(attr, value), "{attr}={value:?} compiled");
    }
    for (attr, value) in [
        ("rotate", "5deg"),
        ("rotate", ".5turn"),
        ("rotate", "1 0 0 45deg"),
        ("scale", "2"),
        ("scale", "50% .5"),
    ] {
        assert!(compiles(attr, value), "{attr}={value:?} refused");
    }
}
