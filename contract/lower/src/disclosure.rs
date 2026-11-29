//! @ref LLP 1084.000 D1, D5 — a row's disclosure: the literal forward
//! chevron a list's row owns. It is found here once, on the expanded view, and
//! the element's lowering gives it the mark (the `rowDisclosure` prop,
//! `semantic` or `always`), which the hosts are to read in place of the
//! glyph's name to show or hide it by their own platform's convention for the
//! list it is in.
//!
//! A row is a child of a `list`, or a row in a `section`'s body, drawn as a
//! card or not; a section's `header` and `footer` are not rows. The walk goes
//! from each row's root through its boxes and its `if`, `match` and `for`
//! branches. A root that is itself a press (a `link`, a `button`) is the row's
//! press, whatever its face, a chevron alone included; below a root that is
//! none, the first press on the way is the row's when it carries the row (its
//! push, a `link` beside a row's star button). The walk stops at a first press
//! that does not carry it (a Next button, an expander, a labelled More beside
//! the row's title), at a press inside the row's press, which the runner gives
//! its own press (`Runner::split_row_owner`), at an image with a press of its
//! own, at text, whose images are inline in it, at a presentation, and at a
//! nested list, whose rows are walked on their own. A press carries the row
//! when it holds one of the row's texts and every other one that can show
//! beside it, and no repetition inside the row repeats it; a text in the other
//! arm of a choice on the press's way cannot show beside it. The row's texts are its text
//! elements (`text`, `p`, `time`, `strong`, `em`) outside its presentations
//! and its nested lists. Every eligible image a row holds is a mark, with its
//! own mode. A chevron spelled by a template, or by a name an icon the app
//! declares resolves to, is artwork.

use crate::error::LowerError;
use crate::swipe_rows::swipe_name;
use contract_checking::{Checking, Site, Visit};
use contract_syntax::{Attr, Expr, Span};
use contract_types::Checked;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};

/// The attribute an author writes on a mark.
const AUTHORED: &str = "disclosure";

thread_local! {
    /// The view's marks, by their element's span and instance, and each one's mode.
    static MARKS: RefCell<HashMap<(Span, u32), &'static str>> = RefCell::new(HashMap::new());
}

/// Forget the last view's marks, before lowering can stop short of finding this view's.
pub(crate) fn forget() {
    MARKS.with_borrow_mut(HashMap::clear);
}

/// Where the walk stands.
#[derive(Clone)]
enum Place<'a> {
    /// Outside every row.
    Outside,
    /// A list's children: its rows, or its sections.
    Rows,
    /// A section's children: its rows, its header and its footer.
    SectionRows,
    /// Inside the row whose root this is; true below the press that is the row's.
    Row(Visit<'a>, bool),
    /// Inside a swipe row, until the content its `swipeContent` names.
    Swipe(Expr),
}

/// Each element's swipe names by its site: the content its `swipeContent` names, and its own `id`.
type Names = BTreeMap<Site, (Option<Expr>, Option<Expr>)>;

/// What the walk saw of one identity, an element's span and instance, which an
/// expansion can place more than once (a slot's one fill, placed twice).
#[derive(Default)]
struct Seen {
    tag: String,
    /// It stood as a row's chevron.
    marked: bool,
    /// It stood as a chevron that is no row's.
    artwork: bool,
    /// Its author's `disclosure`.
    authored: Option<Attr>,
}

/// Find each row's chevrons in `checked`'s expanded view, and refuse a
/// `disclosure` that is not on one, or whose value is not the literal string
/// `"always"`. Each identity is settled first and refused at most once: one an
/// expansion shows both as a row's chevron and as artwork is artwork.
/// A swipe's names fold as `l` folds them.
pub(crate) fn find_row_disclosures(
    l: &crate::Lowerer<'_>,
    checked: &Checked<'_>,
) -> Vec<LowerError> {
    let checking = Checking::new(checked);
    let view = checking.expanded();
    // Each element's swipe names, its `swipeContent` and its `id`, folded in its own scope, a `for`'s binder in it
    let names: Names = view
        .scoped()
        .filter_map(|(v, scope)| {
            let (_, _, attrs) = v.element()?;
            let constants = l.constants(&scope);
            let constant = |e: &Expr, string_only| constants.template_constant(e, string_only);
            let last = |name| {
                let a = attrs.iter().rev().find(|a| a.name == name)?;
                Some(swipe_name(a, &constant))
            };
            let (content, id) = (last("swipeContent"), last("id"));
            (content.is_some() || id.is_some()).then_some((v.site(), (content, id)))
        })
        .collect();
    let mut seen: HashMap<(Span, u32), Seen> = HashMap::new();
    let walk = view
        .structure()
        .walk_regions_with(Place::Outside, |v, place| {
            let below = step(v, place, &names, &mut seen);
            [Some(below.clone()), Some(below)]
        });
    walk.for_each(drop);
    let mut errors = Vec::new();
    let mut marks = HashMap::new();
    let mut identities: Vec<_> = seen.into_iter().collect();
    identities
        .sort_by_key(|((span, instance), _)| (span.source_id, span.line, span.col, *instance));
    for (key, one) in identities {
        if one.marked && !one.artwork {
            marks.insert(
                key,
                one.authored
                    .as_ref()
                    .map_or("semantic", |a| mode(a, &mut errors)),
            );
        } else if let Some(a) = &one.authored {
            errors.push(LowerError {
                id: "lower-disclosure-placement",
                message: format!(
                    "`disclosure` is on this `{}`, which is not a row's disclosure. Remove the attribute, or, if this row's chevron should show on every host, move it to the row's literal `image \"symbol:forward-chevron\"`.",
                    one.tag
                ),
                span: a.span,
            });
        }
    }
    MARKS.set(marks);
    errors
}

