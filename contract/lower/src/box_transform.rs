//! `transform` on a box: CSS's list of 2D functions (LLP 1055.000 D5).
//!
//! CSS applies the individual `translate`, `rotate` and `scale` properties in
//! that order, before `transform` (CSS Transforms 2 §6.1). A `transform` that
//! is each of those functions at most once, in that order, is the rows it
//! names, and lowers to them, because every host draws the rows:
//! `transform="translate(10px) rotate(45deg) scale(2)"` is `translate="10px"
//! rotate="45deg" scale=2`. Any other list is the `transform` row, which the
//! web draws. So is a list that stands beside one of the rows, and one that a
//! transition or an animation of `transform` replaces: as rows it would
//! compose with the animated list.
//!
//! A literal is read wherever the lowering can see it, through a class and
//! each arm of a choice. A bound string is refused.

use crate::{err, LowerError, Lowerer};
use contract_syntax::{Attr, Expr, Span};
use exact_kernel_style::style::offset::Offset;
use exact_kernel_style::svg::TransformList;
use exact_motion::{TransitionProperty, Transitions};
use std::fmt::Write as _;

/// The rows, in the order CSS applies them.
pub(crate) const ROWS: [&str; 3] = ["translate", "rotate", "scale"];

/// The most functions one list takes on a box.
const MAX: usize = 8;

/// How to keep a list's functions the same at both ends of a motion.
const SAME: &str = "Give each stop the same functions in the same order, or `none`. A function that a stop does not need takes its neutral value, as `scaleY(1)` or `skewX(0deg)`";

/// A box's `transform` attribute rewritten as its rows or as one checked
/// list, `None` when the element has none or is an SVG element (which reads
/// SVG's grammar too). `in_svg` says the element is inside an `svg`, and
/// `animated` that one of its animations sets `transform`.
pub(crate) fn lower(
    tag: &str,
    in_svg: bool,
    attrs: &[Attr],
    animated: bool,
) -> Result<Option<Vec<Attr>>, LowerError> {
    // The elements `check_svg` counts as SVG.
    if crate::svg::is_element(tag) || tag == "svg" || (tag == "text" && in_svg) {
        return Ok(None);
    }
    let Some(index) = attrs
        .iter()
        .position(|a| a.name == "transform" && !crate::native::leftover(tag, a))
    else {
        return Ok(None);
    };
    let transform = &attrs[index];
    let mut out = attrs.to_vec();
    let whole = animated
        || attrs.iter().any(|a| ROWS.contains(&a.name.as_str()))
        || transitions(attrs, TransitionProperty::Transform);
    let Some(rows) = (!whole).then(|| split(&transform.value).ok()).flatten() else {
        let mut lists = Vec::new();
        out[index].value = list(&transform.value, &mut lists).map_err(|clause| LowerError {
            id: "lower-attr-tag",
            message: format!("{}; here {clause}", crate::vocab::BOX_TRANSFORM_REFUSAL),
            span: transform.span,
        })?;
        let moves = transitions(attrs, TransitionProperty::All);
        lists.retain(|l| !l.0.is_empty());
        if moves && lists.iter().any(|l| !l.matches(&lists[0])) {
            return err(
                "lower-attr-value",
                format!("this `transition` moves between `transform`s that name different functions. {SAME}"),
                transform.span,
            );
        }
        return Ok(Some(out));
    };
    out.remove(index);
    for (name, value) in ROWS.into_iter().zip(rows) {
        if matches!(value, Expr::None(_)) {
            continue;
        }
        out.insert(
            index,
            Attr {
                name: name.into(),
                value,
                span: transform.span,
                written: transform.written,
            },
        );
    }
    Ok(Some(out))
}

/// Whether a literal `transition` names `property`.
fn transitions(attrs: &[Attr], property: TransitionProperty) -> bool {
    let mut names = false;
    for a in attrs.iter().filter(|a| a.name == "transition") {
        crate::svg::each_literal(&a.value, &mut |text, _| {
            let list = Transitions::parse(text).unwrap_or_default();
            names |= list.0.iter().any(|t| t.property == property);
            Ok(())
        })
        .expect("the visit refuses nothing");
    }
    names
}

