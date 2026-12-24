//! A keyframe's value through palette functions (LLP 1062 D9).
//!
//! A keyframe is constant (LLP 1055 D5), and a palette is written once: a
//! keyframe value may call a function of literal arguments
//! (`color=accent()`, `color=tone("strong", 0.4)`), which folds here to the
//! literal the plan's `@keyframes` rule carries.

use contract_syntax::{Expr, FnDecl, TemplatePart};
use exact_plan::strings::MAX_STRING;
use std::rc::Rc;

/// A keyframe's value as literal text (a number as CSS writes it), folded
/// through calls to functions of literal arguments; `None` when anything
/// along the way is not known when the app compiles. Boolean operands are
/// folded eagerly, and only the visit and depth limits apply.
pub(crate) fn constant(e: &Expr, fns: &[FnDecl]) -> Option<String> {
    let mut remaining = Budget::new();
    Some(
        text(fold::<false>(
            e,
            &|name| fns.iter().find(|f| f.name == name).map(|f| (f, &f.body)),
            &mut Vec::new(),
            0,
            &mut remaining,
        )?)
        .into_string(),
    )
}

/// Why `value` cannot be written into a keyframe's CSS, when a `;`, `{` or `}`
/// in it would end the declaration and start another.
pub(crate) fn separator(value: &str) -> Option<String> {
    let c = value.chars().find(|c| matches!(c, ';' | '{' | '}'))?;
    Some(format!(
        "an attribute holds one value, with no `{c}`; write each property as its own attribute"
    ))
}

/// Fold a constant template expression (`${1}px`, etc.) through known functions.
/// Returns `None` if `e` is not a template or depends on runtime values.
pub(crate) fn constant_template<'a>(
    e: &'a Expr,
    fns: &impl Fn(&str) -> Option<(&'a FnDecl, &'a Expr)>,
) -> Option<String> {
    if !matches!(e, Expr::Template(..)) {
        return None;
    }
    let mut remaining = Budget::new();
    Some(text(fold::<false>(e, fns, &mut Vec::new(), 0, &mut remaining)?).into_string())
}

/// Fold a computed style string within the condition evaluator's work and byte limits.
/// Leave numbers, literals and runtime expressions to the ordinary style checks.
pub(crate) fn computed_string<'a>(
    e: &'a Expr,
    fns: &impl Fn(&str) -> Option<(&'a FnDecl, &'a Expr)>,
) -> Option<String> {
    if !matches!(e, Expr::Template(..) | Expr::Call(..) | Expr::Binary(..)) {
        return None;
    }
    match fold::<true>(e, fns, &mut Vec::new(), 0, &mut Budget::new())? {
        Constant::Str(s) => Some(s.into_string()),
        _ => None,
    }
}

/// A condition known at build, through the compiler's constant folder.
pub(crate) fn condition<'a>(
    e: &'a Expr,
    fns: &impl Fn(&str) -> Option<(&'a FnDecl, &'a Expr)>,
    #[cfg(test)] calls: &mut usize,
) -> Result<Option<bool>, Limit> {
    #[cfg(test)]
    {
        *calls += 1;
    }
    let mut remaining = Budget::new();
    let folded = fold::<true>(e, fns, &mut Vec::new(), 0, &mut remaining);
    match (remaining.exhausted, folded) {
        (Some(limit), _) => Err(limit),
        (None, Some(Constant::Bool(value))) => Ok(Some(value)),
        (None, _) => Ok(None),
    }
}

/// A value a keyframe knows when the app compiles.
#[derive(Debug, Clone, PartialEq)]
enum Constant<'a> {
    Str(FoldString<'a>),
    Number(f64),
    Bool(bool),
}

/// Bound depth: a palette function may call another, not recurse forever.
const FOLD_DEPTH: usize = 16;

/// Bound total expression visits too: a shallow function tree can fan out
/// exponentially. Every branch and call spends from the same value's budget.
const FOLD_STEPS: usize = 4096;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Limit {
    Visits,
    Depth,
    Bytes,
}
impl Limit {
    pub(crate) fn diagnostic(self, span: contract_syntax::Span) -> String {
        let spent = match self {
            Self::Visits => "visits",
            Self::Depth => "depth",
            Self::Bytes => "bytes",
        };
        format!(
            "condition at {}:{} exceeded the SVG fold budget (spent {spent}; limits: {FOLD_STEPS} visits, {FOLD_DEPTH} active function bodies, {MAX_STRING} bytes per string result)",
            span.line, span.col
        )
    }
}

struct Budget {
    steps: usize,
    exhausted: Option<Limit>,
    #[cfg(test)]
    constructed: usize,
    #[cfg(test)]
    skip_string_limit: bool,
}
impl Budget {
    fn new() -> Self {
        Self {
            steps: FOLD_STEPS,
            exhausted: None,
            #[cfg(test)]
            constructed: 0,
            #[cfg(test)]
            skip_string_limit: false,
        }
    }