/// Where the walk stands below `v`, reached from `place`, noting in `seen`
/// each chevron and each author's `disclosure` it passes.
fn step<'a>(
    v: Visit<'a>,
    place: &Place<'a>,
    names: &Names,
    seen: &mut HashMap<(Span, u32), Seen>,
) -> Place<'a> {
    let Some((tag, positional, attrs)) = v.element() else {
        return place.clone();
    };
    // Take no presentation's own image for a row's chevron: it is the presentation's
    let chevron = literal_chevron(tag, positional, attrs) && !presentation(tag, attrs);
    let swiped = names.get(&v.site());
    // A row's root starts the row, unless it is text, whose images are inline in it
    let row = || match crate::prose::text_container(tag) {
        true => Place::Outside,
        false => Place::Row(v, pressable(tag, attrs)),
    };
    let (marked, below) = match place {
        // A list's children are its rows wherever it stands, a swipe row's content included
        _ if tag == "list" && !presentation(tag, attrs) => (false, Place::Rows),
        Place::Outside => (false, Place::Outside),
        // A presentation is no row, a section or a swipe row's content that is one included
        Place::Rows | Place::SectionRows | Place::Swipe(_) if presentation(tag, attrs) => {
            (false, Place::Outside)
        }
        Place::Rows if tag == "section" => (false, Place::SectionRows),
        Place::SectionRows if tag == "header" || tag == "footer" => (false, Place::Outside),
        Place::Rows | Place::SectionRows => match swiped.and_then(|(content, _)| content.clone()) {
            Some(name) => (false, Place::Swipe(name)),
            None => (chevron, row()),
        },
        Place::Swipe(name) if swiped.and_then(|(_, id)| id.as_ref()) == Some(name) => {
            (chevron, row())
        }
        Place::Swipe(name) => (false, Place::Swipe(name.clone())),
        Place::Row(..) if chevron => (true, Place::Outside),
        Place::Row(..) if presentation(tag, attrs) || crate::prose::text_container(tag) => {
            (false, Place::Outside)
        }
        // A press inside the row's press owns its glyphs, as does a first press that does not carry the row
        Place::Row(root, pressed) if pressable(tag, attrs) => (
            false,
            match !pressed && carries(*root, v) {
                true => Place::Row(*root, true),
                false => Place::Outside,
            },
        ),
        Place::Row(..) => (false, place.clone()),
    };
    // A module's tag keeps its `disclosure`, its own prop (LLP 1024 D1)
    let authored = attrs
        .iter()
        .find(|a| a.name == AUTHORED)
        .filter(|_| !crate::native::is_module_tag(tag));
    if marked || chevron || authored.is_some() {
        let one = seen
            .entry((v.span(), v.instance().unwrap_or_default()))
            .or_default();
        one.tag = tag.to_owned();
        one.marked |= marked;
        one.artwork |= chevron && !marked;
        one.authored = one.authored.take().or_else(|| authored.cloned());
    }
    below
}

