//! CSS keywords are ASCII case-insensitive, and the motion crate reads a
//! transition's easing so (`Step-Start`, `STEPS(4, Jump-Both)`): an easing
//! token written `EASE` is the keyword, not an unknown name.

use exact_forma::check;

use crate::common;

#[test]
fn an_easing_keyword_in_any_case_is_the_keyword() {
    let src = "forma t\n\ntheme\n  easing.a = EASE\n  easing.b: easing = Ease-In-Out\n";
    let f = check(src, &common::vocab()).unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(f.value("easing.a", 0).unwrap().css(), "ease");
    assert_eq!(f.value("easing.b", 0).unwrap().css(), "ease-in-out");
}
