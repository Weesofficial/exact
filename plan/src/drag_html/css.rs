//! The `style` of a drag's formatted text (LLP 1094.000 D19, its property
//! table): the properties a platform's rich form keeps, each value's grammar
//! and bounds, the shorthands, and the canonical spelling every host reads.

use std::fmt::Write as _;

/// Whether a name is one of Exact's colour roles (`-exact-label`'s
/// `label`), which the kernel's table holds and the caller reads.
pub type Roles<'a> = &'a dyn Fn(&str) -> bool;

/// A property of the table, in the table's order, which is the canonical
/// form's order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Prop {
    FontFamily,
    FontSize,
    FontWeight,
    FontStyle,
    FontVariantCaps,
    FontStretch,
    FontVariantLigatures,
    Color,
    BackgroundColor,
    TextDecorationLine,
    TextDecorationStyle,
    TextDecorationColor,
    VerticalAlign,
    LetterSpacing,
    TextShadow,
    StrokeWidth,
    StrokeColor,
    TextAlign,
    Direction,
    TextIndent,
    MarginLeft,
    MarginRight,
    MarginTop,
    MarginBottom,
    LineHeight,
    TabSize,
    Hyphens,
    WhiteSpace,
    ListStyleType,
    BorderTopWidth,
    BorderRightWidth,
    BorderBottomWidth,
    BorderLeftWidth,
    BorderTopStyle,
    BorderRightStyle,
    BorderBottomStyle,
    BorderLeftStyle,
    BorderTopColor,
    BorderRightColor,
    BorderBottomColor,
    BorderLeftColor,
    PaddingTop,
    PaddingRight,
    PaddingBottom,
    PaddingLeft,
    Width,
}

const PROPS: [(Prop, &str); 46] = [
    (Prop::FontFamily, "font-family"),
    (Prop::FontSize, "font-size"),
    (Prop::FontWeight, "font-weight"),
    (Prop::FontStyle, "font-style"),
    (Prop::FontVariantCaps, "font-variant-caps"),
    (Prop::FontStretch, "font-stretch"),
    (Prop::FontVariantLigatures, "font-variant-ligatures"),
    (Prop::Color, "color"),
    (Prop::BackgroundColor, "background-color"),
    (Prop::TextDecorationLine, "text-decoration-line"),
    (Prop::TextDecorationStyle, "text-decoration-style"),
    (Prop::TextDecorationColor, "text-decoration-color"),
    (Prop::VerticalAlign, "vertical-align"),
    (Prop::LetterSpacing, "letter-spacing"),
    (Prop::TextShadow, "text-shadow"),
    (Prop::StrokeWidth, "-webkit-text-stroke-width"),
    (Prop::StrokeColor, "-webkit-text-stroke-color"),
    (Prop::TextAlign, "text-align"),
    (Prop::Direction, "direction"),
    (Prop::TextIndent, "text-indent"),
    (Prop::MarginLeft, "margin-left"),
    (Prop::MarginRight, "margin-right"),
    (Prop::MarginTop, "margin-top"),
    (Prop::MarginBottom, "margin-bottom"),
    (Prop::LineHeight, "line-height"),
    (Prop::TabSize, "tab-size"),
    (Prop::Hyphens, "hyphens"),
    (Prop::WhiteSpace, "white-space"),
    (Prop::ListStyleType, "list-style-type"),
    (Prop::BorderTopWidth, "border-top-width"),
    (Prop::BorderRightWidth, "border-right-width"),
    (Prop::BorderBottomWidth, "border-bottom-width"),
    (Prop::BorderLeftWidth, "border-left-width"),
    (Prop::BorderTopStyle, "border-top-style"),
    (Prop::BorderRightStyle, "border-right-style"),
    (Prop::BorderBottomStyle, "border-bottom-style"),
    (Prop::BorderLeftStyle, "border-left-style"),
    (Prop::BorderTopColor, "border-top-color"),
    (Prop::BorderRightColor, "border-right-color"),
    (Prop::BorderBottomColor, "border-bottom-color"),
    (Prop::BorderLeftColor, "border-left-color"),
    (Prop::PaddingTop, "padding-top"),
    (Prop::PaddingRight, "padding-right"),
    (Prop::PaddingBottom, "padding-bottom"),
    (Prop::PaddingLeft, "padding-left"),
    (Prop::Width, "width"),
];

