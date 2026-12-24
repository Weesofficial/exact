//! The `animation` shorthand and `@keyframes` bodies, in CSS's grammar.
//!
//! @ref LLP 1055 D5; CSS Animations 1 §3 (`@keyframes`), §4.10 (the shorthand)
//!
//! `animation: <name> || <duration> || <easing> || <delay> || <count> ||
//! <direction> || <fill-mode> || <play-state>, …` — the first time is the
//! duration and the second the delay; a keyword that could belong to another
//! longhand goes there first, and the name is what is left. A keyframes body
//! is `from{r:3;opacity:.5}50%,75%{…}to{…}`, the form Contract's `keyframes`
//! declaration lowers to and the web host emits.

use super::{Animation, AnimationError, Animations, Direction, FillMode, Keyframe, Keyframes};
use crate::easing::Easing;
use crate::parse::{easing, time, ParseError};
use crate::property::{Property, Value};
use crate::transition::TimingFunction;
use crate::word::{self, split_top_level};
use exact_num::Shortest;
use std::fmt::Write as _;

/// A grammar: the value, or why CSS refuses the text.
type Grammar<T> = fn(&str) -> Result<T, ParseError>;

/// The two grammars a link registers.
struct Grammars {
    animations: Grammar<Animations>,
    keyframes: Grammar<Keyframes>,
}

const GRAMMARS: Grammars = Grammars {
    animations: Animations::grammar::<false>,
    keyframes: Keyframes::grammar,
};

/// The grammars, once linked ([`link`]). Only a wasm artifact reads it.
#[cfg(target_arch = "wasm32")]
static LINKED: std::sync::OnceLock<&'static Grammars> = std::sync::OnceLock::new();

/// Link the `animation` shorthand's and `@keyframes`' grammars (LLP 1047
/// D2, linked by use): ~5 KiB of a web core that none of Caltrain, RealWorld
/// or the video player animates with. A web artifact links them when its
/// plan declares keyframes or binds `animation` or `-exact-exit-animation`, and a
/// plan that does so unlinked is refused at boot (D6), so an unlinked
/// artifact never parses one. Native artifacts and the compiler parse
/// without it.
pub fn link() {
    #[cfg(target_arch = "wasm32")]
    let _ = LINKED.set(&GRAMMARS);
}

/// `text` by the grammar `pick` names, on the web once linked.
fn parse_linked<T>(text: &str, pick: fn(&Grammars) -> Grammar<T>) -> Result<T, ParseError> {
    #[cfg(target_arch = "wasm32")]
    return LINKED.get().map_or_else(
        || {
            Err(ParseError::BadShape(
                "CSS animations are not linked into this artifact (LLP 1047 D6)".into(),
            ))
        },
        |grammars| pick(grammars)(text),
    );
    #[cfg(not(target_arch = "wasm32"))]
    pick(&GRAMMARS)(text)
}

impl Animations {
    /// Parse the shorthand. Names stay unresolved (no keyframes) until
    /// [`Animations::resolve`]. On the web, once linked ([`link`]).
    pub fn parse(text: &str) -> Result<Animations, ParseError> {
        parse_linked(text, |g| g.animations)
    }

    /// Keep each shorthand position until the compiler has applied the
    /// longhands. Even an unnamed entry can supply a duration to a new name.
    pub fn parse_for_longhands(text: &str) -> Result<Animations, ParseError> {
        Self::grammar::<true>(text)
    }