impl Lowerer<'_> {
    /// Record a box's checked `transform`.
    pub(crate) fn note_transform(&mut self, value: &Expr, span: Span) {
        let mut lists = Vec::new();
        crate::svg::each_literal(value, &mut |text, _| {
            lists.push((text.to_owned(), span));
            Ok(())
        })
        .expect("the visit refuses nothing");
        self.note_lists(&lists, false);
    }

    /// Prefer a list with a function the diagnostic can name.
    pub(crate) fn note_lists(&mut self, lists: &[(String, Span)], animated: bool) {
        let Some(sites) = self.sites.as_mut() else {
            return;
        };
        let site = if animated {
            &mut sites.animated_transform
        } else {
            &mut sites.transform
        };
        if matches!(site, Some((_, Some(_)))) {
            return;
        }
        let odd = lists.iter().find_map(|(text, span)| {
            let mut names = text.split([' ', '(']);
            let name = names.find(|n| n.starts_with("skew") || *n == "matrix")?;
            Some((*span, Some(name.to_owned())))
        });
        let first = lists.first().map(|(_, span)| (*span, None));
        *site = odd.or(site.take()).or(first);
    }
}

/// The value with each literal in CSS's grammar, and those literals' lists in
/// `lists`; a string the compiler cannot read is the refusal's clause.
fn list(value: &Expr, lists: &mut Vec<TransformList>) -> Result<Expr, String> {
    let mut arm = |e: &Expr| list(e, lists).map(Box::new);
    Ok(match crate::values::style_input(value) {
        Expr::Str(text, span) => {
            let css = css(text)?;
            lists.push(TransformList::parse(&css).expect("a checked list"));
            Expr::Str(css, *span)
        }
        Expr::None(span) => Expr::None(*span),
        Expr::Ternary(cond, yes, no, span) => {
            Expr::Ternary(cond.clone(), arm(yes)?, arm(no)?, *span)
        }
        Expr::Match {
            subject,
            var,
            some,
            none,
            span,
        } => Expr::Match {
            subject: subject.clone(),
            var: var.clone(),
            some: arm(some)?,
            none: arm(none)?,
            span: *span,
        },
        Expr::Let {
            name,
            value,
            body,
            span,
        } => Expr::Let {
            name: name.clone(),
            value: value.clone(),
            body: arm(body)?,
            span: *span,
        },
        _ => return Err(UNREADABLE.into()),
    })
}

const UNREADABLE: &str = "the value is a string the compiler cannot read; choose between literals, or bind `translate`, `rotate` or `scale` instead";

const CALCULATED: &str = "a keyframe moves a box by lengths in `px` and percentages. Use a percentage of the box, or bind a state";

/// A keyframe's value for `name`, and why it is refused: a `transform` is read
/// as a box's list, and any other property's value is left as it is.
pub(crate) fn keyframe(name: &str, value: String) -> (String, Option<String>) {
    let calculates = |text: &str| Offset::read(text).is_some();
    let calculated = match name {
        "translate" => calculates(&value),
        "transform" => {
            let mut any = false;
            let _ = each(&value, |_, text| {
                any |= arguments(text).into_iter().any(calculates);
                Ok(())
            });
            any
        }
        _ => false,
    };
    if calculated {
        return (value, Some(CALCULATED.into()));
    }
    match (name == "transform").then(|| css(&value)) {
        Some(Ok(css)) => (css, None),
        Some(Err(why)) => (value, Some(why)),
        None => (value, None),
    }
}

/// A literal list in CSS's grammar, or the clause its refusal ends with.
pub(crate) fn css(text: &str) -> Result<String, String> {
    let mut out = String::new();
    let mut count = 0;
    each(text, |name, text| {
        count += 1;
        let args = arguments(text);
        let lower = name.to_ascii_lowercase();
        let (takes, valid): (_, fn(&str) -> bool) = match lower.as_str() {
            "skew" => ("one or two angles", is_angle),
            "skewx" | "skewy" => ("one angle", is_angle),
            "matrix" => ("six numbers", is_number),
            // The rows' reader checks the count and the factors.
            _ => match function(name, text, Span::default())?.0 {
                0 => ("lengths in `px`. For a percentage, a viewport length or a calculation, put the `translate` property before the list, as `translate=\"50% 0\"`", is_length),
                1 => ("one angle", is_angle),
                _ => ("numbers or percentages", |_| true),
            },
        };
        let counted = match lower.as_str() {
            "skewx" | "skewy" => args.len() == 1,
            "skew" => matches!(args.len(), 1 | 2),
            "matrix" => args.len() == 6,
            _ => true,
        };
        if !counted || !args.iter().all(|a| valid(a)) {
            return Err(format!(
                "`{name}({text})` is invalid. `{name}(…)` takes {takes}"
            ));
        }
        let args = args.iter().map(|a| match a.strip_suffix('%') {
            Some(_) => exact_num::Shortest(factor(a).expect("a checked factor")).to_string(),
            None => (*a).to_owned(),
        });
        let args = args.collect::<Vec<_>>().join(", ");
        let name = if lower == "rotatez" { "rotate" } else { name };
        let gap = if out.is_empty() { "" } else { " " };
        write!(out, "{gap}{name}({args})").expect("write to a string");
        Ok(())
    })?;
    if count > MAX {
        return Err(format!(
            "the list has {count} functions, and a box takes at most {MAX}"
        ));
    }
    let list = if out.is_empty() {
        Some(TransformList::default())
    } else {
        TransformList::parse(&out)
    };
    match list {
        Some(list) if list.is_finite() => Ok(list.css()),
        _ => Err(format!("`{text}` has a number out of range")),
    }
}

