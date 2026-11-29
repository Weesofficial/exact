//! A drag's formatted text (LLP 1094.000 D19): `escapeHtml` and `cssValue`,
//! the only ways data enters `html=`, the vocabulary the compiler reads of
//! the author's markup, and the canonical form the commit hands every host.
//! `host/web-js/roster.js` ports the two functions and
//! `host/web-js/drag-html.js` the canonical form, for the page; `cases.json`
//! holds the cases every port's tests read.
//!
//! The compiler reads each piece of markup (a literal, a template, an arm) as
//! [`read_piece`] does, its interpolations [`Hole`]s; the commit reads the
//! bound value whole with [`canonical_html`]. Both take the same tokens and
//! the same nesting rules, so what the compiler admits the commit reads.

mod css;
mod tags;
mod write;

pub use css::Roles;
pub use css::{css_value, num as css_number, resolve_roles};
use css::{read_style, Prop};
use tags::{article, holds_text, misplaced, Attr, Tag};

/// `text` as HTML's text and quoted attribute values take it: `&`, `<`,
/// `>`, `"` and `'` written as `&amp;`, `&lt;`, `&gt;`, `&quot;` and
/// `&#39;`, every other character as it is.
pub fn escape_html(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        push_escaped(&mut out, c);
    }
    out
}

fn push_escaped(out: &mut String, c: char) {
    match c {
        '&' => out.push_str("&amp;"),
        '<' => out.push_str("&lt;"),
        '>' => out.push_str("&gt;"),
        '"' => out.push_str("&quot;"),
        '\'' => out.push_str("&#39;"),
        _ => out.push(c),
    }
}

/// One part of a piece of markup as the compiler sees it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Part<'a> {
    /// Literal markup.
    Text(&'a str),
    /// An interpolation.
    Hole(Hole),
}

/// What an interpolation of `html=` gives.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Hole {
    /// `escapeHtml(e)`: it stands in text or in a quoted attribute's value
    /// other than `style`'s.
    Text,
    /// `cssValue(e)`: it stands only in a `style` declaration's value.
    Css,
    /// A number or a boolean: it stands wherever data does.
    Scalar,
    /// Markup, which [`read_piece`]'s caller reads as its own piece, given
    /// the elements around it; it stands in text.
    Markup(usize),
}

/// The elements open around a place in the markup.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Around {
    /// The element it stands in, `None` at the top.
    parent: Option<Tag>,
    /// Whether an `a` is open around it.
    in_a: bool,
}

/// Reads one piece of `html=`'s markup as the compiler does (LLP 1094.000
/// D19): the vocabulary's elements and attributes, each literal attribute
/// and `style` declaration in its grammar and bounds, the character
/// references it reads, where each interpolation stands, and that the piece
/// closes what it opens under the nesting rules, given `around`. Each markup
/// hole is read by `nested` with the elements around it. The error is the
/// refusal's text.
pub fn read_piece(
    parts: &[Part],
    around: Around,
    nested: &mut dyn FnMut(usize, Around) -> Result<(), String>,
) -> Result<(), String> {
    let mut nest = Nest::new(around);
    for token in tokens(parts)? {
        if let Token::Start(tag, attrs) = &token {
            for (attr, value) in attrs {
                check_literal(*tag, *attr, value)?;
            }
        }
        match token {
            Token::Hole(Hole::Markup(at)) => nested(at, nest.around())?,
            token => nest.take(&token)?,
        }
    }
    nest.end()
}

/// A drag's formatted text as the commit hands it to the hosts, and why each
/// part it left out was refused.
#[derive(Debug, Default, PartialEq)]
pub struct Canonical {
    /// The canonical form; empty when the whole was refused.
    pub html: String,
    /// The refusals, each a journal line's text after `drag: refused: `.
    pub refused: Vec<String>,
}