impl Prop {
    pub fn name(self) -> &'static str {
        PROPS[self as usize].1
    }

    fn named(name: &str) -> Option<Prop> {
        PROPS.iter().find(|(_, n)| *n == name).map(|(p, _)| *p)
    }
}

/// CSS's system colours, which a host resolves in the app's scheme (D19).
const SYSTEM_COLOURS: [&str; 19] = [
    "AccentColor",
    "AccentColorText",
    "ActiveText",
    "ButtonBorder",
    "ButtonFace",
    "ButtonText",
    "Canvas",
    "CanvasText",
    "Field",
    "FieldText",
    "GrayText",
    "Highlight",
    "HighlightText",
    "LinkText",
    "Mark",
    "MarkText",
    "SelectedItem",
    "SelectedItemText",
    "VisitedText",
];

/// What the declarations of a `style` canonicalize to, and why each left
/// out was refused.
#[derive(Debug, Default, PartialEq)]
pub struct Style {
    pub decls: Vec<(Prop, String)>,
    pub refused: Vec<String>,
}

/// The canonical `style` of `decls`: `name: value;` in the table's order,
/// one a property, the last written winning.
pub fn canonical_style(decls: &[(Prop, String)]) -> String {
    let mut decls = decls.to_vec();
    // A stable sort keeps the declarations of one property in their order; the last stands
    decls.sort_by_key(|(p, _)| *p);
    let mut out = String::new();
    for (at, (prop, value)) in decls.iter().enumerate() {
        if decls.get(at + 1).is_some_and(|(next, _)| next == prop) {
            continue;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        let _ = write!(out, "{}: {};", prop.name(), value);
    }
    out
}

/// Reads a `style` value: split at each `;` outside a quoted string, each
/// declaration at its first `:`. A declaration outside the table, or whose
/// value is outside its grammar or bounds, is refused, its reason kept.
pub fn read_style(style: &str, roles: Roles) -> Style {
    let mut out = Style::default();
    for decl in split_outside_quotes(style, ';') {
        let decl = decl.trim_matches(is_space);
        if decl.is_empty() {
            continue;
        }
        if decl.contains('\\') || decl.contains("/*") {
            out.refused
                .push(format!("`{decl}` holds a comment or a backslash"));
            continue;
        }
        let Some((name, value)) = decl.split_once(':') else {
            out.refused.push(format!("`{decl}` is no declaration"));
            continue;
        };
        let (name, value) = (
            name.trim_matches(is_space).to_ascii_lowercase(),
            value.trim_matches(is_space),
        );
        match declaration(&name, value, roles) {
            Ok(decls) => out.decls.extend(decls),
            Err(why) => out.refused.push(why),
        }
    }
    out
}

fn split_outside_quotes(s: &str, at: char) -> Vec<&str> {
    let (mut out, mut start, mut quote) = (Vec::new(), 0, None);
    for (i, c) in s.char_indices() {
        match (quote, c) {
            (None, '"' | '\'') => quote = Some(c),
            (Some(q), c) if c == q => quote = None,
            (None, c) if c == at => {
                out.push(&s[start..i]);
                start = i + c.len_utf8();
            }
            _ => {}
        }
    }
    out.push(&s[start..]);
    out
}

const SIDES: [&str; 4] = ["top", "right", "bottom", "left"];

/// One declaration's longhands in canonical spelling, or why it is refused.
fn declaration(name: &str, value: &str, roles: Roles) -> Result<Vec<(Prop, String)>, String> {
    let bad = |what: &str| Err(format!("`{name}: {value}` is not {what}"));
    if value.to_ascii_lowercase().contains("url(") {
        return Err(format!(
            "`{name}: {value}` names a URL, which a drag's formatted text does not carry"
        ));
    }
    match name {
        "text-decoration" => {
            let mut out = vec![
                (Prop::TextDecorationLine, "none".to_string()),
                (Prop::TextDecorationStyle, "solid".to_string()),
            ];
            let mut lines = Vec::new();
            for word in words(value) {
                let lower = word.to_ascii_lowercase();
                match lower.as_str() {
                    "none" => {}
                    "underline" | "line-through" => lines.push(lower),
                    "solid" | "double" | "dotted" | "dashed" | "wavy" => out[1].1 = lower,
                    _ => match colour(&word, roles) {
                        Some(c) => out.push((Prop::TextDecorationColor, c)),
                        None => return bad("a text decoration"),
                    },
                }
            }
            if !lines.is_empty() {
                out[0].1 = line_order(&lines);
            }
            Ok(out)
        }
        "margin" | "padding" => {
            let values = words(value);
            let Some(four) = four(&values) else {
                return bad("one to four lengths");
            };
            let props = if name == "margin" {
                [
                    Prop::MarginTop,
                    Prop::MarginRight,
                    Prop::MarginBottom,
                    Prop::MarginLeft,
                ]
            } else {
                [
                    Prop::PaddingTop,
                    Prop::PaddingRight,
                    Prop::PaddingBottom,
                    Prop::PaddingLeft,
                ]
            };
            props
                .iter()
                .zip(four)
                .map(|(p, v)| one(*p, v, roles))
                .collect()
        }
        "border-width" | "border-style" | "border-color" => {
            let values = words(value);
            let Some(four) = four(&values) else {
                return bad("one to four values");
            };
            let part = &name["border-".len()..];
            SIDES
                .iter()
                .zip(four)
                .map(|(side, v)| {
                    one(
                        Prop::named(&format!("border-{side}-{part}")).expect("a side's longhand"),
                        v,
                        roles,
                    )
                })
                .collect()
        }
        "border" | "border-top" | "border-right" | "border-bottom" | "border-left" => {
            let sides: Vec<&str> = match name.strip_prefix("border-") {
                Some(side) => vec![side],
                None => SIDES.to_vec(),
            };
            let (mut width, mut style, mut col) = ("medium".to_string(), "none".to_string(), None);
            for word in words(value) {
                let lower = word.to_ascii_lowercase();
                if matches!(
                    lower.as_str(),
                    "none" | "solid" | "double" | "dotted" | "dashed"
                ) {
                    style = lower;
                } else if border_width(&lower).is_some() {
                    width = lower;
                } else if let Some(c) = colour(&word, roles) {
                    col = Some(c);
                } else {
                    return bad("a border");
                }
            }
            let mut out = Vec::new();
            for side in sides {
                out.push(one(
                    Prop::named(&format!("border-{side}-width")).expect("a side"),
                    &width,
                    roles,
                )?);
                out.push(one(
                    Prop::named(&format!("border-{side}-style")).expect("a side"),
                    &style,
                    roles,
                )?);
                if let Some(c) = &col {
                    out.push((
                        Prop::named(&format!("border-{side}-color")).expect("a side"),
                        c.clone(),
                    ));
                }
            }
            Ok(out)
        }
        "-webkit-text-stroke" => {
            let mut out = Vec::new();
            for word in words(value) {
                match colour(&word, roles) {
                    Some(c) => out.push((Prop::StrokeColor, c)),
                    None => out.push(one(Prop::StrokeWidth, &word, roles)?),
                }
            }
            Ok(out)
        }
        _ => match Prop::named(name) {
            Some(prop) => one(prop, value, roles).map(|d| vec![d]),
            None => Err(format!(
                "`{name}` is a property a drag's formatted text does not carry"
            )),
        },
    }
}

fn four(values: &[String]) -> Option<[&str; 4]> {
    let v: Vec<&str> = values.iter().map(String::as_str).collect();
    Some(match v.as_slice() {
        [a] => [a, a, a, a],
        [a, b] => [a, b, a, b],
        [a, b, c] => [a, b, c, b],
        [a, b, c, d] => [a, b, c, d],
        _ => return None,
    })
}

fn line_order(lines: &[String]) -> String {
    let mut out = Vec::new();
    for want in ["underline", "line-through"] {
        if lines.iter().any(|l| l == want) {
            out.push(want);
        }
    }
    out.join(" ")
}

/// A value split at spaces outside parentheses and quotes.
fn words(value: &str) -> Vec<String> {
    let (mut out, mut word, mut depth, mut quote) = (Vec::new(), String::new(), 0i32, None);
    for c in value.chars() {
        match (quote, c) {
            (Some(q), c) if c == q => {
                quote = None;
                word.push(c);
            }
            (Some(_), c) => word.push(c),
            (None, '"' | '\'') => {
                quote = Some(c);
                word.push(c);
            }
            (None, '(') => {
                depth += 1;
                word.push(c);
            }
            (None, ')') => {
                depth -= 1;
                word.push(c);
            }
            (None, c) if is_space(c) && depth == 0 => {
                if !word.is_empty() {
                    out.push(std::mem::take(&mut word));
                }
            }
            (None, c) => word.push(c),
        }
    }
    if !word.is_empty() {
        out.push(word);
    }
    out
}

/// One longhand's canonical value.
fn one(prop: Prop, value: &str, roles: Roles) -> Result<(Prop, String), String> {
    let lower = value.trim_matches(is_space).to_ascii_lowercase();
    let v = lower.as_str();
    let keyword = |set: &[&str]| set.contains(&v).then(|| v.to_string());
    let canonical = match prop {
        Prop::FontFamily => family(value),
        Prop::FontSize => font_size(v),
        Prop::FontWeight => match v {
            "normal" => Some("400".into()),
            "bold" => Some("700".into()),
            _ => number(v).filter(|w| (100.0..=900.0).contains(w)).map(num),
        },
        Prop::FontStyle => keyword(&["normal", "italic", "oblique"]),
        Prop::FontVariantCaps => keyword(&["normal", "small-caps"]),
        Prop::FontStretch => stretch(v),
        Prop::FontVariantLigatures => keyword(&["normal", "none"]),
        Prop::Color
        | Prop::BackgroundColor
        | Prop::TextDecorationColor
        | Prop::StrokeColor
        | Prop::BorderTopColor
        | Prop::BorderRightColor
        | Prop::BorderBottomColor
        | Prop::BorderLeftColor => colour(value.trim_matches(is_space), roles),
        Prop::TextDecorationLine => {
            let parts: Vec<String> = words(v);
            if parts == ["none"] {
                Some("none".into())
            } else if !parts.is_empty()
                && parts
                    .iter()
                    .all(|p| p == "underline" || p == "line-through")
            {
                Some(line_order(&parts))
            } else {
                None
            }
        }
        Prop::TextDecorationStyle => keyword(&["solid", "double", "dotted", "dashed", "wavy"]),
        Prop::VerticalAlign => keyword(&["baseline", "super", "sub", "top", "middle", "bottom"])
            .or_else(|| length(v, Lengths::NO_PERCENT)),
        Prop::LetterSpacing => keyword(&["normal"]).or_else(|| length(v, Lengths::NO_PERCENT)),
        Prop::TextShadow => shadow(value, roles),
        Prop::StrokeWidth => length(v, Lengths::NO_PERCENT.min(0.0)),
        Prop::TextAlign => keyword(&["left", "right", "center", "justify", "start", "end"]),
        Prop::Direction => keyword(&["ltr", "rtl"]),
        Prop::TextIndent
        | Prop::MarginLeft
        | Prop::MarginRight
        | Prop::MarginTop
        | Prop::MarginBottom => length(v, Lengths::NO_PERCENT),
        Prop::LineHeight => line_height(v),
        Prop::TabSize => number(v)
            .filter(|n| (0.0..=1_000.0).contains(n))
            .map(num)
            .or_else(|| length(v, Lengths::NO_PERCENT.min(0.0))),
        Prop::Hyphens => keyword(&["none", "auto"]),
        Prop::WhiteSpace => keyword(&["normal", "pre"]),
        Prop::ListStyleType => keyword(&[
            "disc",
            "circle",
            "square",
            "decimal",
            "lower-alpha",
            "upper-alpha",
            "lower-roman",
            "upper-roman",
            "none",
        ]),
        Prop::BorderTopWidth
        | Prop::BorderRightWidth
        | Prop::BorderBottomWidth
        | Prop::BorderLeftWidth => border_width(v),
        Prop::BorderTopStyle
        | Prop::BorderRightStyle
        | Prop::BorderBottomStyle
        | Prop::BorderLeftStyle => keyword(&["none", "solid", "double", "dotted", "dashed"]),
        Prop::PaddingTop | Prop::PaddingRight | Prop::PaddingBottom | Prop::PaddingLeft => {
            length(v, Lengths::NO_PERCENT.min(0.0))
        }
        Prop::Width => length(
            v,
            Lengths {
                percent: true,
                min: 0.0,
            },
        ),
    };
    let colour_prop = matches!(
        prop,
        Prop::Color
            | Prop::BackgroundColor
            | Prop::TextDecorationColor
            | Prop::StrokeColor
            | Prop::BorderTopColor
            | Prop::BorderRightColor
            | Prop::BorderBottomColor
            | Prop::BorderLeftColor
    );
    if canonical.is_none() && colour_prop && lower.starts_with("-exact-") {
        return Err(format!(
            "`{}: {}` names none of Exact's colour roles",
            prop.name(),
            value.trim_matches(is_space)
        ));
    }
    match canonical {
        Some(c) => Ok((prop, c)),
        None => Err(format!(
            "`{}: {}` is outside the property's values",
            prop.name(),
            value.trim_matches(is_space)
        )),
    }
}

/// Which lengths a property reads.
#[derive(Clone, Copy)]
struct Lengths {
    percent: bool,
    min: f64,
}

impl Lengths {
    const NO_PERCENT: Lengths = Lengths {
        percent: false,
        min: -10_000.0,
    };

    const fn min(self, min: f64) -> Lengths {
        Lengths { min, ..self }
    }
}

/// A length in canonical spelling: `px`, or `em` or `rem` kept, or `%`
/// where it is read; within ±10,000 px.
fn length(v: &str, lengths: Lengths) -> Option<String> {
    if v == "0" {
        return Some("0px".into());
    }
    let split = number_end(v);
    let (number_text, unit) = v.split_at(split);
    let n = number(number_text)?;
    let (value, unit) = match unit {
        "px" => (n, "px"),
        "pt" => (n * 4.0 / 3.0, "px"),
        "pc" => (n * 16.0, "px"),
        "in" => (n * 96.0, "px"),
        "cm" => (n * 96.0 / 2.54, "px"),
        "mm" => (n * 96.0 / 25.4, "px"),
        "em" => (n, "em"),
        "rem" => (n, "rem"),
        "%" if lengths.percent => (n, "%"),
        _ => return None,
    };
    // An `em` or a `rem` is bounded as the platform's body size makes it, about 16 px
    let px = if unit == "px" {
        value
    } else if unit == "%" {
        0.0
    } else {
        value * 16.0
    };
    if !(lengths.min..=10_000.0).contains(&px) || (unit == "%" && !(0.0..=1_000.0).contains(&value))
    {
        return None;
    }
    Some(format!("{}{unit}", num(value)))
}

fn font_size(v: &str) -> Option<String> {
    // CSS Fonts 4 §2.5's absolute sizes, as multiples of the platform's body size
    let keyword = match v {
        "xx-small" => Some(0.6),
        "x-small" => Some(0.75),
        "small" => Some(0.889),
        "medium" => Some(1.0),
        "large" => Some(1.2),
        "x-large" => Some(1.5),
        "xx-large" => Some(2.0),
        "xxx-large" => Some(3.0),
        _ => None,
    };
    if let Some(k) = keyword {
        return Some(format!("{}rem", num(k)));
    }
    match v {
        "larger" => return Some("1.2em".into()),
        "smaller" => return Some("0.833em".into()),
        _ => {}
    }
    let canonical = match v.strip_suffix('%') {
        Some(p) => format!("{}em", num(number(p)? / 100.0)),
        None => length(v, Lengths::NO_PERCENT.min(0.0))?,
    };
    // A size is bounded as the platform's body size makes it, about 16 px
    let end = number_end(&canonical);
    let n = number(&canonical[..end])?;
    let px = if &canonical[end..] == "px" {
        n
    } else {
        n * 16.0
    };
    (1.0..=1_000.0).contains(&px).then_some(canonical)
}

fn stretch(v: &str) -> Option<String> {
    let keyword = match v {
        "ultra-condensed" => Some(50.0),
        "extra-condensed" => Some(62.5),
        "condensed" => Some(75.0),
        "semi-condensed" => Some(87.5),
        "normal" => Some(100.0),
        "semi-expanded" => Some(112.5),
        "expanded" => Some(125.0),
        "extra-expanded" => Some(150.0),
        "ultra-expanded" => Some(200.0),
        _ => None,
    };
    let percent = keyword.or_else(|| number(v.strip_suffix('%')?))?;
    (50.0..=200.0)
        .contains(&percent)
        .then(|| format!("{}%", num(percent)))
}

fn line_height(v: &str) -> Option<String> {
    if v == "normal" {
        return Some("normal".into());
    }
    if let Some(n) = number(v) {
        return (0.0..=100.0).contains(&n).then(|| num(n));
    }
    if let Some(p) = v.strip_suffix('%') {
        let n = number(p)?;
        return (0.0..=10_000.0).contains(&n).then(|| num(n / 100.0));
    }
    length(v, Lengths::NO_PERCENT.min(0.0))
}

fn border_width(v: &str) -> Option<String> {
    match v {
        "thin" => Some("1px".into()),
        "medium" => Some("3px".into()),
        "thick" => Some("5px".into()),
        _ => length(v, Lengths::NO_PERCENT.min(0.0)),
    }
}

/// One shadow: two or three lengths and a colour, either side.
fn shadow(value: &str, roles: Roles) -> Option<String> {
    let parts = words(value.trim_matches(is_space));
    if parts.len() == 1 && parts[0].eq_ignore_ascii_case("none") {
        return Some("none".into());
    }
    let (mut lengths, mut col) = (Vec::new(), None);
    for part in &parts {
        if let Some(l) = length(&part.to_ascii_lowercase(), Lengths::NO_PERCENT) {
            if col.is_some() && !lengths.is_empty() {
                return None;
            }
            lengths.push(l);
        } else if col.is_none() {
            col = Some(colour(part, roles)?);
        } else {
            return None;
        }
    }
    if !(2..=3).contains(&lengths.len()) || lengths.get(2).is_some_and(|b| b.starts_with('-')) {
        return None;
    }
    let mut out = lengths.join(" ");
    if lengths.len() == 2 {
        out.push_str(" 0px");
    }
    if let Some(c) = col {
        out.push(' ');
        out.push_str(&c);
    }
    Some(out)
}

/// A family list: each name quoted, the generic families bare.
fn family(value: &str) -> Option<String> {
    let mut out = Vec::new();
    for name in split_outside_quotes(value, ',') {
        let name = name.trim_matches(is_space);
        let bare = name
            .strip_prefix('"')
            .and_then(|n| n.strip_suffix('"'))
            .or_else(|| name.strip_prefix('\'').and_then(|n| n.strip_suffix('\'')));
        let quoted = bare.is_some();
        let name = bare.unwrap_or(name).trim_matches(is_space);
        if name.is_empty() || name.contains(['"', '\'', '\\', ';', '<', '>']) {
            return None;
        }
        let lower = name.to_ascii_lowercase();
        if !quoted
            && matches!(
                lower.as_str(),
                "system-ui" | "serif" | "sans-serif" | "monospace"
            )
        {
            out.push(lower);
        } else {
            // A family name is the text between commas, its spaces collapsed
            out.push(format!(
                "\"{}\"",
                name.split(is_space)
                    .filter(|w| !w.is_empty())
                    .collect::<Vec<_>>()
                    .join(" ")
            ));
        }
    }
    (!out.is_empty()).then(|| out.join(", "))
}

/// A colour in canonical spelling: `#rrggbb` or `#rrggbbaa`,
/// `color(display-p3 r g b / a)`, or a role's name.
pub fn colour(value: &str, roles: Roles) -> Option<String> {
    let v = value.trim_matches(is_space);
    if let Some(system) = SYSTEM_COLOURS.iter().find(|s| s.eq_ignore_ascii_case(v)) {
        return Some((*system).to_string());
    }
    if let Some(name) = v
        .get(..7)
        .filter(|p| p.eq_ignore_ascii_case("-exact-"))
        .map(|_| &v[7..])
    {
        let name = name.to_ascii_lowercase();
        return roles(&name).then(|| format!("-exact-{name}"));
    }
    let lower = v.to_ascii_lowercase();
    // D19 reads hex, named, rgb(), hsl() and color(display-p3 …), not another function's space
    if let Some(open) = lower.find('(') {
        let name = lower[..open].trim_matches(is_space);
        if !matches!(name, "rgb" | "rgba" | "hsl" | "hsla" | "color") {
            return None;
        }
    }
    match exact_color::parse(v)? {
        exact_color::Parsed::Legacy(c, _) => {
            let alpha = (c.a * 255.0).round().clamp(0.0, 255.0) as u8;
            Some(if alpha == 255 {
                format!("#{:02x}{:02x}{:02x}", c.r, c.g, c.b)
            } else {
                format!("#{:02x}{:02x}{:02x}{:02x}", c.r, c.g, c.b, alpha)
            })
        }
        exact_color::Parsed::Wide(w) if w.space == exact_color::Space::DisplayP3 => Some(format!(
            "color(display-p3 {} {} {} / {})",
            num(w.c[0]),
            num(w.c[1]),
            num(w.c[2]),
            num(w.alpha)
        )),
        _ => None,
    }
}

/// CSS's white space (CSS Syntax 3 §4.2), which HTML's attributes share.
fn is_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r' | '\u{c}')
}