fn is_number(text: &str) -> bool {
    exact_num::css_f64(text).is_some()
}

/// A length or an angle has a unit, except zero.
fn has_unit(text: &str, units: &[&str]) -> bool {
    let text = text.to_ascii_lowercase();
    exact_num::css_f64(&text) == Some(0.0)
        || units
            .iter()
            .any(|u| text.strip_suffix(u).is_some_and(is_number))
}

fn is_length(text: &str) -> bool {
    has_unit(text, &["px"])
}

fn is_angle(text: &str) -> bool {
    has_unit(text, &["deg", "grad", "rad", "turn"])
}

/// The value's three rows, `none` for one its literal does not set. A
/// choice between literals is the same choice per row, with `none` on a
/// side that lacks it, as a class choice's rows are (`class::rows`); a
/// string the compiler cannot read, or a list that is not the rows, is an
/// error.
fn split(value: &Expr) -> Result<[Expr; 3], String> {
    match crate::values::style_input(value) {
        Expr::Str(text, span) => literal(text, *span),
        Expr::None(span) => Ok([Expr::None(*span), Expr::None(*span), Expr::None(*span)]),
        Expr::Ternary(cond, yes, no, span) => {
            Ok(choices(split(yes)?, split(no)?, *span, |a, b| {
                Expr::Ternary(cond.clone(), a, b, *span)
            }))
        }
        Expr::Match {
            subject,
            var,
            some,
            none,
            span,
        } => Ok(choices(split(some)?, split(none)?, *span, |some, none| {
            Expr::Match {
                subject: subject.clone(),
                var: var.clone(),
                some,
                none,
                span: *span,
            }
        })),
        Expr::Let {
            name,
            value,
            body,
            span,
        } => Ok(split(body)?.map(|row| match row {
            Expr::None(_) => row,
            body => Expr::Let {
                name: name.clone(),
                value: value.clone(),
                body: Box::new(body),
                span: *span,
            },
        })),
        _ => Err(UNREADABLE.into()),
    }
}

/// Rotation pairs the angle and axis in one string choice (LLP 1172.012).
/// CSS `none` clears both without establishing a stacking context. Omit
/// the pair entirely when neither arm rotates.
fn choices(
    left: [Expr; 3],
    right: [Expr; 3],
    span: Span,
    build: impl Fn(Box<Expr>, Box<Expr>) -> Expr,
) -> [Expr; 3] {
    let mut pairs = left.into_iter().zip(right);
    ROWS.map(|row| {
        let (a, b) = pairs.next().unwrap();
        let arm = |e| {
            Box::new(match e {
                Expr::None(at) if row == "rotate" => Expr::Str("none".into(), at),
                _ => e,
            })
        };
        match (&a, &b) {
            (Expr::None(_), Expr::None(_)) => Expr::None(span),
            (Expr::Str(x, _), Expr::Str(y, _)) if x == y => a,
            (Expr::Number(x, _), Expr::Number(y, _)) if x == y => a,
            _ => build(arm(a), arm(b)),
        }
    })
}

/// A literal's rows: `none` sets none; otherwise each function is its row,
/// in the rows' order, once.
fn literal(text: &str, span: Span) -> Result<[Expr; 3], String> {
    let mut rows = [Expr::None(span), Expr::None(span), Expr::None(span)];
    let mut last: Option<usize> = None;
    each(text, |name, text| {
        let (index, value) = function(name, text, span)?;
        if last.is_some_and(|l| l >= index) {
            return Err(String::new());
        }
        last = Some(index);
        rows[index] = value;
        Ok(())
    })?;
    Ok(rows)
}