    fn grammar<const KEEP_UNNAMED: bool>(text: &str) -> Result<Animations, ParseError> {
        let text = text.trim();
        if text.is_empty() || text.eq_ignore_ascii_case("none") {
            return Ok(Animations::NONE);
        }
        let mut out = Vec::with_capacity(1);
        for decl in split_top_level(text, ',') {
            let decl = decl.trim();
            let mut parts = [""; 8];
            let mut nparts = 0usize;
            for p in split_top_level(decl, ' ').filter(|p| !p.is_empty()) {
                if nparts == 8 {
                    return Err(ParseError::BadShape(format!("`{decl}` has more than eight parts: an animation is a name, a duration, an easing, a delay, an iteration count, a direction, a fill mode and a play state")));
                }
                parts[nparts] = p;
                nparts += 1;
            }
            if nparts == 0 {
                return Err(ParseError::BadShape(format!(
                    "`{text}` has an empty entry: each comma separates two animations"
                )));
            }
            let mut a = Animation::default();
            let mut slots = Slots::default();
            for &part in &parts[..nparts] {
                let delay = slots.times > 0;
                match slots.take(part) {
                    Some(Role::Time) if delay => a.delay = time(part)?,
                    Some(Role::Time) => a.duration = time(part)?,
                    Some(Role::Easing) => a.easing = easing_only(part)?,
                    Some(Role::Count) => a.iterations = count(part).unwrap(),
                    Some(Role::Direction) => a.direction = direction(part).unwrap(),
                    Some(Role::Fill) => a.fill = fill(part).unwrap(),
                    Some(Role::Play) => a.paused = play_state(part).unwrap(),
                    Some(Role::Name) => a.name = held_name(part),
                    None if time(part).is_ok() => {
                        return Err(ParseError::BadShape(format!(
                        "`{decl}` has a third time: an animation takes a duration, then a delay"
                    )))
                    }
                    None if word::time_like(part) => {
                        return Err(ParseError::BadTime(part.to_string()))
                    }
                    None => return Err(ParseError::BadShape(left_over(part, decl, &a.name))),
                }
            }
            a.validate().map_err(ParseError::InvalidAnimation)?;
            if !slots.named || a.name == "none" {
                if !KEEP_UNNAMED {
                    continue;
                }
                a.name = "none".into();
            }
            out.push(a);
        }
        if out.len() > super::MAX_ANIMATIONS {
            return Err(ParseError::InvalidAnimation(AnimationError::TooMany));
        }
        Ok(Animations(out))
    }

    /// Give each entry the keyframes its name resolves to. An entry whose
    /// name matches no rule is dropped: CSS starts no animation for it
    /// (CSS Animations 1 §3). Returns the names dropped.
    pub fn resolve<'k>(
        &mut self,
        mut lookup: impl FnMut(&str) -> Option<&'k Keyframes>,
    ) -> Vec<String> {
        let mut dropped = Vec::new();
        self.0.retain_mut(|a| match lookup(&a.name) {
            Some(k) => {
                a.keyframes = k.clone();
                true
            }
            None => {
                dropped.push(std::mem::take(&mut a.name));
                false
            }
        });
        dropped
    }

    /// The shorthand, every longhand spelled out, as CSS reads it.
    pub fn css(&self) -> String {
        self.css_named(&|a| std::borrow::Cow::Borrowed(&a.name))
    }

    /// [`Animations::css`], each entry naming the rule `name` gives it (a
    /// host's variant of a rule, say).
    pub fn css_named(&self, name: &dyn Fn(&Animation) -> std::borrow::Cow<'_, str>) -> String {
        if self.0.is_empty() {
            return "none".into();
        }
        let mut out = String::with_capacity(self.0.len() * 48);
        for (i, a) in self.0.iter().enumerate() {
            if i > 0 {
                out.push_str(", ");
            }
            let _ = write!(out, "{}s ", Shortest(a.duration));
            write_easing_css(&mut out, &a.easing);
            let _ = write!(out, " {}s ", Shortest(a.delay));
            if a.iterations.is_infinite() {
                out.push_str("infinite");
            } else {
                let _ = write!(out, "{}", Shortest(a.iterations));
            }
            let _ = write!(
                out,
                " {} {} {} ",
                a.direction.name(),
                a.fill.name(),
                if a.paused { "paused" } else { "running" },
            );
            write_css_ident(&mut out, &name(a));
        }
        out
    }
}

/// The eight longhands `animation` sets, in CSS's order.
pub const LONGHANDS: [&str; 8] = [
    "animation-name",
    "animation-duration",
    "animation-timing-function",
    "animation-delay",
    "animation-iteration-count",
    "animation-direction",
    "animation-fill-mode",
    "animation-play-state",
];

impl Animation {
    /// Set one longhand from one item of its list (CSS Animations 1 §4).
    pub fn set_longhand(&mut self, name: &str, value: &str) -> Result<(), ParseError> {
        let value = value.trim();
        let bad = || {
            ParseError::BadValue(match name {
                "animation-name" => format!("`{value}` is not a keyframes name: a name is an identifier other than `initial`, `inherit`, `unset`, `revert`, `revert-layer` and `default`, or a quoted string"),
                "animation-iteration-count" => format!("`{value}` is not an iteration count: a number 0 or more, or `infinite`"),
                "animation-direction" => format!("`{value}` is not a direction: normal, reverse, alternate or alternate-reverse"),
                "animation-fill-mode" => format!("`{value}` is not a fill mode: none, forwards, backwards or both"),
                "animation-play-state" => format!("`{value}` is not a play state: running or paused"),
                _ => format!("`{name}` is not an animation longhand"),
            })
        };
        match name {
            "animation-name" if is_name(value) => self.name = held_name(value),
            "animation-duration" => self.duration = time(value)?,
            "animation-delay" => self.delay = time(value)?,
            "animation-timing-function" => self.easing = easing_only(value)?,
            "animation-iteration-count" => self.iterations = count(value).ok_or_else(bad)?,
            "animation-direction" => self.direction = direction(value).ok_or_else(bad)?,
            "animation-fill-mode" => self.fill = fill(value).ok_or_else(bad)?,
            "animation-play-state" => self.paused = play_state(value).ok_or_else(bad)?,
            _ => return Err(bad()),
        }
        self.validate().map_err(ParseError::InvalidAnimation)
    }
}

