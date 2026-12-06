//! `+` and `-` in `calc()` need white space on both sides (CSS Values 4
//! §10.8), so `calc(10+ 20)` is no value, as `calc(10+20)` is none.

use exact_forma::check;

use crate::common;

fn folds(value: &str) -> bool {
    let src = format!("forma t\n\ntheme\n  t = {value}\n");
    check(&src, &common::vocab()).is_ok()
}

fn folds_length(value: &str) -> bool {
    let src = format!("forma t\n\ntheme\n  t: length = {value}\n");
    check(&src, &common::vocab()).is_ok()
}

#[test]
fn an_operator_touching_its_left_operand_is_refused() {
    assert!(folds("rgb(calc(10 + 20) 0 0)"));
    assert!(!folds("rgb(calc(10+20) 0 0)"));
    assert!(!folds("rgb(calc(10+ 20) 0 0)"));
    assert!(!folds("rgb(10 20 30 / calc(1- .5))"));

    // Length math goes through the same reader (`measure.rs`).
    assert!(folds_length("calc(10px + 20px)"));
    assert!(folds_length("calc(10px - (20px))"));
    assert!(!folds_length("calc(10px+ 20px)"));
    assert!(!folds_length("calc(10px- 5px)"));
    assert!(!folds_length("calc((10px)+ 20px)"));
}
