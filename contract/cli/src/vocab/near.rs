//! The entries `contract vocab` suggests for a name it does not know.

use super::{concepts, recipes};

/// The recipes, patterns and concepts whose name is one edit from the name or
/// has it as a word (`random`, `shuffle`: `random-and-shuffle`; `dates`: the
/// concept `date`); a concept is also found by the names it answers to.
pub(super) fn named_like(name: &str) -> Vec<String> {
    let q = name.to_lowercase();
    let like = |candidate: &str| {
        let whole = candidate.to_lowercase();
        one_edit(&whole, &q)
            || (q.len() >= 5 && whole.contains(&q))
            || whole.split(['-', ':']).any(|w| {
                !matches!(w, "and" | "that" | "the")
                    && (w == q
                        || (q.len() >= 5 && one_edit(w, &q))
                        || (q.len() >= 4 && w.starts_with(&q))
                        || (w.len() >= 4 && q.len() <= w.len() + 2 && q.starts_with(w)))
            })
    };
    let recipes = recipes::RECIPES.iter().map(|(r, _)| (*r, "a recipe"));
    let patterns = recipes::PATTERNS.iter().map(|(p, _)| (*p, "a pattern"));
    let concepts = concepts::concepts()
        .into_iter()
        .filter(|c| like(c.name) || c.names.iter().any(|n| like(n)))
        .map(|c| (c.name, "a concept"));
    let mut found: Vec<(&str, &str)> = Vec::new();
    for (name, kind) in recipes
        .chain(patterns)
        .filter(|(n, _)| like(n))
        .chain(concepts)
    {
        // `tabs` is a recipe and a pattern, and one lookup prints both.
        if !found.iter().any(|(n, _)| *n == name) && found.len() < 4 {
            found.push((name, kind));
        }
    }
    found
        .into_iter()
        .map(|(name, kind)| format!("`contract vocab {name}` ({kind})"))
        .collect()
}

/// Whether two names differ by one insertion, deletion, substitution or
/// swap of neighbours, or by case alone.
pub(super) fn one_edit(a: &str, b: &str) -> bool {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    if a == b {
        return false;
    }
    if a.len() == b.len() && a.iter().zip(&b).all(|(x, y)| x.eq_ignore_ascii_case(y)) {
        return true;
    }
    let prefix = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let (ra, rb) = (&a[prefix..], &b[prefix..]);
    match ra.len() as isize - rb.len() as isize {
        0 => {
            ra[1..] == rb[1..]
                || (ra.len() >= 2 && ra[0] == rb[1] && ra[1] == rb[0] && ra[2..] == rb[2..])
        }
        1 => ra[1..] == *rb,
        -1 => *ra == rb[1..],
        _ => false,
    }
}