/// The canonical form of a bound `html=` (LLP 1094.000 D19): the
/// vocabulary's elements with the aliases written as `b`, `i`, `s` and `u`,
/// each `style` its longhands in the property table's order, whitespace
/// collapsed as `white-space: normal` lays it out, runs beside a block given
/// a `div` of their own, C0 controls but whitespace and U+007F dropped, text
/// and attributes escaped. A picture's `src` is one of `files`, each at most
/// once and in their order, or, while `files` as bound are empty
/// (`no_files`), one of `pictures`; a link's `href` is an absolute `http:`
/// or `https:` URL, or a `mailto:` or `tel:` one. A refused picture, link,
/// attribute or declaration is left out, a link's text kept; markup outside
/// the vocabulary or the nesting rules, or pictures of the files out of
/// order, refuse the whole. `roles` says which `-exact-` names are roles.
pub fn canonical_html(
    markup: &str,
    files: &[&str],
    pictures: &[&str],
    no_files: bool,
    roles: Roles,
) -> Canonical {
    let whole = |why: String| Canonical {
        html: String::new(),
        refused: vec![format!("html: {why}; the drag carries no formatted text")],
    };
    let tokens = match tokens(&[Part::Text(markup)]) {
        Ok(tokens) => tokens,
        Err(why) => return whole(why),
    };
    let mut nest = Nest::new(Around::default());
    let mut tree = write::Tree::default();
    let against = Against {
        files,
        pictures,
        no_files,
        roles,
    };
    let mut last_file: Option<usize> = None;
    for token in tokens {
        if let Err(why) = nest.take(&token) {
            return whole(why);
        }
        match token {
            Token::Text(text) => tree.text(text),
            Token::Hole(_) => {}
            Token::End(tag) => tree.close(tag),
            Token::Start(tag, attrs) => {
                let mut kept = Vec::new();
                let mut keep = true;
                for (attr, value) in attrs {
                    let value = literal(&value);
                    match against.admit(tag, attr, &value, &mut tree.refused) {
                        Admitted::Value(v) => kept.push((attr, v)),
                        Admitted::Dropped => {}
                        Admitted::Element => keep = false,
                    }
                }
                if tag == Tag::Img && keep {
                    let src = &kept
                        .iter()
                        .find(|(a, _)| *a == Attr::Src)
                        .expect("admitted")
                        .1;
                    if let Some(at) = files.iter().position(|f| f == src) {
                        if last_file.is_some_and(|last| at <= last) {
                            return whole(format!("the picture of {src:?} comes again, or before a picture of a file listed ahead of it in `files=`"));
                        }
                        last_file = Some(at);
                    }
                }
                tree.open(tag, kept, keep);
            }
        }
    }
    if let Err(why) = nest.end() {
        return whole(why);
    }
    let (html, refused) = tree.finish();
    Canonical { html, refused }
}

/// What the commit keeps of an attribute.
enum Admitted {
    /// Its canonical value.
    Value(String),
    /// Nothing, journaled; the element stays.
    Dropped,
    /// Nothing, journaled, and the element goes: a refused picture, or a
    /// refused link, whose text stays.
    Element,
}

/// What the commit admits data against: the drag's files and pictures, the
/// pictures counting while `files` as bound are empty, and the roles.
struct Against<'a> {
    files: &'a [&'a str],
    pictures: &'a [&'a str],
    no_files: bool,
    roles: Roles<'a>,
}

impl Against<'_> {
    fn admit(&self, tag: Tag, attr: Attr, value: &str, refused: &mut Vec<String>) -> Admitted {
        match attr {
            Attr::Href => match href_refusal(value) {
                None => Admitted::Value(value.to_owned()),
                Some(why) => {
                    refused.push(format!("html: a link is not an http:, https:, mailto: or tel: link ({why}), so its text goes without it"));
                    Admitted::Element
                }
            },
            Attr::Src
                if self.files.contains(&value)
                    || (self.no_files && self.pictures.contains(&value)) =>
            {
                Admitted::Value(value.to_owned())
            }
            Attr::Src => {
                refused.push(format!("html: the picture {value:?} is none of the drag's files or pictures, so it is left out"));
                Admitted::Element
            }
            Attr::Style => {
                let style = read_style(value, self.roles);
                for why in style.refused {
                    refused.push(format!("html: {why}, so it is left out"));
                }
                let mut decls = style.decls;
                decls.retain(|(prop, v)| match applies(tag, *prop, v) {
                    Ok(()) => true,
                    Err(why) => {
                        refused.push(format!("html: {why}, so it is left out"));
                        false
                    }
                });
                let canonical = css::canonical_style(&decls);
                if canonical.is_empty() {
                    Admitted::Dropped
                } else {
                    Admitted::Value(canonical)
                }
            }
            _ => match checked(attr, value) {
                Ok(v) => Admitted::Value(v),
                Err(why) => {
                    refused.push(format!("html: {why}, so it is left out"));
                    Admitted::Dropped
                }
            },
        }
    }
}