/// Visit each function of a list as its name and the text of its arguments.
fn each(text: &str, mut visit: impl FnMut(&str, &str) -> Result<(), String>) -> Result<(), String> {
    let mut rest = text.trim();
    if rest.eq_ignore_ascii_case("none") {
        return Ok(());
    }
    while !rest.is_empty() {
        let Some(open) = rest.find('(') else {
            return Err(format!("`{rest}` is not a transform function"));
        };
        let name = &rest[..open];
        let mut depth = 0i32;
        let close = rest[open..].find(|c| {
            depth += i32::from(c == '(') - i32::from(c == ')');
            depth == 0
        });
        let Some(close) = close.map(|c| c + open) else {
            return Err(format!("`{}(` has no closing parenthesis", name));
        };
        visit(name, &rest[open + 1..close])?;
        rest = rest[close + 1..].trim_start();
    }
    Ok(())
}

/// A function's arguments. Commas separate them, and an empty one or one that
/// holds white space leaves none: `translateX(10px 5px)` would move the box
/// on both axes if it reached the row, which separates values with spaces. A calculation keeps
/// its own commas and white space.
fn arguments(text: &str) -> Vec<&str> {
    let mut depth = 0i32;
    let outside = move |c: char| {
        depth += i32::from(c == '(') - i32::from(c == ')');
        depth == 0
    };
    let mut separates = outside;
    let args = text.split(|c| separates(c) && c == ',');
    let args: Vec<_> = args.map(str::trim_ascii).collect();
    let single = |s: &&str| {
        let mut outside = outside;
        !s.is_empty() && !s.contains(|c: char| outside(c) && c.is_whitespace())
    };
    if args.iter().all(single) {
        args
    } else {
        Vec::new()
    }
}

/// A scale factor: a number, or a percentage of one.
fn factor(a: &str) -> Result<f64, String> {
    let (n, k) = match a.strip_suffix('%') {
        Some(n) => (n, 0.01),
        None => (a, 1.0),
    };
    exact_num::css_f64(n)
        .map(|n| n * k)
        .ok_or_else(|| format!("`scale({a})` is not a number"))
}

/// The `scale` row's value: a number when one factor sets both axes.
fn factors(x: f64, y: f64, span: Span) -> Expr {
    if x == y {
        Expr::Number(x, span)
    } else {
        Expr::Str(format!("{x} {y}"), span)
    }
}

/// A function as its row's index and value. The row's own parser reads a
/// length or an angle when the row lowers. Factors are read here, since a
/// function separates them with a comma and the `scale` row with a space.
fn function(name: &str, text: &str, span: Span) -> Result<(usize, Expr), String> {
    let args = arguments(text);
    let takes =
        |expected: &str| format!("`{name}({text})` is invalid. `{name}(…)` takes {expected}");
    let lower = name.to_ascii_lowercase();
    Ok(match (lower.as_str(), &args[..]) {
        ("translate", [x]) => (0, Expr::Str((*x).into(), span)),
        ("translate", [x, y]) => (0, Expr::Str(format!("{x} {y}"), span)),
        ("translatex", [x]) => (0, Expr::Str((*x).into(), span)),
        ("translatey", [y]) => (0, Expr::Str(format!("0 {y}"), span)),
        ("translate", _) => {
            return Err(takes(
                "one or two lengths or percentages, with a comma between arguments",
            ));
        }
        ("translatex" | "translatey", _) => return Err(takes("one length or percentage")),
        ("rotate" | "rotatez", [a]) => (1, Expr::Str((*a).into(), span)),
        ("rotate" | "rotatez", _) => return Err(takes("one angle")),
        ("scale", [n]) => (2, factors(factor(n)?, factor(n)?, span)),
        ("scale", [x, y]) => (2, factors(factor(x)?, factor(y)?, span)),
        ("scalex", [x]) => (2, factors(factor(x)?, 1.0, span)),
        ("scaley", [y]) => (2, factors(1.0, factor(y)?, span)),
        ("scale", _) => {
            return Err(takes("one or two factors, with a comma between arguments"));
        }
        ("scalex" | "scaley", _) => return Err(takes("one factor")),
        ("matrix" | "matrix3d" | "skew" | "skewx" | "skewy", _) => {
            return Err(format!("`{name}(…)` has no individual property"));
        }
        (
            "translatez" | "translate3d" | "scalez" | "scale3d" | "rotatex" | "rotatey"
            | "rotate3d" | "perspective",
            _,
        ) => {
            return Err(format!("`{name}(…)` is a 3D function"));
        }
        _ => return Err(format!("`{name}(…)` is not a transform function")),
    })
}