impl Keyframes {
    /// Does this scale declaration need separate tracks after resolving percentages?
    pub fn is_scale_pair(value: &str) -> bool {
        keyframe_value(Property::Scale, value).is_ok_and(|v| v.x != v.y)
    }

    /// Parse a keyframes body: `<selectors>{<property>:<value>;…}…`. Keyframes
    /// sharing an offset and timing function merge (a later value wins); the
    /// result is in offset order, stable for equal offsets.
    /// On the web, once linked ([`link`]).
    pub fn parse(text: &str) -> Result<Keyframes, ParseError> {
        parse_linked(text, |g| g.keyframes)
    }

    fn grammar(text: &str) -> Result<Keyframes, ParseError> {
        let mut frames: Vec<Keyframe> = Vec::new();
        let mut rest = text.trim();
        while !rest.is_empty() {
            let open = rest
                .find('{')
                .ok_or_else(|| {
                    ParseError::BadShape(format!("`{rest}` has no `{{`: a keyframe is its selectors, then `{{property: value; …}}`"))
                })?;
            let close = rest[open..]
                .find('}')
                .map(|i| open + i)
                .ok_or_else(|| ParseError::BadShape(format!("`{rest}` has no closing `}}`")))?;
            let selectors = &rest[..open];
            let body = &rest[open + 1..close];
            let mut easing_here = None;
            let decl_cap = body
                .as_bytes()
                .iter()
                .filter(|&&b| b == b';')
                .count()
                .saturating_add(1)
                .min(super::MAX_VALUES);
            let mut values: Vec<(Property, Value)> = Vec::with_capacity(decl_cap);
            let mut dark: Vec<(Property, Value)> = Vec::new();
            for decl in split_top_level(body, ';')
                .map(str::trim)
                .filter(|d| !d.is_empty())
            {
                let (name, value) = decl.split_once(':').ok_or_else(|| {
                    ParseError::BadShape(format!("`{decl}` in a keyframe is not `property: value`"))
                })?;
                let (name, value) = (name.trim(), value.trim());
                if name == "animation-timing-function" {
                    easing_here = Some(easing_only(value)?);
                    continue;
                }
                let property = Property::from_name(name)
                    .filter(|p| *p != Property::Height)
                    .ok_or_else(|| {
                        ParseError::BadValue(format!(
                            "`{name}` is not a property keyframes animate"
                        ))
                    })?;
                let declared = keyframe_values(property, value)?;
                // A later declaration replaces the whole value: every axis
                // of a `font-variation-settings`, both halves of a shadow.
                for &(property, _, _) in declared.as_slice() {
                    values.retain(|(p, _)| *p != property);
                    dark.retain(|(p, _)| *p != property);
                }
                for &(property, light, night) in declared.as_slice() {
                    values.push((property, light));
                    if let Some(night) = night {
                        dark.push((property, night));
                    }
                }
            }
            let mut selector_iter = selectors.split(',').map(str::trim).peekable();
            while let Some(selector) = selector_iter.next() {
                let is_last = selector_iter.peek().is_none();
                let offset = match word::keyword(selector, &["from", "to"]) {
                    Some("from") => 0.0,
                    Some(_) => 1.0,
                    None => selector
                        .strip_suffix('%')
                        .and_then(|n| word::number(n))
                        .filter(|n| (0.0..=100.0).contains(n))
                        .map(|n| n / 100.0)
                        .ok_or_else(|| {
                            ParseError::BadShape(format!("`{selector}` is not a keyframe selector: `from`, `to` or a percentage from 0% to 100%"))
                        })?,
                };
                match frames
                    .iter_mut()
                    .find(|f| f.offset == offset && f.easing == easing_here)
                {
                    Some(frame) => {
                        for (p, _) in &values {
                            frame.values.retain(|(q, _)| q != p);
                            frame.dark.retain(|(q, _)| q != p);
                        }
                        frame.values.extend(values.iter().copied());
                        frame.dark.extend(dark.iter().copied());
                    }
                    None if is_last => {
                        if values.capacity() > values.len().saturating_mul(2) {
                            values.shrink_to_fit();
                        }
                        if dark.capacity() > dark.len().saturating_mul(2) {
                            dark.shrink_to_fit();
                        }
                        frames.push(Keyframe {
                            offset,
                            easing: easing_here.take(),
                            values: std::mem::take(&mut values),
                            dark: std::mem::take(&mut dark),
                        });
                    }
                    None => {
                        let mut v = Vec::with_capacity(values.len());
                        v.extend_from_slice(&values);
                        let mut d = Vec::with_capacity(dark.len());
                        d.extend_from_slice(&dark);
                        frames.push(Keyframe {
                            offset,
                            easing: easing_here.clone(),
                            values: v,
                            dark: d,
                        });
                    }
                }
            }
            rest = rest[close + 1..].trim_start();
        }
        frames.sort_by(|a, b| a.offset.total_cmp(&b.offset));
        let keyframes = Keyframes(frames.into());
        keyframes.validate().map_err(ParseError::InvalidAnimation)?;
        Ok(keyframes)
    }