    fn visit(&mut self, count: usize) -> Option<()> {
        let Some(steps) = self.steps.checked_sub(count) else {
            return self.decline(Limit::Visits);
        };
        self.steps = steps;
        Some(())
    }

    fn check_string<const SVG: bool>(&mut self, len: usize) -> Option<()> {
        #[cfg(test)]
        if self.skip_string_limit {
            return Some(());
        }
        if SVG && len > MAX_STRING {
            return self.decline(Limit::Bytes);
        }
        Some(())
    }

    fn constructed(&mut self, _bytes: usize) {
        #[cfg(test)]
        {
            self.constructed += _bytes;
        }
    }

    fn decline<T>(&mut self, limit: Limit) -> Option<T> {
        self.exhausted = Some(limit);
        None
    }
}

#[derive(Debug, Clone)]
enum FoldString<'a> {
    Borrowed(&'a str),
    Built(Rc<String>),
    // Lowering pools a template made solely of literals as one string.
    LiteralTemplate(&'a [TemplatePart], usize),
}

impl<'a> FoldString<'a> {
    fn contiguous(&self) -> Option<&str> {
        match self {
            Self::Borrowed(text) => Some(text),
            Self::Built(text) => Some(text),
            Self::LiteralTemplate(..) => None,
        }
    }

    fn len(&self) -> usize {
        match self {
            Self::LiteralTemplate(_, len) => *len,
            _ => self.contiguous().unwrap().len(),
        }
    }

    fn parts(&self) -> impl Iterator<Item = &str> {
        let template = match self {
            Self::LiteralTemplate(parts, _) => *parts,
            _ => &[],
        };
        self.contiguous().into_iter().chain(
            template
                .iter()
                .map(|part| literal_part(part).expect("literal template")),
        )
    }

    fn append_to(&self, out: &mut String) {
        for part in self.parts() {
            out.push_str(part);
        }
    }

    fn into_string(self) -> String {
        match self {
            Self::Built(text) => Rc::unwrap_or_clone(text),
            _ => self.parts().collect(),
        }
    }
}

impl PartialEq for FoldString<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.len() == other.len()
            && match (self.contiguous(), other.contiguous()) {
                (Some(a), Some(b)) => a == b,
                _ => self
                    .parts()
                    .flat_map(str::bytes)
                    .eq(other.parts().flat_map(str::bytes)),
            }
    }
}

fn literal_part(part: &TemplatePart) -> Option<&str> {
    match part {
        TemplatePart::Text(text) | TemplatePart::Expr(Expr::Str(text, _)) => Some(text),
        _ => None,
    }
}

