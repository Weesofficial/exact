//! `flex`'s grow and shrink are CSS number tokens: `1.` is not one (the
//! kernel's `parse_css_number` refuses it), so `flex="1. 1"` is refused.

#[test]
fn flex_factor_is_a_css_number_token() {
    for value in ["1. 1", "1 1.", "1.e2", "1. 1 10px", "0.", "1 0.", "0.e2"] {
        let source = format!("component App\n  view\n    column flex=\"{value}\"\n");
        assert!(
            contract::compile(&source).is_err(),
            "flex={value:?} compiled"
        );
    }
    for value in ["1 1", ".5 .5", "+2 1", "1e2 1 10px"] {
        let source = format!("component App\n  view\n    column flex=\"{value}\"\n");
        contract::compile(&source).unwrap_or_else(|e| panic!("flex={value:?}: {e}"));
    }
}