    /// The body as CSS (percentages, CSS units), for a web host's
    /// `@keyframes name { … }`.
    pub fn css(&self) -> String {
        let mut out = String::with_capacity(self.0.len() * 48);
        for frame in self.0.iter() {
            let _ = write!(out, "{}%{{", Shortest(frame.offset * 100.0));
            if let Some(e) = &frame.easing {
                out.push_str("animation-timing-function:");
                write_easing_css(&mut out, e);
                out.push(';');
            }
            let mut axes_written = false;
            // The shadow's colour is written in its `box-shadow`.
            for &(p, v) in frame
                .values
                .iter()
                .filter(|(p, _)| *p != Property::ShadowColor)
            {
                if p == Property::FontVariationSettings {
                    if !axes_written {
                        axes_written = true;
                        out.push_str("font-variation-settings:");
                        let mut first_axis = true;
                        for &(ap, av) in frame
                            .values
                            .iter()
                            .filter(|(ap, _)| *ap == Property::FontVariationSettings)
                        {
                            if !first_axis {
                                out.push(',');
                            }
                            first_axis = false;
                            write_value_css(&mut out, ap, av);
                        }
                        out.push(';');
                    }
                    continue;
                }
                out.push_str(p.css_name());
                out.push(':');
                let write_colour = |out: &mut String, prop: Property, val: Value| {
                    if let Some((_, night)) = frame.dark.iter().find(|(q, _)| *q == prop) {
                        out.push_str("light-dark(");
                        crate::color::write_css(out, val);
                        out.push_str(", ");
                        crate::color::write_css(out, *night);
                        out.push(')');
                    } else {
                        crate::color::write_css(out, val);
                    }
                };
                match p {
                    p if p.is_color() => write_colour(&mut out, p, v),
                    Property::Scale if v.x != v.y => {
                        let _ = write!(out, "{} {}", Shortest(v.x), Shortest(v.y));
                    }
                    Property::BoxShadow => {
                        let shade = frame
                            .values
                            .iter()
                            .find(|(q, _)| *q == Property::ShadowColor)
                            .map_or(Value::ZERO, |(_, c)| *c);
                        write_value_css(&mut out, p, v);
                        out.push(' ');
                        write_colour(&mut out, Property::ShadowColor, shade);
                    }
                    _ => write_value_css(&mut out, p, v),
                }
                out.push(';');
            }
            out.push('}');
        }
        out
    }
}

/// A property value in CSS, with the unit CSS requires.
pub fn value_css(property: Property, v: Value) -> String {
    let mut out = String::with_capacity(24);
    write_value_css(&mut out, property, v);
    out
}

fn write_value_css(out: &mut String, property: Property, v: Value) {
    match property {
        Property::Translate => {
            let write_axis = |out: &mut String, px: f64, pct: f64| match (px, pct) {
                (_, 0.0) => {
                    let _ = write!(out, "{}px", Shortest(px));
                }
                (0.0, _) => {
                    let _ = write!(out, "{}%", Shortest(pct));
                }
                _ => {
                    let _ = write!(out, "calc({}px + {}%)", Shortest(px), Shortest(pct));
                }
            };
            write_axis(out, v.x, v.z);
            out.push(' ');
            write_axis(out, v.y, v.w);
        }
        Property::Rotate => {
            let _ = write!(out, "{}deg", Shortest(v.x));
        }
        Property::R
        | Property::Height
        | Property::Cx
        | Property::Cy
        | Property::X
        | Property::Y
        | Property::Rx
        | Property::Ry => {
            let _ = write!(out, "{}px", Shortest(v.x));
        }
        Property::Scale | Property::Opacity | Property::StrokeDashoffset | Property::FontWeight => {
            let _ = write!(out, "{}", Shortest(v.x));
        }
        Property::FontStretch => {
            let _ = write!(out, "{}%", Shortest(v.x));
        }
        Property::FontVariationSettings => {
            out.push('"');
            for b in v.axis_tag().to_be_bytes() {
                out.push(char::from(b));
            }
            let _ = write!(out, "\" {}", Shortest(v.x));
        }
        // Offset and blur; the colour is `box-shadow`'s other half.
        Property::BoxShadow => {
            let _ = write!(
                out,
                "{}px {}px {}px",
                Shortest(v.x),
                Shortest(v.y),
                Shortest(v.z)
            );
        }
        Property::Layout => {
            let _ = write!(
                out,
                "{}px {}px {}px {}px",
                Shortest(v.x),
                Shortest(v.y),
                Shortest(v.z),
                Shortest(v.w)
            );
        }
        _ => crate::color::write_css(out, v),
    }
}