/// A keyframe's value as written, through calls to functions of literal
/// arguments (`color=accent()`, `color=tone("strong", 0.4)`, where each `fn`
/// is a palette of `light-dark()` strings, conditions and templates): a
/// palette is written once, and a keyframe is still known when the app
/// compiles. `None` when anything along the way is not.
fn fold<'a, const SVG: bool>(
    e: &'a Expr,
    fns: &impl Fn(&str) -> Option<(&'a FnDecl, &'a Expr)>,
    env: &mut Vec<(&'a str, Constant<'a>)>,
    depth: usize,
    remaining: &mut Budget,
) -> Option<Constant<'a>> {
    use contract_syntax::{BinOp, UnOp};
    remaining.visit(1)?;
    macro_rules! at {
        ($e:expr) => {
            fold::<SVG>($e, fns, env, depth, remaining)
        };
    }
    Some(match e {
        Expr::Str(s, _) => Constant::Str(FoldString::Borrowed(s)),
        Expr::Number(n, _) => Constant::Number(*n),
        Expr::Bool(b, _) => Constant::Bool(*b),
        Expr::Ident(name, _) => env.iter().rev().find(|(n, _)| *n == name)?.1.clone(),
        Expr::Template(parts, _) => {
            // Between interpolations there is at most one text part.
            if SVG && parts.len() / 2 > remaining.steps {
                return remaining.decline(Limit::Visits);
            }
            let mut visits = 0;
            let literal_len = SVG
                .then(|| {
                    parts.iter().try_fold(0usize, |len, part| {
                        visits += usize::from(matches!(part, TemplatePart::Expr(_)));
                        Some(len + literal_part(part)?.len())
                    })
                })
                .flatten();
            if let Some(len) = literal_len {
                remaining.visit(visits)?;
                return Some(Constant::Str(FoldString::LiteralTemplate(parts, len)));
            }
            let mut read = |part: &'a TemplatePart, remaining: &mut Budget| match part {
                TemplatePart::Text(t) => Some(FoldString::Borrowed(t)),
                TemplatePart::Expr(x) => {
                    let value = fold::<SVG>(x, fns, env, depth, remaining)?;
                    let is_number = matches!(value, Constant::Number(_));
                    let value = text(value);
                    if is_number {
                        remaining.constructed(value.len());
                    }
                    Some(value)
                }
            };
            let mut parts = parts.iter();
            let Some(first) = parts.next() else {
                return Some(Constant::Str(FoldString::Borrowed("")));
            };
            let first = read(first, remaining)?;
            let Some(second) = parts.next() else {
                return Some(Constant::Str(first));
            };
            let second = read(second, remaining)?;
            let len = first.len() + second.len();
            remaining.check_string::<SVG>(len)?;
            let mut out = String::with_capacity(len);
            first.append_to(&mut out);
            second.append_to(&mut out);
            remaining.constructed(len);
            for part in parts {
                let value = read(part, remaining)?;
                remaining.check_string::<SVG>(out.len() + value.len())?;
                value.append_to(&mut out);
                remaining.constructed(value.len());
            }
            Constant::Str(FoldString::Built(Rc::new(out)))
        }
        Expr::Ternary(c, yes, no, _) => match at!(c)? {
            Constant::Bool(true) => at!(yes)?,
            Constant::Bool(false) => at!(no)?,
            _ => return None,
        },
        Expr::Let {
            name, value, body, ..
        } => {
            let value = at!(value)?;
            env.push((name, value));
            let result = at!(body);
            env.pop();
            result?
        }
        Expr::Unary(op, x, _) => match (op, at!(x)?) {
            (UnOp::Neg, Constant::Number(n)) => Constant::Number(-n),
            (UnOp::Not, Constant::Bool(b)) => Constant::Bool(!b),
            _ => return None,
        },
        Expr::Binary(op, a, b, _) => {
            let a = at!(a)?;
            // The runtime does not evaluate a short-circuited operand.
            if SVG {
                match (op, &a) {
                    (BinOp::And, Constant::Bool(false)) => return Some(Constant::Bool(false)),
                    (BinOp::Or, Constant::Bool(true)) => return Some(Constant::Bool(true)),
                    _ => {}
                }
            }
            let b = at!(b)?;
            match (op, a, b) {
                (BinOp::Add, Constant::Str(a), Constant::Str(b)) => {
                    let len = a.len() + b.len();
                    remaining.check_string::<SVG>(len)?;
                    let mut out = String::with_capacity(len);
                    a.append_to(&mut out);
                    b.append_to(&mut out);
                    remaining.constructed(len);
                    Constant::Str(FoldString::Built(Rc::new(out)))
                }
                (BinOp::Eq, a, b) => Constant::Bool(a == b),
                (BinOp::Ne, a, b) => Constant::Bool(a != b),
                (BinOp::And, Constant::Bool(a), Constant::Bool(b)) => Constant::Bool(a && b),
                (BinOp::Or, Constant::Bool(a), Constant::Bool(b)) => Constant::Bool(a || b),
                (op, Constant::Number(a), Constant::Number(b)) => match op {
                    BinOp::Add => Constant::Number(a + b),
                    BinOp::Sub => Constant::Number(a - b),
                    BinOp::Mul => Constant::Number(a * b),
                    BinOp::Div => Constant::Number(a / b),
                    BinOp::Rem => Constant::Number(a % b),
                    BinOp::Lt => Constant::Bool(a < b),
                    BinOp::Le => Constant::Bool(a <= b),
                    BinOp::Gt => Constant::Bool(a > b),
                    BinOp::Ge => Constant::Bool(a >= b),
                    _ => return None,
                },
                _ => return None,
            }
        }
        Expr::Call(name, args, _) => {
            if depth == FOLD_DEPTH {
                return remaining.decline(Limit::Depth);
            }
            let (f, body) = fns(name)?;
            if f.params.len() != args.len() {
                return None;
            }
            let mut bound = f
                .params
                .iter()
                .zip(args)
                .map(|(p, a)| Some((p.name.as_str(), at!(a)?)))
                .collect::<Option<Vec<_>>>()?;
            fold::<SVG>(body, fns, &mut bound, depth + 1, remaining)?
        }
        _ => return None,
    })
}