/// A link's refusal: an absolute `http:` or `https:` URL, as `url` is
/// admitted, or a `mailto:` or `tel:` link.
fn href_refusal(href: &str) -> Option<&'static str> {
    if href.is_empty() {
        return Some("it is empty");
    }
    let scheme = href
        .split_once(':')
        .map(|(scheme, rest)| (scheme.to_ascii_lowercase(), rest));
    if let Some((_, rest)) = scheme.filter(|(scheme, _)| scheme == "mailto" || scheme == "tel") {
        return if rest.is_empty() {
            Some("it names no address")
        } else if rest.chars().any(|c| c.is_control() || c == ' ') {
            Some("it holds a space or a control character")
        } else {
            None
        };
    }
    crate::http_url_refusal(href)
}

/// An attribute's value but `href`, `src` and `style` in its grammar and
/// bounds, as its canonical spelling.
fn checked(attr: Attr, value: &str) -> Result<String, String> {
    let v = value.trim_matches(|c: char| c.is_ascii_whitespace());
    match attr {
        Attr::Dir => match v.to_ascii_lowercase().as_str() {
            dir @ ("ltr" | "rtl") => Ok(dir.to_owned()),
            _ => Err(format!("`dir=\"{value}\"` is neither `ltr` nor `rtl`")),
        },
        Attr::Alt => Ok(value.to_owned()),
        _ => {
            let (low, high) = attr.bounds().expect("an integer attribute");
            let digits = v.strip_prefix('-').unwrap_or(v);
            let n = (!digits.is_empty()
                && digits.bytes().all(|b| b.is_ascii_digit())
                && digits.len() <= 12)
                .then(|| v.parse::<i64>().ok())
                .flatten()
                .filter(|n| (low..=high).contains(n));
            n.map(|n| n.to_string()).ok_or_else(|| {
                format!(
                    "`{}=\"{value}\"` is not an integer from {low} to {high}",
                    attr.name()
                )
            })
        }
    }
}

/// Whether a declaration applies to `tag` (D19's table): a width to cells,
/// tables and pictures, borders to cells and `hr`, padding to cells, a list's
/// marker to lists, and a cell's vertical alignment to cells.
fn applies(tag: Tag, prop: Prop, value: &str) -> Result<(), String> {
    let cell = matches!(tag, Tag::Th | Tag::Td);
    let (ok, what) = match prop {
        Prop::Width => (
            cell || matches!(tag, Tag::Table | Tag::Img),
            "cells, tables and pictures",
        ),
        Prop::PaddingTop | Prop::PaddingRight | Prop::PaddingBottom | Prop::PaddingLeft => {
            (cell, "cells")
        }
        Prop::ListStyleType => (
            matches!(tag, Tag::Ul | Tag::Ol | Tag::Li),
            "`ul`, `ol` and `li`",
        ),
        Prop::VerticalAlign if matches!(value, "top" | "middle" | "bottom") => (cell, "cells"),
        p if p >= Prop::BorderTopWidth && p <= Prop::BorderLeftColor => {
            (cell || tag == Tag::Hr, "cells and `hr`")
        }
        _ => (true, ""),
    };
    if ok {
        Ok(())
    } else {
        Err(format!(
            "`{}: {value}` stands on a `{}`, and applies only to {what}",
            prop.name(),
            tag.name()
        ))
    }
}