/// An easing in CSS.
pub fn easing_css(e: &Easing) -> String {
    let mut out = String::with_capacity(32);
    write_easing_css(&mut out, e);
    out
}

fn write_easing_css(out: &mut String, e: &Easing) {
    match e {
        Easing::Linear => out.push_str("linear"),
        Easing::Ease => out.push_str("ease"),
        Easing::EaseIn => out.push_str("ease-in"),
        Easing::EaseOut => out.push_str("ease-out"),
        Easing::EaseInOut => out.push_str("ease-in-out"),
        Easing::CubicBezier { x1, y1, x2, y2 } => {
            let _ = write!(
                out,
                "cubic-bezier({}, {}, {}, {})",
                Shortest(*x1),
                Shortest(*y1),
                Shortest(*x2),
                Shortest(*y2)
            );
        }
        Easing::Steps { count, position } => {
            let _ = write!(out, "steps({count}, {})", position.name());
        }
        Easing::PiecewiseLinear(stops) => {
            out.push_str("linear(");
            for (i, s) in stops.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                let _ = write!(out, "{} {}%", Shortest(s.output), Shortest(s.input * 100.0));
            }
            out.push(')');
        }
    }
}

fn write_css_ident(out: &mut String, name: &str) {
    if name.is_empty() || !is_name(name) {
        out.push('"');
        for ch in name.chars() {
            if ch == '"' {
                out.push_str("\\\"");
            } else {
                out.push(ch);
            }
        }
        out.push('"');
    } else {
        out.push_str(name);
    }
}

/// What a word of an `animation` shorthand gives (CSS Animations 1 §4.10).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Role {
    /// The duration, then the delay.
    Time,
    /// `animation-timing-function`.
    Easing,
    /// `animation-iteration-count`.
    Count,
    /// `animation-direction`.
    Direction,
    /// `animation-fill-mode`.
    Fill,
    /// `animation-play-state`.
    Play,
    /// `animation-name`: a keyframes name, kept as written.
    Name,
}

/// The parts one animation of a shorthand has been given so far. A word
/// gives the first part still free that it can be, in [`Role`]'s order, so a
/// keyword whose part is given is the name (CSS Animations 1 §4.10). This
/// grammar reads a shorthand with it, and so does the module-scope pass that
/// renames a keyframes name where it is written (contract-syntax's
/// `scope.rs`, LLP 1091 D5): the two cannot read a word differently.
#[derive(Debug, Default, Clone, PartialEq, Eq, Hash)]
pub struct Slots {
    times: u8,
    eased: bool,
    counted: bool,
    directed: bool,
    filled: bool,
    stated: bool,
    named: bool,
}

impl Slots {
    /// The part `word` gives, now taken; `None` where the shorthand is
    /// refused: a third time, a word written as a time that is none
    /// (`1.2.3s`), or a word no free part takes.
    pub fn take(&mut self, word: &str) -> Option<Role> {
        let role = if word::time(word).is_some() {
            Role::Time
        } else if word::time_like(word) {
            return None;
        } else if !self.eased && is_easing(word) {
            Role::Easing
        } else if !self.counted && count(word).is_some() {
            Role::Count
        } else if !self.directed && direction(word).is_some() {
            Role::Direction
        } else if !self.filled && fill(word).is_some() {
            Role::Fill
        } else if !self.stated && play_state(word).is_some() {
            Role::Play
        } else if !self.named && is_name(word) {
            Role::Name
        } else {
            return None;
        };
        self.fill(role).then_some(role)
    }