/// Where the number at `v`'s start ends, as CSS Syntax 3 reads a number
/// (§4.3.12): a sign, digits with an optional fraction or a fraction alone,
/// and an optional exponent; 0 when it starts with none.
fn number_end(v: &str) -> usize {
    let b = v.as_bytes();
    let digits = |mut i: usize| {
        while b.get(i).is_some_and(u8::is_ascii_digit) {
            i += 1;
        }
        i
    };
    let start = usize::from(matches!(b.first(), Some(b'+' | b'-')));
    let mut i = digits(start);
    if b.get(i) == Some(&b'.') && b.get(i + 1).is_some_and(u8::is_ascii_digit) {
        i = digits(i + 1);
    }
    if i == start {
        return 0;
    }
    if matches!(b.get(i), Some(b'e' | b'E')) {
        let sign = usize::from(matches!(b.get(i + 1), Some(b'+' | b'-')));
        if b.get(i + 1 + sign).is_some_and(u8::is_ascii_digit) {
            i = digits(i + 1 + sign);
        }
    }
    i
}

/// `v` read as one CSS number, when it is one and finite.
fn number(v: &str) -> Option<f64> {
    if v.is_empty() || number_end(v) != v.len() {
        return None;
    }
    v.parse::<f64>().ok().filter(|n| n.is_finite())
}

