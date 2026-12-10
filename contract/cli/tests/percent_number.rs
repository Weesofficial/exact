//! A percentage is a CSS number token and `%`: `1.%` is not one, as `1.px`
//! is not a length (the kernel's `parse_css_number`), so a length row refuses it.

#[test]
fn percent_length_is_a_css_number_token() {
    for attr in ["width", "flex-basis", "padding"] {
        for v in ["1.%", "1.e1%"] {
            let s = format!("component App\n  view\n    column {attr}=\"{v}\"\n");
            assert!(contract::compile(&s).is_err(), "{attr}={v:?} compiled");
        }
        let s = format!("component App\n  view\n    column {attr}=\"50%\"\n");
        contract::compile(&s).unwrap_or_else(|e| panic!("{attr}=50%: {e}"));
    }
}
