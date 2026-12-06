//! `+` and `-` in `calc()` need white space on both sides (CSS Values 4
//! §10.1), so `calc(10+ 20)` is no value, as `calc(10+20)` is none.

use exact_forma::check;

use crate::common;

fn folds(value: &str) -> bool {
    let src = format!("forma t\n\ntheme\n  t = {value}\n");
    check(&src, &common::vocab()).is_ok()
}

#[test]
fn an_operator_touching_its_left_operand_is_refused() {
    assert!(folds("rgb(calc(10 + 20) 0 0)"));
    assert!(!folds("rgb(calc(10+20) 0 0)"));
    assert!(!folds("rgb(calc(10+ 20) 0 0)"));
    assert!(!folds("rgb(10 20 30 / calc(1- .5))"));
}