/// A number in its shortest spelling to three places.
pub fn num(n: f64) -> String {
    let rounded = (n * 1000.0).round() / 1000.0;
    if rounded == 0.0 {
        return "0".into();
    }
    let mut s = format!("{rounded:.3}");
    while s.ends_with('0') {
        s.pop();
    }
    if s.ends_with('.') {
        s.pop();
    }
    s
}

/// `cssValue(text)` (D19): ASCII letters and digits, U+0020,
/// `# . , % - / ( )` and every character from U+00A0 up, the rest dropped,
/// so data stays inside one declaration's value.
pub fn css_value(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_ascii_alphanumeric() || " #.,%-/()".contains(*c) || u32::from(*c) >= 0xA0)
        .collect()
}

/// `html`, a canonical form, with each colour role in its `style`s (an
/// `-exact-` role or one of CSS's system colours) as `colour` gives it, the
/// colour the app shows as the drag begins (D19), and each declaration of a
/// role `colour` has none for left out, so the destination's own shows. A
/// canonical `style` splits at each `;`, since no value of it holds one.
pub fn resolve_roles(html: &str, colour: &mut dyn FnMut(&str) -> Option<String>) -> String {
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(at) = rest.find(" style=\"") {
        let start = at + " style=\"".len();
        out.push_str(&rest[..start]);
        let end = rest[start..].find('"').map_or(rest.len(), |e| start + e);
        let style = rest[start..end]
            .replace("&quot;", "\"")
            .replace("&#39;", "'")
            .replace("&amp;", "&");
        let mut kept = Vec::new();
        'decls: for decl in style
            .split(';')
            .map(|d| d.trim_matches(is_space))
            .filter(|d| !d.is_empty())
        {
            let Some((name, value)) = decl.split_once(": ") else {
                continue;
            };
            if name == "font-family" {
                kept.push(format!("{decl};"));
                continue;
            }
            let mut words = Vec::new();
            for word in value.split(' ') {
                let role = word.starts_with("-exact-") || SYSTEM_COLOURS.contains(&word);
                match role {
                    true => match colour(word) {
                        Some(c) => words.push(c),
                        None => continue 'decls,
                    },
                    false => words.push(word.to_string()),
                }
            }
            kept.push(format!("{name}: {};", words.join(" ")));
        }
        out.push_str(&super::escape_html(&kept.join(" ")));
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}