    /// Give `role`'s part, as a word of that kind would: false when it is
    /// given already, or a time is given a third time.
    pub fn fill(&mut self, role: Role) -> bool {
        let free = |slot: &mut bool| !std::mem::replace(slot, true);
        match role {
            Role::Time => {
                self.times = self.times.saturating_add(1);
                self.times <= 2
            }
            Role::Easing => free(&mut self.eased),
            Role::Count => free(&mut self.counted),
            Role::Direction => free(&mut self.directed),
            Role::Fill => free(&mut self.filled),
            Role::Play => free(&mut self.stated),
            Role::Name => free(&mut self.named),
        }
    }
}

/// Whether `part` is an easing where an animation's goes: an easing keyword
/// or function in any case ([`word::is_easing`]), or `spring()`, which is
/// refused there by name.
pub fn is_easing(part: &str) -> bool {
    word::is_easing(part)
        || part
            .get(..7)
            .is_some_and(|f| f.eq_ignore_ascii_case("spring("))
}

/// A name as an animation holds it: without its quotes, and `none` in any
/// case as `none`.
fn held_name(part: &str) -> String {
    if part.eq_ignore_ascii_case("none") {
        return "none".into();
    }
    part.trim_matches(|c| c == '"' || c == '\'').to_string()
}

/// Why `part` fits no part of the animation `decl` still has free; `name`
/// is the name it has, if any.
fn left_over(part: &str, decl: &str, name: &str) -> String {
    let again = if is_easing(part) {
        "an easing"
    } else if count(part).is_some() {
        "an iteration count"
    } else if direction(part).is_some() {
        "a direction"
    } else if fill(part).is_some() {
        "a fill mode"
    } else if play_state(part).is_some() {
        "a play state"
    } else if is_name(part) {
        return format!(
            "`{decl}` has a second name, `{part}`, beside `{name}`: an animation has one"
        );
    } else {
        return format!("`{part}` in `{decl}` is no part of an animation: a time, an easing, an iteration count, a direction, a fill mode, a play state or a name, which is an identifier other than `initial`, `inherit`, `unset`, `revert`, `revert-layer` and `default`, or a quoted string");
    };
    format!("`{decl}` gives {again} twice, `{part}` the second time: an animation takes one")
}

fn easing_only(part: &str) -> Result<Easing, ParseError> {
    let refused = |e| {
        match e {
        ParseError::BadEasing(_) => ParseError::BadValue(format!(
            "`{part}` is not an easing: linear, ease, ease-in, ease-out, ease-in-out, step-start, step-end, cubic-bezier(), steps() or linear()"
        )),
        e => e,
    }
    };
    match easing(part).map_err(refused)? {
        TimingFunction::Easing(e) => Ok(e),
        TimingFunction::Spring(_) => Err(ParseError::SpringInAnimation(part.to_string())),
    }
}

fn count(part: &str) -> Option<f64> {
    if part.eq_ignore_ascii_case("infinite") {
        return Some(f64::INFINITY);
    }
    word::number(part).filter(|n| *n >= 0.0)
}

fn direction(part: &str) -> Option<Direction> {
    const DIRECTIONS: [&str; 4] = ["normal", "reverse", "alternate", "alternate-reverse"];
    Some(match word::keyword(part, &DIRECTIONS)? {
        "normal" => Direction::Normal,
        "reverse" => Direction::Reverse,
        "alternate" => Direction::Alternate,
        _ => Direction::AlternateReverse,
    })
}

fn fill(part: &str) -> Option<FillMode> {
    const FILLS: [&str; 4] = ["none", "forwards", "backwards", "both"];
    Some(match word::keyword(part, &FILLS)? {
        "none" => FillMode::None,
        "forwards" => FillMode::Forwards,
        "backwards" => FillMode::Backwards,
        _ => FillMode::Both,
    })
}

/// `running` or `paused`, in any case: whether it is paused.
fn play_state(part: &str) -> Option<bool> {
    word::keyword(part, &["running", "paused"]).map(|state| state == "paused")
}

/// A CSS `<custom-ident>` (or a quoted string): not a CSS-wide keyword nor
/// `default`, which CSS also reserves (CSS Values 4 §4.2).
fn is_name(part: &str) -> bool {
    if part.len() >= 2
        && ((part.starts_with('"') && part.ends_with('"'))
            || (part.starts_with('\'') && part.ends_with('\'')))
    {
        return true;
    }
    let mut chars = part.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    let starts = first.is_ascii_alphabetic()
        || first == '_'
        || (first == '-' && part.len() > 1 && !part[1..].starts_with(|c: char| c.is_ascii_digit()));
    starts
        && part
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        && word::keyword(
            part,
            &[
                "initial",
                "inherit",
                "unset",
                "revert",
                "revert-layer",
                "default",
            ],
        )
        .is_none()
}

fn length(value: &str) -> Option<f64> {
    let n = word::strip_unit(value, "px").unwrap_or(value);
    word::number(n)
}