/// Refuses a literal attribute the commit would drop: one outside its
/// grammar or bounds, a literal `style` declaration outside the table, and
/// data outside a declaration's value. A value with an interpolation is read
/// at the commit, but for `style`'s literal declarations.
fn check_literal(tag: Tag, attr: Attr, value: &[Piece]) -> Result<(), String> {
    let holes = value.iter().any(|p| matches!(p, Piece::Hole(_)));
    if attr != Attr::Style {
        if let Some(Piece::Hole(Hole::Css)) =
            value.iter().find(|p| matches!(p, Piece::Hole(Hole::Css)))
        {
            return Err(format!("puts `cssValue(…)` in `{}`; it stands only in a `style` declaration's value, and other attributes take `escapeHtml(…)`", attr.name()));
        }
        if holes || matches!(attr, Attr::Href | Attr::Src) {
            return Ok(());
        }
        return checked(attr, &literal(value)).map(|_| ());
    }
    // A `style` is split at each `;` outside a quoted string; a declaration with data is read at the commit
    let mut decl = String::new();
    let mut data = false;
    let mut quote = None;
    let mut decls: Vec<(String, bool)> = Vec::new();
    for piece in value {
        match piece {
            Piece::Hole(Hole::Text) => {
                return Err("puts `escapeHtml(…)` in `style`; data stands in a declaration's value as `cssValue(…)`, a number or a boolean".into())
            }
            Piece::Hole(_) if !decl.contains(':') => {
                return Err("puts data in `style` before a declaration's `:`; data stands only in a declaration's value".into())
            }
            Piece::Hole(_) => data = true,
            Piece::Lit(text) => {
                if text.contains('\\') || text.contains("/*") {
                    return Err("writes a comment or a backslash in `style`, which a drag's formatted text does not read".into());
                }
                for c in text.chars() {
                    match (quote, c) {
                        (None, '"' | '\'') => quote = Some(c),
                        (Some(q), c) if c == q => quote = None,
                        (None, ';') => {
                            decls.push((std::mem::take(&mut decl), data));
                            data = false;
                            continue;
                        }
                        _ => {}
                    }
                    decl.push(c);
                }
            }
        }
    }
    decls.push((decl, data));
    for (decl, data) in decls {
        if data {
            continue;
        }
        // The kernel's roles are read at the commit, which links them; here a role is its spelling
        let style = read_style(&decl, &|_| true);
        if let Some(why) = style.refused.first() {
            return Err(format!("has a `style` whose {why}"));
        }
        for (prop, v) in &style.decls {
            applies(tag, *prop, v)?;
        }
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Text(String),
    Hole(Hole),
    Start(Tag, Vec<(Attr, Vec<Piece>)>),
    End(Tag),
}

/// A part of an attribute's value: text with its references read, or an
/// interpolation.
#[derive(Debug, Clone, PartialEq)]
enum Piece {
    Lit(String),
    Hole(Hole),
}

/// An attribute value with no interpolation, as the commit reads one.
fn literal(value: &[Piece]) -> String {
    value
        .iter()
        .map(|p| match p {
            Piece::Lit(s) => s.as_str(),
            Piece::Hole(_) => "",
        })
        .collect()
}

const VOCABULARY: &str = "D19's elements: `p`, `div`, `h1` to `h6`, `blockquote`, `pre`, `ul`, `ol`, `li`, `dl`, `dt`, `dd`, `hr`, `table`, `caption`, `thead`, `tbody`, `tfoot`, `tr`, `th`, `td`, `b`, `strong`, `i`, `em`, `u`, `s`, `del`, `ins`, `mark`, `small`, `sup`, `sub`, `code`, `kbd`, `span`, `br`, `a` and `img`";

fn is_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r' | '\u{c}')
}

/// The pieces' tokens: text with its character references read, the
/// vocabulary's tags with their attributes, and the holes, each where it may
/// stand. A hole in an attribute's value stands for data there.
fn tokens(parts: &[Part]) -> Result<Vec<Token>, String> {
    let mut out = Vec::new();
    let mut text = String::new();
    let mut at = 0;
    while at < parts.len() {
        match parts[at] {
            Part::Hole(hole) => {
                if !text.is_empty() {
                    out.push(Token::Text(std::mem::take(&mut text)));
                }
                out.push(Token::Hole(hole));
                at += 1;
            }
            Part::Text(s) => {
                let mut rest = s;
                while let Some(c) = rest.chars().next() {
                    match c {
                        // What follows a part, data or another piece, could join a `<` into a tag
                        '<' if rest.len() == 1 => {
                            return Err("ends a piece of markup with `<`, which what follows could join into a tag; write `&lt;`".into());
                        }
                        '<' if rest[1..].starts_with(|n: char| {
                            n.is_ascii_alphabetic() || n == '/' || n == '!' || n == '?'
                        }) =>
                        {
                            if !text.is_empty() {
                                out.push(Token::Text(std::mem::take(&mut text)));
                            }
                            let (token, used) = tag(parts, at, rest)?;
                            out.push(token);
                            at = used.0;
                            rest = used.1;
                            continue;
                        }
                        '&' => {
                            let (c, len) = reference(rest)?;
                            text.push_str(&c);
                            rest = &rest[len..];
                            continue;
                        }
                        _ => text.push(c),
                    }
                    rest = &rest[c.len_utf8()..];
                }
                at += 1;
            }
        }
    }
    if !text.is_empty() {
        out.push(Token::Text(text));
    }
    Ok(out)
}

