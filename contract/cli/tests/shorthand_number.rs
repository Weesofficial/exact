//! A length inside a CSS shorthand is a CSS number token and a unit: `1.px`
//! is not one (the kernel's `parse_css_number`), so `border` and
//! `border-width` refuse it as their longhands do.

fn compiles(attr: &str, value: &str) -> bool {
    let source = format!("component App\n  view\n    column {attr}=\"{value}\"\n");
    contract::compile(&source).is_ok()
}

#[test]
fn shorthand_lengths_are_css_number_tokens() {
    for (attr, value) in [
        ("border", "1.px solid red"),
        ("border-width", "1.px 2px"),
        ("border-width", "1. 2px"),
        ("border-width", "1.e1px 2px"),
    ] {
        assert!(!compiles(attr, value), "{attr}={value:?} compiled");
    }
    for (attr, value) in [
        ("border", "1px solid red"),
        ("border", ".5px solid red"),
        ("border-width", "+1px 2px"),
        ("border-width", "1e1px"),
    ] {
        assert!(compiles(attr, value), "{attr}={value:?} refused");
    }
}