enum ParsedValues {
    One([(Property, Value, Option<Value>); 1]),
    Two([(Property, Value, Option<Value>); 2]),
    Many(Vec<(Property, Value, Option<Value>)>),
}

impl ParsedValues {
    fn as_slice(&self) -> &[(Property, Value, Option<Value>)] {
        match self {
            ParsedValues::One(v) => v,
            ParsedValues::Two(v) => v,
            ParsedValues::Many(v) => v,
        }
    }
}

/// One declaration's values: usually one property's, a `light-dark()`
/// colour's dark value beside it (LLP 1062 D9), and `box-shadow`'s two
/// halves, its geometry and its colour.
fn keyframe_values(property: Property, value: &str) -> Result<ParsedValues, ParseError> {
    let bad = || {
        ParseError::BadValue(format!(
            "`{value}` is not a value `{}` takes",
            property.name()
        ))
    };
    let colour = |text: &str| -> Result<(Value, Option<Value>), ParseError> {
        let text = text.trim();
        if let Some(body) = text
            .strip_prefix("light-dark(")
            .and_then(|b| b.strip_suffix(')'))
        {
            let mut parts = split_top_level(body, ',');
            let (Some(light), Some(night), None) = (parts.next(), parts.next(), parts.next())
            else {
                return Err(bad());
            };
            let light = crate::color::parse(light).ok_or_else(bad)?;
            let night = crate::color::parse(night).ok_or_else(bad)?;
            return Ok((light, Some(night)));
        }
        Ok((crate::color::parse(text).ok_or_else(bad)?, None))
    };
    Ok(match property {
        p if p.is_color() => {
            let (light, night) = colour(value)?;
            ParsedValues::One([(p, light, night)])
        }
        Property::FontVariationSettings => ParsedValues::Many(
            variation_axes(value.trim(), bad)?
                .into_iter()
                .map(|(tag, n)| (property, Value::axis(tag, n), None))
                .collect(),
        ),
        // `none` is CSS's transparent, zero-length shadow, which a shadow
        // interpolates from and to.
        Property::BoxShadow if value.trim().eq_ignore_ascii_case("none") => ParsedValues::Two([
            (Property::BoxShadow, Value::ZERO, None),
            (Property::ShadowColor, Value::ZERO, None),
        ]),
        Property::BoxShadow => {
            // `<x> <y> [<blur>] <colour>`, one outer shadow, the colour last.
            let mut parts = [""; 4];
            let mut nparts = 0usize;
            for p in split_top_level(value.trim(), ' ').filter(|p| !p.is_empty()) {
                if nparts == 4 {
                    return Err(bad());
                }
                parts[nparts] = p;
                nparts += 1;
            }
            let (x, y, blur, color) = match &parts[..nparts] {
                [x, y, color] => (
                    length(x).ok_or_else(bad)?,
                    length(y).ok_or_else(bad)?,
                    0.0,
                    *color,
                ),
                [x, y, blur, color] => {
                    let blur = length(blur).ok_or_else(bad)?;
                    if blur < 0.0 {
                        return Err(bad());
                    }
                    (
                        length(x).ok_or_else(bad)?,
                        length(y).ok_or_else(bad)?,
                        blur,
                        *color,
                    )
                }
                _ => return Err(bad()),
            };
            let (light, night) = colour(color)?;
            ParsedValues::Two([
                (Property::BoxShadow, Value::four(x, y, blur, 0.0), None),
                (Property::ShadowColor, light, night),
            ])
        }
        p => ParsedValues::One([(p, keyframe_value(p, value)?, None)]),
    })
}