/// A character reference at `s`'s start, or a lone `&`, as the text it
/// reads and the bytes it took.
fn reference(s: &str) -> Result<(String, usize), String> {
    let body = &s[1..];
    if let Some(num) = body.strip_prefix('#') {
        let (digits, radix) = match num.strip_prefix(['x', 'X']) {
            Some(hex) => (hex, 16),
            None => (num, 10),
        };
        let end = digits
            .find(|c: char| !c.is_digit(radix))
            .unwrap_or(digits.len());
        if end > 0 && digits[end..].starts_with(';') {
            let code = u32::from_str_radix(&digits[..end], radix)
                .ok()
                .and_then(char::from_u32);
            let c = code.filter(|c| *c != '\0').unwrap_or('\u{FFFD}');
            return Ok((c.to_string(), 1 + (num.len() - digits.len()) + 1 + end + 1));
        }
        return Ok(("&".into(), 1));
    }
    let end = body
        .find(|c: char| !c.is_ascii_alphanumeric())
        .unwrap_or(body.len());
    if end == 0 || !body[end..].starts_with(';') {
        return Ok(("&".into(), 1));
    }
    let c = match &body[..end] {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => '\u{a0}',
        name => return Err(format!("writes `&{name};`, which a drag's formatted text does not read; write the character itself, or its numeric reference")),
    };
    Ok((c.to_string(), 1 + end + 1))
}