/// Whether `press`, the first press on the way down from the row's `root`,
/// carries the row: it holds one of the row's texts and every other one that
/// can show beside it, and no repetition inside the row repeats it. A text in
/// the other arm of a choice on the press's way cannot show beside it.
fn carries(root: Visit<'_>, press: Visit<'_>) -> bool {
    /// The way down from the row's root: each choice's arm taken, whether a
    /// repetition is crossed, and whether the press is.
    #[derive(Clone, Default)]
    struct Way {
        arms: Vec<(Site, usize)>,
        repeated: bool,
        inside: bool,
    }
    let target = press.site();
    let boundary = |n: Visit<'_>| {
        n.element()
            .is_some_and(|(tag, _, attrs)| tag == "list" || presentation(tag, attrs))
    };
    let walk = root.subtree().walk_regions_with(Way::default(), |n, way| {
        // A presentation and a nested list hold texts of their own
        if boundary(n) {
            return [None, None];
        }
        let mut way = way.clone();
        way.inside |= n.site() == target;
        way.repeated |= n.repetition().is_some();
        let arm = |i| {
            let mut way = way.clone();
            if n.is_choice() {
                way.arms.push((n.site(), i));
            }
            Some(way)
        };
        [arm(0), arm(1)]
    });
    let (mut texts, mut at) = (Vec::new(), None);
    for (n, way) in walk {
        if n.site() == target {
            at = Some((way.arms.clone(), way.repeated));
        }
        let text = n
            .element()
            .is_some_and(|(tag, _, _)| crate::prose::text_container(tag));
        if text && !boundary(n) {
            texts.push((way.inside || n.site() == target, way.arms));
        }
    }
    let Some((arms, false)) = at else {
        return false;
    };
    let apart = |other: &[(Site, usize)]| {
        other
            .iter()
            .any(|(s, i)| arms.iter().any(|(t, j)| s == t && i != j))
    };
    texts.iter().any(|(inside, _)| *inside)
        && texts.iter().all(|(inside, other)| *inside || apart(other))
}

/// A mark's mode: `always` where its author wrote `disclosure="always"`.
fn mode(written: &Attr, errors: &mut Vec<LowerError>) -> &'static str {
    match literal(&written.value) {
        Expr::Str(value, _) if value == "always" => return "always",
        Expr::Str(value, span) => errors.push(LowerError {
            id: "lower-disclosure-value",
            message: format!(
                "`disclosure=\"{value}\"` is not a value. Omit the attribute for the platform's behaviour, write `disclosure=\"always\"` to show the chevron on every host, or remove the image to show none."
            ),
            span: *span,
        }),
        other => errors.push(LowerError {
            id: "lower-disclosure-value",
            message: "`disclosure` takes the literal string `\"always\"`, not another value or one computed when the page runs. Write `disclosure=\"always\"`, or omit it for the platform's behaviour.".into(),
            span: other.span(),
        }),
    }
    "semantic"
}

/// The mode of the mark the element at `span` in `instance` is, if it is one.
pub(crate) fn row_disclosure(span: Span, instance: u32) -> Option<&'static str> {
    MARKS.with_borrow(|marks| marks.get(&(span, instance)).copied())
}

/// An element's attributes without its author's `disclosure`, which a mark
/// reads and `find_row_disclosures` refuses anywhere else; `None` where there
/// is none to take, or where the element is a module's tag, whose prop it is.
pub(crate) fn without_authored(tag: &str, attrs: &[Attr]) -> Option<Vec<Attr>> {
    (!crate::native::is_module_tag(tag) && attrs.iter().any(|a| a.name == AUTHORED)).then(|| {
        attrs
            .iter()
            .filter(|a| a.name != AUTHORED)
            .cloned()
            .collect()
    })
}

/// A mark's source, the portable role whatever spelling its author used (LLP 1035.004.000 D4).
pub(crate) fn marked_source(positional: &[Expr]) -> Vec<Expr> {
    let span = positional.first().map_or_else(Span::default, Expr::span);
    std::iter::once(Expr::Str("symbol:forward-chevron".into(), span))
        .chain(positional.iter().skip(1).cloned())
        .collect()
}

/// A popover, menu or dialog, by its tag, its `popover` attribute or its
/// literal `role`, or a field.
fn presentation(tag: &str, attrs: &[Attr]) -> bool {
    matches!(tag, "popover" | "menu" | "dialog" | "select" | "input")
        || attrs.iter().any(|a| {
            a.name == "popover"
                || a.name == "role"
                    && matches!(literal(&a.value), Expr::Str(role, _) if matches!(role.as_str(), "menu" | "dialog" | "alertdialog"))
        })
}

fn pressable(tag: &str, attrs: &[Attr]) -> bool {
    matches!(tag, "button" | "link") || attrs.iter().any(|a| a.name == "press" || a.name == "href")
}

/// Whether an element is an image of a literal forward chevron, in any of its
/// spellings (LLP 1035.004), that no icon the app declares resolves and that
/// has no press of its own.
fn literal_chevron(tag: &str, positional: &[Expr], attrs: &[Attr]) -> bool {
    if tag != "image" || pressable(tag, attrs) {
        return false;
    }
    let Some(Expr::Str(source, _)) = positional.first().map(literal) else {
        return false;
    };
    let Some(name) = source.strip_prefix("symbol:") else {
        return false;
    };
    if crate::icons::named(name).is_some() {
        return false;
    }
    let role = crate::icons::role_or_accessory(name).unwrap_or(name);
    // The role's portable aliases resolve to it; its `sf/` names are matched as written
    matches!(
        role,
        "forward-chevron" | "sf/chevron.forward" | "sf/chevron.right"
    )
}

fn literal(expr: &Expr) -> &Expr {
    let mut value = expr;
    while let Expr::Typed(inner, _, _) = value {
        value = inner;
    }
    value
}