fn keyframe_value(property: Property, value: &str) -> Result<Value, ParseError> {
    let bad = || {
        ParseError::BadValue(format!(
            "`{value}` is not a value `{}` takes",
            property.name()
        ))
    };
    Ok(match property {
        // A length or a percentage of the box per axis:
        // lengths in x and y, percentages in z and w.
        Property::Translate => {
            let axis = |part: &str| match part.strip_suffix('%') {
                Some(n) => word::number(n).filter(|n| n.is_finite()).map(|n| (0.0, n)),
                None => length(part).map(|l| (l, 0.0)),
            };
            let mut parts = value.split_whitespace();
            let first = parts.next().ok_or_else(bad)?;
            let second = parts.next();
            if parts.next().is_some() {
                return Err(bad());
            }
            let (x, px) = axis(first).ok_or_else(bad)?;
            let (y, py) = match second {
                Some(y) => axis(y).ok_or_else(bad)?,
                None => (0.0, 0.0),
            };
            Value::four(x, y, px, py)
        }
        Property::Rotate => {
            let n = word::strip_unit(value, "deg").unwrap_or(value);
            Value::scalar(word::number(n).ok_or_else(bad)?)
        }
        Property::Scale => {
            let factor = |s: &str| match s.strip_suffix('%') {
                Some(n) => word::number(n).map(|p| p / 100.0),
                None => word::number(s),
            };
            let mut parts = value.split_ascii_whitespace();
            let x = parts.next().and_then(factor).ok_or_else(bad)?;
            let y = match parts.next() {
                Some(s) if parts.next().is_none() => factor(s).ok_or_else(bad)?,
                Some(_) => return Err(bad()),
                None => x,
            };
            Value::new(x, y)
        }
        Property::Opacity => {
            let v = match value.strip_suffix('%') {
                Some(n) => word::number(n).ok_or_else(bad)? / 100.0,
                None => word::number(value).ok_or_else(bad)?,
            };
            Value::scalar(v)
        }
        Property::StrokeDashoffset
        | Property::R
        | Property::Height
        | Property::Cx
        | Property::Cy
        | Property::X
        | Property::Y
        | Property::Rx
        | Property::Ry => Value::scalar(length(value).ok_or_else(bad)?),
        p if p.is_color() => crate::color::parse(value).ok_or_else(bad)?,
        // CSS Fonts 4 §2.2: a number in [1, 1000] or an absolute keyword;
        // `bolder` and `lighter` are relative to a parent no keyframe has.
        Property::FontWeight => Value::scalar(match word::keyword(value, &["normal", "bold"]) {
            Some("normal") => 400.0,
            Some(_) => 700.0,
            None => word::number(value)
                .filter(|n| (1.0..=1000.0).contains(n))
                .ok_or_else(bad)?,
        }),
        // CSS Fonts 4 §2.4: a non-negative percentage or a keyword.
        Property::FontStretch => {
            let keyword = [
                ("ultra-condensed", 50.0),
                ("extra-condensed", 62.5),
                ("condensed", 75.0),
                ("semi-condensed", 87.5),
                ("normal", 100.0),
                ("semi-expanded", 112.5),
                ("expanded", 125.0),
                ("extra-expanded", 150.0),
                ("ultra-expanded", 200.0),
            ];
            let n = match keyword.iter().find(|(k, _)| value.eq_ignore_ascii_case(k)) {
                Some((_, n)) => *n,
                None => value
                    .strip_suffix('%')
                    .and_then(|n| word::number(n))
                    .filter(|n| *n >= 0.0)
                    .ok_or_else(bad)?,
            };
            Value::scalar(n)
        }
        _ => return Err(bad()),
    })
}

/// A `font-variation-settings` list (CSS Fonts 4 §7.2): a quoted
/// four-character tag (U+0020–U+007E) and a number, comma-separated; a tag
/// named twice keeps its last value in its first place. `normal`, which
/// names no axis, is refused here: a keyframe's axes interpolate one by one
/// with the other keyframes', so each keyframe names the same ones.
/// `malformed` is the refusal of an item that is not an axis.
fn variation_axes(
    value: &str,
    malformed: impl Fn() -> ParseError,
) -> Result<Vec<(u32, f64)>, ParseError> {
    if value.eq_ignore_ascii_case("normal") {
        return Err(ParseError::BadValue("`normal` names no axes, and a keyframe's `font-variation-settings` names the axes it animates: `\"wght\" 400`".into()));
    }
    let axis = |item: &str| -> Option<(u32, f64)> {
        let quote = item.chars().next().filter(|q| *q == '"' || *q == '\'')?;
        let rest = &item[1..];
        let close = rest.find(quote)?;
        let (tag, number) = (&rest[..close], rest[close + 1..].trim());
        if tag.len() != 4 || !tag.bytes().all(|b| (0x20..=0x7e).contains(&b)) {
            return None;
        }
        let number = word::number(number).filter(|n| n.is_finite())?;
        Some((u32::from_be_bytes(tag.as_bytes().try_into().ok()?), number))
    };
    let mut out: Vec<(u32, f64)> = Vec::new();
    for item in value.split(',').map(str::trim) {
        let (tag, number) = axis(item).ok_or_else(&malformed)?;
        if let Some(axis) = out.iter_mut().find(|(t, _)| *t == tag) {
            axis.1 = number;
        } else if out.len() < MAX_AXES {
            out.push((tag, number));
        } else {
            return Err(ParseError::BadValue(format!(
                "`{value}` names more than {MAX_AXES} axes: `font-variation-settings` takes at most {MAX_AXES}"
            )));
        }
    }
    Ok(out)
}

/// The most axes one `font-variation-settings` names, as the kernel's row
/// holds them.
pub const MAX_AXES: usize = 8;