/// The tag at the start of `rest`, in part `at`, and where reading goes on:
/// the part and the rest of its text. A tag lies in one literal part, but
/// for a quoted attribute value, which may hold data's holes.
fn tag<'p>(
    parts: &[Part<'p>],
    at: usize,
    rest: &'p str,
) -> Result<(Token, (usize, &'p str)), String> {
    let s = &rest[1..];
    if s.starts_with(['!', '?']) {
        return Err(
            "has a comment or a declaration (`<!…>`), which a drag's formatted text does not carry"
                .into(),
        );
    }
    let (closing, s) = match s.strip_prefix('/') {
        Some(s) => (true, s),
        None => (false, s),
    };
    let end = s
        .find(|c: char| !c.is_ascii_alphanumeric())
        .unwrap_or(s.len());
    let name = s[..end].to_ascii_lowercase();
    let tag = Tag::named(&name).ok_or_else(|| {
        format!(
            "has a `{name}`, which a drag's formatted text does not carry. It takes {VOCABULARY}"
        )
    })?;
    let mut s = &s[end..];
    let (mut part, mut attrs): (usize, Vec<(Attr, Vec<Piece>)>) = (at, Vec::new());
    loop {
        s = s.trim_start_matches(|c: char| c.is_ascii_whitespace());
        if s.is_empty() {
            return Err(format!("leaves a `{name}` tag open where an interpolation stands; data stands only in text or a quoted attribute's value"));
        }
        if let Some(after) = s.strip_prefix('>') {
            break s = after;
        }
        if let Some(after) = s.strip_prefix("/>") {
            break s = after;
        }
        if closing {
            return Err(format!("gives `</{name}>` an attribute"));
        }
        let end = s
            .find(|c: char| c.is_ascii_whitespace() || matches!(c, '=' | '>' | '/'))
            .unwrap_or(s.len());
        let attr_name = s[..end].to_ascii_lowercase();
        let attr = Attr::of(tag, &attr_name).ok_or_else(|| {
            let takes = tag.attrs().iter().map(|a| format!("`{}`", a.name())).collect::<Vec<_>>();
            let takes = if takes.is_empty() { String::new() } else { format!("{}, ", takes.join(", ")) };
            format!("gives {} `{name}` a `{attr_name}`, which a drag's formatted text does not carry; it takes {takes}`dir` and `style`", article(&name))
        })?;
        if attrs.iter().any(|(a, _)| *a == attr) {
            return Err(format!(
                "gives {} `{name}` two `{attr_name}`s",
                article(&name)
            ));
        }
        s = s[end..].trim_start_matches(|c: char| c.is_ascii_whitespace());
        let Some(after) = s.strip_prefix('=') else {
            return Err(format!("gives `{attr_name}` no value"));
        };
        s = after.trim_start_matches(|c: char| c.is_ascii_whitespace());
        let mut value = Vec::new();
        match s.chars().next() {
            Some(quote @ ('"' | '\'')) => {
                s = &s[1..];
                // The value runs to its quote, through any holes of data
                loop {
                    if let Some(close) = s.find(quote) {
                        value.push(Piece::Lit(read_value(&s[..close])?));
                        s = &s[close + 1..];
                        break;
                    }
                    value.push(Piece::Lit(read_value(s)?));
                    match parts.get(part + 1) {
                        Some(Part::Hole(Hole::Markup(_))) => {
                            return Err(format!(
                                "puts markup in `{attr_name}`; an attribute takes data alone"
                            ))
                        }
                        Some(Part::Hole(hole)) => value.push(Piece::Hole(*hole)),
                        _ => {
                            return Err(format!(
                                "leaves `{attr_name}` unquoted at the end of the markup"
                            ))
                        }
                    }
                    match parts.get(part + 2) {
                        Some(Part::Text(next)) => {
                            part += 2;
                            s = next;
                        }
                        _ => return Err(format!("leaves `{attr_name}`'s quote open")),
                    }
                }
            }
            _ => {
                let end = s
                    .find(|c: char| c.is_ascii_whitespace() || c == '>')
                    .unwrap_or(s.len());
                if end == s.len() {
                    return Err(format!("puts an interpolation in `{attr_name}` without quotes; quote it, so data stays its value"));
                }
                value.push(Piece::Lit(read_value(&s[..end])?));
                s = &s[end..];
            }
        }
        attrs.push((attr, value));
    }
    if !closing && tag == Tag::Img && !attrs.iter().any(|(a, _)| *a == Attr::Src) {
        return Err("gives an `img` no `src`".into());
    }
    let token = if closing {
        Token::End(tag)
    } else {
        Token::Start(tag, attrs)
    };
    Ok((token, (part, s)))
}

/// An attribute value's text with its references read.
fn read_value(s: &str) -> Result<String, String> {
    let mut out = String::new();
    let mut rest = s;
    while let Some(c) = rest.chars().next() {
        if c == '&' {
            let (text, len) = reference(rest)?;
            out.push_str(&text);
            rest = &rest[len..];
        } else {
            out.push(c);
            rest = &rest[c.len_utf8()..];
        }
    }
    Ok(out)
}

/// The nesting rules (D19, "Nesting"): where each element and text stand,
/// an `a` holds no `a`, an end tag closes the element open last, and a piece
/// closes what it opens.
struct Nest {
    base: Around,
    open: Vec<Tag>,
}

impl Nest {
    fn new(base: Around) -> Nest {
        Nest {
            base,
            open: Vec::new(),
        }
    }

    fn around(&self) -> Around {
        Around {
            parent: self.open.last().copied().or(self.base.parent),
            in_a: self.base.in_a || self.open.contains(&Tag::A),
        }
    }

    fn take(&mut self, token: &Token) -> Result<(), String> {
        let around = self.around();
        let where_ = || {
            around.parent.map_or("at the top".to_string(), |p| {
                format!("in {} `{}`", article(p.name()), p.name())
            })
        };
        match token {
            Token::Start(tag, _) => {
                if let Some(why) = misplaced(*tag, around.parent, around.in_a) {
                    return Err(why);
                }
                if !tag.void() {
                    self.open.push(*tag);
                }
                Ok(())
            }
            Token::End(tag) if tag.void() => {
                Err(format!("closes {} `{}`, which has no end tag", article(tag.name()), tag.name()))
            }
            Token::End(tag) => match self.open.last() {
                Some(open) if open == tag => {
                    self.open.pop();
                    Ok(())
                }
                Some(open) => Err(format!(
                    "closes {} `{}` while {} `{}` is open; close the `{}` first",
                    article(tag.name()),
                    tag.name(),
                    article(open.name()),
                    open.name(),
                    open.name()
                )),
                None => Err(format!(
                    "closes {} `{}` it did not open; each piece of markup closes only what it opens",
                    article(tag.name()),
                    tag.name()
                )),
            },
            Token::Text(text) if !text.chars().all(is_space) && !holds_text(around.parent) => {
                Err(format!("puts text {}, which holds no text", where_()))
            }
            Token::Hole(Hole::Css) => Err("puts `cssValue(…)` in text; it stands only in a `style` declaration's value, and text takes `escapeHtml(…)`".into()),
            Token::Hole(Hole::Text | Hole::Scalar) if !holds_text(around.parent) => {
                Err(format!("puts data {}, which holds no text", where_()))
            }
            Token::Text(_) | Token::Hole(_) => Ok(()),
        }
    }

    fn end(&self) -> Result<(), String> {
        match self.open.last() {
            Some(open) => Err(format!(
                "opens {} `{}` it does not close; each piece of markup closes what it opens",
                article(open.name()),
                open.name()
            )),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests;
