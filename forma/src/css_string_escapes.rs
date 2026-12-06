//! A `"` string in a value ends at its first unescaped `"`, as `lex` reads one.

use crate::css::{over_limit, parse, Item};

#[test]
fn an_escaped_quote_does_not_end_a_string() {
    let items = parse(r#"font("say \"hi\"") 1px"#).unwrap();
    let [Item::Func(_, args, _), Item::Dim(..)] = items.as_slice() else {
        panic!("{items:?}")
    };
    assert!(matches!(args[0].as_slice(), [Item::Str(_)]));
}

#[test]
fn parentheses_after_an_escaped_quote_are_still_text() {
    let nest = "(".repeat(crate::MAX_VALUE_DEPTH + 1);
    assert_eq!(over_limit(&format!(r#""a\"{nest}""#)), None);
}

#[test]
fn an_escaped_quote_in_a_platform_fallback_does_not_end_its_string() {
    let items = parse(r#"-exact-platform-color(ios red, font("a\")"))"#).unwrap();
    assert!(matches!(items.as_slice(), [Item::Func(..)]), "{items:?}");
}