/// A constant as a template writes it: the runner's `toString`, including
/// JavaScript's decimal/exponent boundaries and unsigned zero.
fn text(c: Constant<'_>) -> FoldString<'_> {
    match c {
        Constant::Str(s) => s,
        Constant::Bool(true) => FoldString::Borrowed("true"),
        Constant::Bool(false) => FoldString::Borrowed("false"),
        Constant::Number(n) => FoldString::Built(Rc::new(exact_num::js(n))),
    }
}

/// A colour keyframe with the app's design tokens (LLP 1121 D3) replaced by
/// the colours they stand for, as a row reads them: each whole component of
/// the value (a colour, or a shadow's part, split at the top level) that is a
/// token's name, a role's spelling, or an expression over tokens the build
/// folded (`light-dark(chip, #fff)`, a synthetic token named by its text)
/// is that entry's folded colour, a `light-dark()` pair whole, so the frames
/// follow the scheme. A word inside a function (`rgb(0, 0, 0)`) is no
/// token. `Err` names one that varies by an app axis, which a keyframe
/// folded once cannot follow.
pub(crate) fn tokens(value: &str, theme: &[crate::theme::ThemeEntry]) -> Result<String, String> {
    let mut out = String::with_capacity(value.len());
    let take = |part: &str, out: &mut String| -> Result<(), String> {
        match theme
            .iter()
            .find(|e| !part.is_empty() && (e.name == part || e.role.as_deref() == Some(part)))
        {
            Some(e) if !e.slices.is_empty() => Err(format!(
                "`{part}` varies by an app axis, and a keyframe is folded once"
            )),
            Some(e) => {
                out.push_str(&e.value);
                Ok(())
            }
            None => {
                out.push_str(part);
                Ok(())
            }
        }
    };
    let (mut depth, mut start) = (0usize, 0usize);
    for (i, c) in value.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            c if depth == 0 && (c.is_whitespace() || c == ',') => {
                take(&value[start..i], &mut out)?;
                out.push(c);
                start = i + c.len_utf8();
            }
            _ => {}
        }
    }
    take(&value[start..], &mut out)?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_palette_calls_have_a_total_work_bound() {
        let mut source = String::from("fn f0() -> number = 1\n");
        for n in 1..=12 {
            let p = n - 1;
            source.push_str(&format!("fn f{n}() -> number = f{p}() + f{p}() + f{p}()\n"));
        }
        let file = contract_syntax::parse(&source).unwrap();
        assert_eq!(constant(&file.fns[12].body, &file.fns), None);
        assert_eq!(constant(&file.fns[1].body, &file.fns), Some("3".into()));
    }
    #[test]
    fn constructed_string_bytes_refuse_an_unbounded_folder_seed() {
        for doubles in [16, 27] {
            let expression = (0..doubles).fold("\"x\"".to_owned(), |s, _| format!("double({s})"));
            let source = format!(
                "fn double(x: string) -> string = x + x\nfn condition() -> bool = {expression} == \"\"\n"
            );
            let file = contract_syntax::parse(&source).unwrap();
            let lookup = |name: &str| {
                file.fns
                    .iter()
                    .find(|f| f.name == name)
                    .map(|f| (f, &f.body))
            };
            let expression = &file.fns[1].body;
            let expected = 2 * ((1usize << doubles).min(MAX_STRING) - 1);
            let accepted = |budget: &Budget, value: Option<Constant<'_>>| {
                budget.constructed == expected
                    && budget.constructed <= (FOLD_STEPS - budget.steps) * MAX_STRING
                    && if doubles == 16 {
                        value == Some(Constant::Bool(false))
                    } else {
                        value.is_none() && budget.exhausted == Some(Limit::Bytes)
                    }
            };
            for seed in [false, true] {
                let mut budget = Budget {
                    skip_string_limit: seed,
                    ..Budget::new()
                };
                let start = std::time::Instant::now();
                let value = fold::<true>(expression, &lookup, &mut Vec::new(), 0, &mut budget);
                let passes = accepted(&budget, value);
                eprintln!(
                    "double^{doubles} seed={seed} visits={} constructed={} expected={expected} accepted={passes} ms={:.3}",
                    FOLD_STEPS - budget.steps, budget.constructed, start.elapsed().as_secs_f64() * 1000.
                );
                assert_eq!(passes, !seed || doubles == 16);
                if seed && doubles == 27 {
                    assert_eq!(budget.constructed, (1 << 28) - 2);
                }
            }
        }
    }

    #[test]
    fn short_circuit_acceptance_refuses_the_eager_operand_seed() {
        let file =
            contract_syntax::parse("fn selected() -> bool = false && (\"a\" < \"b\")\n").unwrap();
        let expr = &file.fns[0].body;
        let lookup = |_: &str| None;
        let accepted = |value| value == Ok(Some(false));
        assert!(accepted(condition(expr, &lookup, &mut 0)));
        let Expr::Binary(_, _, right, _) = expr else {
            panic!("binary seed")
        };
        let eager = condition(right, &lookup, &mut 0).and_then(|value| match value {
            Some(_) => condition(expr, &lookup, &mut 0),
            None => Ok(None),
        });
        assert!(
            !accepted(eager),
            "eager evaluation reaches unsupported string ordering"
        );
    }
}

#[cfg(test)]
#[path = "../tests/support/constant_compatibility.rs"]
mod constant_compatibility;
