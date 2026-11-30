//! @ref LLP 1043.000 §3 D6 — Pretext's greedy walker over cached host advances.

use crate::{chrome, finite};
use std::{borrow::Cow, ops::Range};
use unicode_linebreak::{break_property, linebreaks, BreakClass};

/// Fit tolerance added to a requested width before comparing advances.
///
/// Canvas and engine advances are rounded to fractions of a pixel, so a line
/// whose advances sum to at most this far past the offer still fits — the same
/// `lineFitEpsilon` Pretext's engine profile applies (`@chenglou/pretext`
/// `measurement.ts` / `line-break.ts`: 0.005, Safari 1/64).
pub(crate) const FIT_EPSILON: f64 = 0.005;

/// Measure a UTF-8 byte range in the original paragraph, shaped in its context.
/// The caller includes letter spacing and returns a nonnegative finite advance.
/// Collapsible ASCII whitespace is measured as a space, including a tab range;
/// format controls, soft hyphens and zero-width spaces have no ink advance.
/// Where white space is preserved no range holds a carriage return or form feed.
pub trait Measure {
    /// Return the advance of this range in the caller's shaping units.
    fn advance(&mut self, range: Range<usize>) -> f32;
}
impl<F: FnMut(Range<usize>) -> f32> Measure for F {
    fn advance(&mut self, range: Range<usize>) -> f32 {
        self(range)
    }
}

/// CSS `overflow-wrap`; emergency breaks affect min-content only for `Anywhere`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OverflowWrap {
    /// Unbreakable segments overflow a clear line.
    #[default]
    Normal,
    /// Emergency grapheme breaks; intrinsic min-content still uses whole words.
    BreakWord,
    /// Emergency grapheme breaks also reduce intrinsic min-content width.
    Anywhere,
}
/// CSS `white-space`, the shorthand of `white-space-collapse` × `text-wrap-mode`:
/// `normal` is collapse × wrap, `pre-wrap` preserve × wrap, `nowrap` collapse ×
/// nowrap, `pre-line` preserve-breaks × wrap. @ref LLP 1053 §0 G5
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WhiteSpace {
    /// Collapse spaces, tabs, carriage returns and line feeds to one hanging
    /// space. Form feeds and the other Unicode breaks are text, as
    /// [`crate::collapse`] keeps them.
    #[default]
    Normal,
    /// Preserve spaces/tabs and break at segment breaks; trailing spaces hang.
    /// A carriage return or form feed has no advance and no break beside it.
    PreWrap,
    /// Collapse like `normal` with no soft wrap opportunity: one line, however wide.
    Nowrap,
    /// Collapse spaces and tabs like `normal`, but a line feed is a forced
    /// break, and the spaces around it go. As in Chrome, only U+000A is a
    /// segment break: a carriage return is a space, and U+2028 and the other
    /// Unicode breaks are text as under `normal`.
    PreLine,
    /// Preserve like `pre-wrap` with no soft wrap opportunity: each forced
    /// break ends a line and nothing else does; spaces at a line's end are
    /// kept, not hung (CSS Text 3 §4.1.3).
    Pre,
}
impl WhiteSpace {
    /// `white-space-collapse: preserve`: spaces and segment breaks are kept;
    /// otherwise they collapse ([`crate::collapse`] on native engines).
    pub fn preserves(self) -> bool {
        matches!(self, WhiteSpace::PreWrap | WhiteSpace::Pre)
    }
    /// `preserve` or `preserve-breaks`: a segment break is a forced line break.
    pub fn preserves_breaks(self) -> bool {
        matches!(
            self,
            WhiteSpace::PreWrap | WhiteSpace::PreLine | WhiteSpace::Pre
        )
    }
    /// A forced break under this mode: only a line feed, under every mode
    /// that keeps segment breaks, as Chrome renders it. A carriage return,
    /// form feed, NEL, U+2028 or U+2029 never forces one.
    pub fn forces_break(self, ch: char) -> bool {
        self.preserves_breaks() && ch == '\n'
    }
    /// `text-wrap-mode: wrap`: soft wrap opportunities may end a line.
    pub fn wraps(self) -> bool {
        !matches!(self, WhiteSpace::Nowrap | WhiteSpace::Pre)
    }
}
/// Width-independent preparation options; letter spacing belongs to `Measure`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Options {
    /// CSS whitespace policy; defaults to `normal`.
    pub white_space: WhiteSpace,
    /// Emergency breaking policy; defaults to CSS `normal`.
    pub overflow_wrap: OverflowWrap,
    /// Advance of a visible hyphen when a soft-hyphen opportunity is taken.
    pub hyphen_advance: f32,
}
/// A resumable UTF-8 source cursor; begin with `Cursor::default()`.
/// Cursors belong to the `Prepared` that produced them; internal hints avoid searches.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cursor {
    /// Byte offset into the original UTF-8 text, including consumed whitespace.
    pub byte: usize,
    segment: usize,
    atom: usize,
}
/// One line's consumed source range and painted advance.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LineRange {
    /// Inclusive source cursor (leading collapsible whitespace remains owned).
    pub start: Cursor,
    /// Exclusive continuation cursor (hanging spaces and hard breaks are owned).
    pub end: Cursor,
    /// Advance excluding leading/trailing collapsed whitespace and break controls.
    pub width: f32,
    /// A mandatory break ended this line, including a final newline.
    pub hard_break: bool,
    /// Paint a discretionary hyphen after this range; a terminal SHY stays invisible.
    pub hyphenated: bool,
}
#[derive(Clone, Debug)]
struct Atom {
    end: usize,
    prefix: f64,
    space: bool,
}
#[derive(Clone, Debug)]
struct Segment {
    start: usize,
    width: f32,
    space: f32,
    visible: bool,
    hard: bool,
    hyphen: bool,
    atoms: Range<usize>,
}
/// An owned, immutable (`Send + Sync`) paragraph of cached advances and byte offsets.
///
/// Each visible run is measured once (a UAX #14 segment, split around internal
/// collapsed space runs where needed). `normal` collapses spaces, tabs and
/// segment breaks; `pre-wrap` preserves spaces/tabs and breaks at line feeds;
/// `nowrap` collapses like `normal` and never breaks (`overflow-wrap` only
/// applies where wrapping is allowed, so it admits no emergency cut either).
/// A terminal break ends a line without a synthetic empty line.
/// @ref LLP 1043.000 §3 D6 — CSS whitespace processing found in M9 review.
///
/// Emergency modes also eagerly measure each conservative grapheme once, so
/// `next_line` never measures, allocates, or mutates. Partial-word advances sum
/// those cached graphemes; whole words use the caller's whole-segment measurement.
/// This approximation cannot reproduce nonadditive shaping across emergency cuts.
#[derive(Clone, Debug)]
pub struct Prepared {
    segments: Vec<Segment>,
    atoms: Vec<Atom>,
    options: Options,
    len: usize,
    units: usize,
    content_end: usize,
}
impl Prepared {
    /// Accessible advance/segment storage retained by a host's immutable shape.
    /// Excludes allocator overhead and the caller-owned source/shaping.
    pub fn capacity_bytes(&self) -> usize {
        self.segments.capacity() * std::mem::size_of::<Segment>()
            + self.atoms.capacity() * std::mem::size_of::<Atom>()
    }

    /// Prepare Chrome's break opportunities, source offsets and advances.
    pub fn new(text: &str, options: Options, measure: &mut dyn Measure) -> Self {
        Self::with_words(text, options, &[], measure)
    }

    /// [`Prepared::new`], with the word boundaries a host's segmenter found
    /// (ascending UTF-8 byte offsets). The walker has no dictionary: between two
    /// characters of Thai, Lao, Khmer or Myanmar (UAX #14 class SA) these are its
    /// only opportunities, as ICU's dictionaries are the browser's and CoreText's.
    /// Elsewhere they are ignored. Without them an SA run breaks only at spaces.
    pub fn with_words(
        text: &str,
        options: Options,
        words: &[usize],
        measure: &mut dyn Measure,
    ) -> Self {
        let options = Options {
            hyphen_advance: advance(options.hyphen_advance),
            overflow_wrap: if !options.white_space.wraps() {
                OverflowWrap::Normal
            } else {
                options.overflow_wrap
            },
            ..options
        };
        let mut result = Self {
            segments: Vec::new(),
            atoms: Vec::new(),
            options,
            len: text.len(),
            units: 0,
            content_end: 0,
        };
        let preserve = options.white_space.preserves();
        // A forced break only at a line feed. What a line's end drops or hangs
        // is the collapsible whitespace that is left, or, preserved, spaces
        // and tabs with the carriage returns and form feeds among them.
        let forced = |ch| options.white_space.forces_break(ch);
        let whitespace = |ch| {
            if preserve {
                space(ch) || ignored(ch)
            } else {
                collapsible(ch) && !forced(ch)
            }
        };
        let mut start = 0;
        for end in opportunities(text, words, preserve) {
            if end == start {
                continue;
            }
            if inside_cluster(text, end) {
                continue;
            }
            let previous = text[..end].chars().next_back().unwrap();
            // One collapsed whitespace run can cross several boundaries.
            if !preserve
                && whitespace(previous)
                && text[end..].chars().next().is_some_and(whitespace)
            {
                continue;
            }
            let source = &text[start..end];
            let hard = source.chars().next_back().is_some_and(forced);
            let without_break = source.trim_end_matches(forced);
            let without_space = without_break.trim_end_matches(whitespace);
            let hyphen = without_break.ends_with('\u{ad}') && !hard && end < text.len();
            let content = without_space.trim_end_matches(['\u{ad}', '\u{200b}']);
            let content = if preserve {
                content
            } else {
                content.trim_start_matches(whitespace)
            };
            let content_start = if preserve {
                start
            } else {
                start + without_space.len() - without_space.trim_start_matches(whitespace).len()
            };
            let content_end = content_start + content.len();
            let width = if content.is_empty() {
                0.0
            } else {
                if preserve {
                    preserved_advance(text, content_start..content_end, measure)
                } else {
                    collapsed_advance(text, content_start..content_end, measure)
                }
            };
            let trailing = without_space.len();
            let space_width = if trailing == without_break.len() {
                0.0
            } else if preserve {
                preserved_advance(text, start + trailing..start + without_break.len(), measure)
            } else {
                let len = without_break[trailing..].chars().next().unwrap().len_utf8();
                advance(measure.advance(start + trailing..start + trailing + len))
            };
            let atom_start = result.atoms.len();
            if options.overflow_wrap != OverflowWrap::Normal && !content.is_empty() {
                let mut prefix = 0.0;
                for cluster in grapheme_ranges(content) {
                    let range = content_start + cluster.start..content_start + cluster.end;
                    // What Chrome ignores is no atom, or an emergency break
                    // would give it a line: it goes with the cluster after
                    // it, as in Chrome, or the last one before.
                    if preserve && text[range.clone()].chars().all(ignored) {
                        if cluster.end == content.len() {
                            if let Some(atom) = result.atoms[atom_start..].last_mut() {
                                atom.end = range.end;
                            }
                        }
                        continue;
                    }
                    let is_space = text[range.clone()].chars().all(space);
                    prefix += if cluster.start == 0 && cluster.end == content.len() {
                        width as f64
                    } else if preserve {
                        preserved_advance(text, range.clone(), measure) as f64
                    } else if is_space {
                        advance(measure.advance(range.start..range.start + 1)) as f64
                    } else {
                        advance(measure.advance(range.clone())) as f64
                    };
                    result.atoms.push(Atom {
                        end: range.end,
                        prefix,
                        space: is_space,
                    });
                }
            }
            result.units += (result.atoms.len() - atom_start).max(1);
            // Preserved spaces make a line; what Chrome ignores makes none.
            let visible = !content.is_empty()
                || without_space.contains('\u{200b}')
                || (preserve && without_break.contains(|ch| !ignored(ch)));
            if visible || hard {
                result.content_end = result.segments.len() + 1;
            }
            result.segments.push(Segment {
                start,
                width,
                space: space_width,
                hard,
                hyphen,
                visible,
                atoms: atom_start..result.atoms.len(),
            });
            start = end;
        }
        result
    }

    /// Source ink range; trailing hanging spaces carry no ink, leading preserved spaces remain.
    /// A preserved line ends in ink at NEL, U+2028 or U+2029: the walker measures
    /// them as text, so only what it hangs, ignores or breaks at is trimmed.
    pub fn paint_range(&self, text: &str, range: Range<usize>) -> Range<usize> {
        let raw = &text[range.clone()];
        if self.options.white_space.preserves() {
            let trim = |ch| collapsible(ch) || ignored(ch);
            range.start..range.start + raw.trim_end_matches(trim).len()
        } else {
            let trim = collapsible;
            let leading = raw.len() - raw.trim_start_matches(trim).len();
            let start = range.start + leading;
            start..start + raw.trim_matches(trim).len()
        }
    }

    /// Greedily consume one line at `width`; no allocation or measurement.
    /// Negative/NaN widths act as zero; positive infinity requests max-content.
    /// Returns `None` after exhaustion, for only spaces, or an invalid cursor.
    pub fn next_line(&self, start: Cursor, width: f32) -> Option<LineRange> {
        if !self.valid_cursor(start) {
            return None;
        }
        let fit = self.fit(width);
        let mut total = 0.0;
        let mut visible = false;
        let mut best = None;
        let mut fallback = None;
        for i in start.segment..self.segments.len() {
            let segment = &self.segments[i];
            let mut atom = if i == start.segment { start.atom } else { 0 };
            // Emergency continuation may begin at an internal collapsed space.
            // Own those bytes but give them no width at the new line's start.
            while !self.options.white_space.preserves()
                && atom > 0
                && atom < segment.atoms.len()
                && self.atoms[segment.atoms.start + atom].space
            {
                atom += 1;
            }
            let segment_width = self.remaining_width(segment, atom);
            let paint = total + segment_width;
            let end = self.cursor(i + 1, 0);
            let line = LineRange {
                start,
                end,
                width: finite(paint),
                hard_break: segment.hard,
                hyphenated: false,
            };
            if paint > fit && (visible || segment.visible) {
                if let Some(best) = best {
                    return Some(best);
                }
                if let Some(fallback) = fallback {
                    return Some(fallback);
                }
                if self.options.overflow_wrap != OverflowWrap::Normal && !segment.atoms.is_empty() {
                    let first = segment.atoms.start + atom;
                    let base = if atom == 0 {
                        0.0
                    } else {
                        self.atoms[first - 1].prefix
                    };
                    let mut last = first;
                    let mut painted = 0.0;
                    for (j, atom) in (first..).zip(&self.atoms[first..segment.atoms.end]) {
                        let candidate = if atom.space {
                            // A space run hangs, even after an overflowing cluster.
                            painted
                        } else {
                            atom.prefix - base
                        };
                        if j > first && !atom.space && candidate > fit {
                            break;
                        }
                        last = j;
                        painted = candidate;
                    }
                    let consumed = last + 1 - segment.atoms.start;
                    let end = if last + 1 == segment.atoms.end {
                        end
                    } else {
                        self.cursor(i, consumed)
                    };
                    let complete = last + 1 == segment.atoms.end;
                    let hyphenated = complete && segment.hyphen;
                    return Some(LineRange {
                        start,
                        end,
                        width: finite(
                            painted
                                + if hyphenated {
                                    self.options.hyphen_advance as f64
                                } else {
                                    0.0
                                },
                        ),
                        hard_break: complete && segment.hard,
                        hyphenated,
                    });
                }
                return Some(LineRange {
                    width: finite(
                        paint
                            + if segment.hyphen {
                                self.options.hyphen_advance as f64
                            } else {
                                0.0
                            },
                    ),
                    hyphenated: segment.hyphen,
                    ..line
                });
            }
            visible |= segment.visible;
            let ends = LineRange {
                width: finite(paint + self.kept(segment)),
                ..line
            };
            if segment.hard {
                return Some(ends);
            }
            if i + 1 == self.segments.len() {
                return visible.then_some(ends);
            }
            let candidate = LineRange {
                width: finite(
                    paint
                        + if segment.hyphen {
                            self.options.hyphen_advance as f64
                        } else {
                            0.0
                        },
                ),
                hyphenated: segment.hyphen,
                ..line
            };
            if visible {
                fallback = Some(candidate);
                if candidate.width as f64 <= fit {
                    best = Some(candidate);
                }
            }
            total = paint + if visible { segment.space as f64 } else { 0.0 };
        }
        None
    }

    /// Count lines and their largest advance using exactly the streaming walker.
    ///
    /// Under `overflow-wrap: normal` no grapheme atoms exist, so every line
    /// starts and ends on a segment boundary; the arithmetic below then makes
    /// the same break decisions as [`Prepared::next_line`] without cursor or
    /// range bookkeeping — the hot path Pretext's `layout()` optimizes for.
    pub fn line_stats(&self, width: f32) -> (usize, f32) {
        if self.options.overflow_wrap == OverflowWrap::Normal {
            return self.count_and_max(width);
        }
        let mut cursor = Cursor::default();
        let mut count = 0;
        let mut max: f32 = 0.0;
        while let Some(line) = self.next_line(cursor, width) {
            count += 1;
            max = max.max(line.width);
            cursor = line.end;
        }
        (count, max)
    }

    /// Count wrapped lines at `width`, mirroring Pretext's `layout()` helper.
    pub fn count_lines(&self, width: f32) -> usize {
        self.line_stats(width).0
    }

    /// Segment-boundary fast path behind [`Prepared::line_stats`].
    ///
    /// Break decisions match [`Prepared::next_line`] exactly (same fit
    /// tolerance, same best/fallback rule, same hyphen and hard-break handling);
    /// `tests/walker.rs` checks both agree over the corpus and fuzz text.
    fn count_and_max(&self, width: f32) -> (usize, f32) {
        let fit = self.fit(width);
        let hyphen = self.options.hyphen_advance as f64;
        let n = self.segments.len();
        let mut start = 0;
        let mut count = 0;
        let mut max: f32 = 0.0;
        while start < n {
            let mut total = 0.0;
            let mut visible = false;
            let mut best: Option<(usize, f32)> = None;
            let mut fallback: Option<(usize, f32)> = None;
            let mut i = start;
            // Every arm ends past `start` or ends the walk, so this terminates.
            let line: Option<(usize, f32)> = loop {
                let segment = &self.segments[i];
                let paint = total + segment.width as f64;
                if paint > fit && (visible || segment.visible) {
                    if let Some(found) = best {
                        break Some(found);
                    }
                    if let Some(found) = fallback {
                        break Some(found);
                    }
                    break Some((i + 1, hyphenated(paint, segment.hyphen, hyphen)));
                }
                visible |= segment.visible;
                if segment.hard {
                    break Some((i + 1, finite(paint + self.kept(segment))));
                }
                if i + 1 == n {
                    break visible.then_some((n, finite(paint + self.kept(segment))));
                }
                let candidate = hyphenated(paint, segment.hyphen, hyphen);
                if visible {
                    fallback = Some((i + 1, candidate));
                    if candidate as f64 <= fit {
                        best = Some((i + 1, candidate));
                    }
                }
                total = paint + if visible { segment.space as f64 } else { 0.0 };
                i += 1;
            };
            let Some((end, w)) = line else {
                break;
            };
            count += 1;
            max = max.max(w);
            start = end;
        }
        (count, max)
    }
    /// The spaces a line ending in `segment` keeps: `pre` never hangs them.
    fn kept(&self, segment: &Segment) -> f64 {
        if self.options.white_space == WhiteSpace::Pre {
            segment.space as f64
        } else {
            0.0
        }
    }
    /// Max-content width: the widest mandatory-break-delimited line.
    pub fn natural_width(&self) -> f32 {
        self.line_stats(f32::INFINITY).1
    }

    /// Min-content width; only `Anywhere` counts emergency grapheme opportunities,
    /// and `nowrap` has none at all, so its min-content is its max-content.
    pub fn min_content_width(&self) -> f32 {
        if !self.options.white_space.wraps() {
            return self.natural_width();
        }
        let mut max: f32 = 0.0;
        for s in &self.segments {
            if self.options.overflow_wrap == OverflowWrap::Anywhere {
                let mut previous = 0.0;
                for a in &self.atoms[s.atoms.clone()] {
                    if !a.space {
                        max = max.max(finite(a.prefix - previous));
                    }
                    previous = a.prefix;
                }
            } else {
                max = max.max(finite(
                    s.width as f64
                        + if s.hyphen {
                            self.options.hyphen_advance as f64
                        } else {
                            0.0
                        },
                ));
            }
        }
        max
    }
    pub(crate) fn work_units(&self) -> usize {
        self.units
    }
    /// The advance a line may paint before it breaks; `nowrap` never breaks.
    fn fit(&self, width: f32) -> f64 {
        if !self.options.white_space.wraps() {
            return f64::INFINITY;
        }
        (if width.is_nan() { 0.0 } else { width.max(0.0) } as f64) + FIT_EPSILON
    }
    pub(crate) fn has_remaining(&self, cursor: Cursor) -> bool {
        cursor.segment < self.content_end && self.valid_cursor(cursor)
    }
    fn remaining_width(&self, s: &Segment, atom: usize) -> f64 {
        if atom == 0 {
            s.width as f64
        } else {
            self.atoms[s.atoms.end - 1].prefix - self.atoms[s.atoms.start + atom - 1].prefix
        }
    }
    fn cursor(&self, segment: usize, atom: usize) -> Cursor {
        let byte = if segment == self.segments.len() {
            self.len
        } else if atom == 0 {
            self.segments[segment].start
        } else {
            self.atoms[self.segments[segment].atoms.start + atom - 1].end
        };
        Cursor {
            byte,
            segment,
            atom,
        }
    }
    fn valid_cursor(&self, c: Cursor) -> bool {
        c.segment < self.segments.len()
            && c.atom <= self.segments[c.segment].atoms.len()
            && (c.atom == 0 || c.atom < self.segments[c.segment].atoms.len())
            && c == self.cursor(c.segment, c.atom)
    }
}
// UAX can keep spaces inside a segment (e.g. after an opener). Preserve shaping
// of its visible runs while measuring each collapsed whitespace run just once.
fn collapsed_advance(text: &str, range: Range<usize>, measure: &mut dyn Measure) -> f32 {
    let source = &text[range.clone()];
    if !source
        .as_bytes()
        .windows(2)
        .any(|w| w.iter().all(|c| matches!(c, b' ' | b'\t' | b'\n' | b'\r')))
    {
        return advance(measure.advance(range));
    }
    let mut total = 0.0;
    let mut from = range.start;
    let mut chars = source.char_indices().peekable();
    while let Some((offset, ch)) = chars.next() {
        if !collapsible(ch) {
            continue;
        }
        let at = range.start + offset;
        if from < at {
            total += advance(measure.advance(from..at)) as f64;
        }
        total += advance(measure.advance(at..at + ch.len_utf8())) as f64;
        from = at + ch.len_utf8();
        while chars.peek().is_some_and(|(_, ch)| collapsible(*ch)) {
            let (offset, ch) = chars.next().unwrap();
            from = range.start + offset + ch.len_utf8();
        }
    }
    if from < range.end {
        total += advance(measure.advance(from..range.end)) as f64;
    }
    finite(total)
}
/// A preserved range's advance: its carriage returns and form feeds add
/// nothing and are never measured, and the text on either side of one is
/// measured apart, as Chrome shapes it: it neither kerns `A\rV` nor joins
/// the ligature of `f\ri`.
fn preserved_advance(text: &str, range: Range<usize>, measure: &mut dyn Measure) -> f32 {
    if !text[range.clone()].contains(ignored) {
        return advance(measure.advance(range));
    }
    let mut total = 0.0;
    let mut from = range.start;
    for piece in text[range].split(ignored) {
        if !piece.is_empty() {
            total += advance(measure.advance(from..from + piece.len())) as f64;
        }
        from += piece.len() + 1;
    }
    finite(total)
}
/// UTF-16 word boundaries, as `Intl.Segmenter` and `CFStringTokenizer` give
/// them, to the UTF-8 byte offsets [`Prepared::with_words`] takes. A boundary
/// inside a surrogate pair, out of order, or past the end is dropped.
pub fn utf16_words(text: &str, words: impl IntoIterator<Item = usize>) -> Vec<usize> {
    let mut result = Vec::new();
    let (mut byte, mut units, mut chars) = (0, 0, text.chars());
    for word in words {
        while units < word {
            let Some(ch) = chars.next() else { break };
            byte += ch.len_utf8();
            units += ch.len_utf16();
        }
        if units == word && result.last() < Some(&byte) {
            result.push(byte);
        }
    }
    result
}

/// Keep even ordinary UAX opportunities out of conservative clusters
/// (notably a combining mark after an ASCII space or a newer mark).
fn inside_cluster(text: &str, end: usize) -> bool {
    let Some(previous) = text[..end].chars().next_back() else {
        return false;
    };
    !boundary(previous)
        && text[end..].chars().next().is_some_and(|ch| {
            joins_previous(ch, previous)
                && !(complex(ch) && complex(previous))
                // No-break glue after a space or a hyphen starts a piece (UAX #14 LB12a).
                && !(break_property(ch as u32) == BreakClass::NonBreakingGlue
                    && matches!(
                        break_property(previous as u32),
                        BreakClass::Space | BreakClass::After | BreakClass::Hyphen
                    ))
        })
}

/// Where a line may end, as UTF-8 byte offsets, the last `text.len()`: the
/// walker's opportunities, Chrome's (see `opportunities`), outside clusters,
/// for text whose white space collapses.
/// `words` are a host segmenter's boundaries ([`Prepared::with_words`]). A host
/// that breaks lines with its own typesetter takes its opportunities from here.
/// @ref LLP 1043.000 §3 D6 — one source of break/cluster boundaries.
pub fn line_breaks(text: &str, words: &[usize]) -> Vec<usize> {
    let mut result = opportunities(text, words, false);
    result.retain(|&end| end == text.len() || !inside_cluster(text, end));
    result
}

fn complex(ch: char) -> bool {
    break_property(ch as u32) == BreakClass::ComplexContext
}

/// Where a line may start, in the order Blink decides it (`NextBreakablePosition`,
/// `text_break_iterator.cc`): never before a space, always after one, Chromium's
/// table between two Latin-1 characters, and otherwise UAX #14 under CSS
/// `line-break: normal`, where small kana and `ー` (class CJ) break as ideographs,
/// and inside SA runs the host's word boundaries stand in for ICU's dictionaries.
/// The last entry is `text.len()`.
///
/// Of UAX #14's mandatory breaks only a line feed is a segment break in CSS
/// (CSS Text 3 §4.1): a line starts after one and never before it. Chrome 157
/// lays the others out as `tests/it/controls.rs` records. A form feed or
/// vertical tab takes no break on either side but after a space. A carriage
/// return is a space where white space collapses; `preserved`, it and a form
/// feed are ignored, and a space run with one inside ends where its last space
/// does. A line may start after NEL, U+2028 or U+2029, and before one only
/// after a space or another of them.
/// @ref LLP 1043 §4 C — measured against Chrome by `tests/it/corpus.rs`.
fn opportunities(text: &str, words: &[usize], preserved: bool) -> Vec<usize> {
    let starter = |c: char| break_property(c as u32) == BreakClass::ConditionalJapaneseStarter;
    // Swap each CJ character for an ideograph of the same UTF-8 length.
    let normal = if text.chars().any(starter) {
        Cow::Owned(
            text.chars()
                .map(|c| match (starter(c), c.len_utf8()) {
                    (true, 3) => '\u{4e00}',
                    (true, _) => '\u{20000}',
                    _ => c,
                })
                .collect(),
        )
    } else {
        Cow::Borrowed(text)
    };
    let mut uax = linebreaks(&normal).map(|(at, _)| at).peekable();
    let latin1 = |c: char| ('\u{21}'..='\u{ff}').contains(&c);
    let blank = |c: char| space(c) || (!preserved && c == '\r');
    let glue = |c: char| c == '\u{b}' || c == '\u{c}' || (preserved && c == '\r');
    let separator = |c: char| matches!(c, '\u{85}' | '\u{2028}' | '\u{2029}');
    let mut result = Vec::new();
    let mut words = words.iter().copied().peekable();
    let (mut before_before, mut before) = ('\0', None);
    for (at, ch) in text.char_indices() {
        while uax.next_if(|&b| b < at).is_some() {}
        let listed = uax.peek() == Some(&at);
        while words.next_if(|&w| w < at).is_some() {}
        if let Some(previous) = before {
            let open = if previous == '\n' {
                true
            } else if ch == '\n' || blank(ch) {
                false
            } else if glue(ch) {
                // No line starts before an ignored run that only spaces, a
                // line feed or the text's end follow.
                blank(previous)
                    && !(preserved
                        && ignored(ch)
                        && text[at..]
                            .chars()
                            .find(|c| !ignored(*c))
                            .is_none_or(|c| space(c) || c == '\n'))
            } else if glue(previous) {
                false
            } else if blank(previous) || separator(previous) {
                true
            } else if separator(ch) {
                false
            } else if complex(previous) && complex(ch) {
                words.peek() == Some(&at)
            } else if previous == '-' && ch.is_ascii_digit() {
                before_before.is_ascii_alphanumeric()
            } else if latin1(previous) && latin1(ch) && !(previous == '-' && !ch.is_ascii()) {
                chrome::breaks(previous, ch)
            } else {
                numeric_break(text, at, ch).unwrap_or_else(|| {
                    (listed && !word_initial_hyphen(text, at, ch)) || east_asian_break(text, at, ch)
                })
            };
            if open {
                result.push(at);
            }
            before_before = previous;
        }
        before = Some(ch);
    }
    result.push(text.len());
    result
}

/// Breaks Chrome takes that `unicode-linebreak`'s Unicode 15.0 pair table,
/// blind to East_Asian_Width, misses before `ch` at `at`: before a full-width
/// opening bracket after a letter or digit (UAX #14 LB30), and before an opening
/// or after a closing quotation mark between East Asian characters (Unicode 15.1
/// LB19a). Never where either side's class forbids a break.
fn east_asian_break(text: &str, at: usize, ch: char) -> bool {
    use BreakClass::*;
    // The common quotation marks of general category Pi (`«‘‛“‟‹`) and Pf (`»’”›`).
    let initial = |c: char| "\u{ab}\u{2018}\u{201b}\u{201c}\u{201f}\u{2039}".contains(c);
    let last = |c: char| "\u{bb}\u{2019}\u{201d}\u{203a}".contains(c);
    // Rule out by `ch` alone first, so a boundary inside a run of combining
    // marks never walks the run.
    let right = break_property(ch as u32);
    let glued = matches!(
        right,
        ClosePunctuation
            | CloseParenthesis
            | Exclamation
            | InfixSeparator
            | Symbol
            | NonStarter
            | After
            | Hyphen
            | Inseparable
            | NonBreakingGlue
            | WordJoiner
            | ZeroWidthJoiner
            | CombiningMark
    );
    let opening = right == Quotation && initial(ch);
    if glued || !(opening || wide(ch)) {
        return false;
    }
    let Some((start, previous)) = base_before(text, at) else {
        return false;
    };
    let left = break_property(previous as u32);
    let mark = |c: &char| break_property(*c as u32) == CombiningMark;
    !matches!(
        left,
        OpenPunctuation | NonBreakingGlue | WordJoiner | ZeroWidthJoiner | Before
    ) && ((matches!(left, Alphabetic | HebrewLetter | Numeric) && right == OpenPunctuation)
        || (opening
            && wide(previous)
            && text[at + ch.len_utf8()..]
                .chars()
                .find(|c| !mark(c))
                .is_some_and(wide))
        || (left == Quotation
            && last(previous)
            && wide(ch)
            && base_before(text, start).is_some_and(|(_, c)| wide(c))))
}

/// Where Chrome keeps a hyphen that starts a word on the letter after it,
/// which `unicode-linebreak`'s Unicode 15.0 table breaks: `-Привет`, `x –word`
/// (Unicode 16.0 UAX #14 LB20a). The hyphen is `-` or one of class HH, and
/// nothing, a space, tab, line break, zero-width space or no-break glue comes
/// before it.
fn word_initial_hyphen(text: &str, at: usize, ch: char) -> bool {
    use BreakClass::*;
    // Rule out by `ch` alone first, as `east_asian_break` does.
    if !matches!(
        break_property(ch as u32),
        Alphabetic | HebrewLetter | Ambiguous | ComplexContext | Surrogate | Unknown
    ) {
        return false;
    }
    let Some((start, hyphen)) = base_before(text, at) else {
        return false;
    };
    // `-` and Unicode 16.0's unambiguous hyphens (class HH).
    let hyphen = matches!(
        hyphen,
        '-' | '\u{58a}'
            | '\u{5be}'
            | '\u{1400}'
            | '\u{2010}'
            | '\u{2012}'
            | '\u{2013}'
            | '\u{2e17}'
            | '\u{2e40}'
            | '\u{2e5d}'
            | '\u{10ead}'
    );
    hyphen
        && base_before(text, start).is_none_or(|(_, c)| {
            c == '\t'
                || matches!(
                    break_property(c as u32),
                    Mandatory
                        | CarriageReturn
                        | LineFeed
                        | NextLine
                        | Space
                        | ZeroWidthSpace
                        | NonBreakingGlue
                )
        })
}

/// Chrome's answer beside a currency or percent sign where
/// `unicode-linebreak`'s Unicode 15.0 pairs differ from Unicode 15.1 LB25,
/// which keeps a prefix or postfix only with a number: a break after a
/// closing bracket no number comes before (`（税込）|￥`), and after a prefix
/// or postfix before an opening bracket no number follows (`€|(a)`); none
/// after a number's separator (`1,/％`). `None` defers.
fn numeric_break(text: &str, at: usize, ch: char) -> Option<bool> {
    use BreakClass::*;
    let class = |c: char| break_property(c as u32);
    // Rule out by `ch` alone first, as `east_asian_break` does.
    let right = class(ch);
    if !matches!(right, Prefix | Postfix | OpenPunctuation) {
        return None;
    }
    let (start, previous) = base_before(text, at)?;
    let left = class(previous);
    // `NU (NU | SY | IS)*` ends at `end`, marks standing for their base.
    let number_before = |end: usize| {
        text[..end]
            .chars()
            .rev()
            .filter(|&c| class(c) != CombiningMark)
            .take_while(|&c| matches!(class(c), Numeric | Symbol | InfixSeparator))
            .any(|c| class(c) == Numeric)
    };
    match (left, right) {
        (Prefix | Postfix, OpenPunctuation) => Some(
            !text[at + ch.len_utf8()..]
                .chars()
                .find(|&c| class(c) != CombiningMark)
                .is_some_and(|c| class(c) == Numeric),
        ),
        (ClosePunctuation | CloseParenthesis, Prefix | Postfix) => Some(!number_before(start)),
        (Symbol | InfixSeparator, Prefix | Postfix) if number_before(at) => Some(false),
        _ => None,
    }
}

/// The character ending before `end`, where it starts, with a combining mark
/// standing for its base (UAX #14 LB9) or, with none, for a letter (LB10).
fn base_before(text: &str, end: usize) -> Option<(usize, char)> {
    use BreakClass::*;
    let mut chars = text[..end].char_indices().rev();
    let (mut at, mut ch) = chars.next()?;
    while break_property(ch as u32) == CombiningMark {
        match chars.next() {
            Some((i, c))
                if !matches!(
                    break_property(c as u32),
                    Mandatory | CarriageReturn | LineFeed | NextLine | Space | ZeroWidthSpace
                ) =>
            {
                (at, ch) = (i, c)
            }
            _ => return Some((at, 'a')),
        }
    }
    Some((at, ch))
}

/// East_Asian_Width F, W or H.
fn wide(ch: char) -> bool {
    let at = WIDE.partition_point(|&(_, last)| last < ch as u32);
    WIDE.get(at).is_some_and(|&(first, _)| first <= ch as u32)
}
// The runs of East_Asian_Width F, W or H, first and last code point, from
// Unicode 16.0 `EastAsianWidth.txt`. Generated; not edited by hand.
#[rustfmt::skip]
const WIDE: [(u32, u32); 128] = [
    (0x1100, 0x115f), (0x20a9, 0x20a9), (0x231a, 0x231b), (0x2329, 0x232a), (0x23e9, 0x23ec),
    (0x23f0, 0x23f0), (0x23f3, 0x23f3), (0x25fd, 0x25fe), (0x2614, 0x2615), (0x2630, 0x2637),
    (0x2648, 0x2653), (0x267f, 0x267f), (0x268a, 0x268f), (0x2693, 0x2693), (0x26a1, 0x26a1),
    (0x26aa, 0x26ab), (0x26bd, 0x26be), (0x26c4, 0x26c5), (0x26ce, 0x26ce), (0x26d4, 0x26d4),
    (0x26ea, 0x26ea), (0x26f2, 0x26f3), (0x26f5, 0x26f5), (0x26fa, 0x26fa), (0x26fd, 0x26fd),
    (0x2705, 0x2705), (0x270a, 0x270b), (0x2728, 0x2728), (0x274c, 0x274c), (0x274e, 0x274e),
    (0x2753, 0x2755), (0x2757, 0x2757), (0x2795, 0x2797), (0x27b0, 0x27b0), (0x27bf, 0x27bf),
    (0x2b1b, 0x2b1c), (0x2b50, 0x2b50), (0x2b55, 0x2b55), (0x2e80, 0x2e99), (0x2e9b, 0x2ef3),
    (0x2f00, 0x2fd5), (0x2ff0, 0x303e), (0x3041, 0x3096), (0x3099, 0x30ff), (0x3105, 0x312f),
    (0x3131, 0x318e), (0x3190, 0x31e5), (0x31ef, 0x321e), (0x3220, 0x3247), (0x3250, 0xa48c),
    (0xa490, 0xa4c6), (0xa960, 0xa97c), (0xac00, 0xd7a3), (0xf900, 0xfaff), (0xfe10, 0xfe19),
    (0xfe30, 0xfe52), (0xfe54, 0xfe66), (0xfe68, 0xfe6b), (0xff01, 0xffbe), (0xffc2, 0xffc7),
    (0xffca, 0xffcf), (0xffd2, 0xffd7), (0xffda, 0xffdc), (0xffe0, 0xffe6), (0xffe8, 0xffee),
    (0x16fe0, 0x16fe4), (0x16ff0, 0x16ff1), (0x17000, 0x187f7), (0x18800, 0x18cd5),
    (0x18cff, 0x18d08), (0x1aff0, 0x1aff3), (0x1aff5, 0x1affb), (0x1affd, 0x1affe),
    (0x1b000, 0x1b122), (0x1b132, 0x1b132), (0x1b150, 0x1b152), (0x1b155, 0x1b155),
    (0x1b164, 0x1b167), (0x1b170, 0x1b2fb), (0x1d300, 0x1d356), (0x1d360, 0x1d376),
    (0x1f004, 0x1f004), (0x1f0cf, 0x1f0cf), (0x1f18e, 0x1f18e), (0x1f191, 0x1f19a),
    (0x1f200, 0x1f202), (0x1f210, 0x1f23b), (0x1f240, 0x1f248), (0x1f250, 0x1f251),
    (0x1f260, 0x1f265), (0x1f300, 0x1f320), (0x1f32d, 0x1f335), (0x1f337, 0x1f37c),
    (0x1f37e, 0x1f393), (0x1f3a0, 0x1f3ca), (0x1f3cf, 0x1f3d3), (0x1f3e0, 0x1f3f0),
    (0x1f3f4, 0x1f3f4), (0x1f3f8, 0x1f43e), (0x1f440, 0x1f440), (0x1f442, 0x1f4fc),
    (0x1f4ff, 0x1f53d), (0x1f54b, 0x1f54e), (0x1f550, 0x1f567), (0x1f57a, 0x1f57a),
    (0x1f595, 0x1f596), (0x1f5a4, 0x1f5a4), (0x1f5fb, 0x1f64f), (0x1f680, 0x1f6c5),
    (0x1f6cc, 0x1f6cc), (0x1f6d0, 0x1f6d2), (0x1f6d5, 0x1f6d7), (0x1f6dc, 0x1f6df),
    (0x1f6eb, 0x1f6ec), (0x1f6f4, 0x1f6fc), (0x1f7e0, 0x1f7eb), (0x1f7f0, 0x1f7f0),
    (0x1f90c, 0x1f93a), (0x1f93c, 0x1f945), (0x1f947, 0x1f9ff), (0x1fa70, 0x1fa7c),
    (0x1fa80, 0x1fa89), (0x1fa8f, 0x1fac6), (0x1face, 0x1fadc), (0x1fadf, 0x1fae9),
    (0x1faf0, 0x1faf8), (0x20000, 0x2fffd), (0x30000, 0x3fffd),
];
fn advance(n: f32) -> f32 {
    if n.is_finite() {
        n.max(0.0)
    } else {
        0.0
    }
}
/// A candidate line width, adding the visible hyphen when a soft-hyphen
/// opportunity ends the line — shared by both walk paths.
fn hyphenated(paint: f64, hyphen: bool, hyphen_advance: f64) -> f32 {
    finite(paint + if hyphen { hyphen_advance } else { 0.0 })
}
fn space(ch: char) -> bool {
    matches!(ch, ' ' | '\t')
}
/// What CSS collapses outside `pre` and `pre-wrap`: the set
/// [`crate::collapse`] removes before shaping.
fn collapsible(ch: char) -> bool {
    matches!(ch, ' ' | '\t' | '\n' | '\r')
}
/// What Chrome ignores where white space is preserved: no advance, no break.
fn ignored(ch: char) -> bool {
    matches!(ch, '\r' | '\u{c}')
}
/// What no cluster continues across: Chrome starts a line at a mark after one.
fn boundary(ch: char) -> bool {
    matches!(ch, '\n' | '\r' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

// Small conservative rule using the already-linked UAX table. An SA run is
// glued as a whole (no dictionary segmentation), but only to SA before it: a
// space or zero-width space still separates Thai, Khmer or Myanmar words.
// GL includes several spacing marks.
// Unknown code points are conservatively glued, covering marks newer than the
// dependency's Unicode table; Tibetan U+0F7F is a spacing mark with class BA.
// UTF-8 Rust chars cannot contain either surrogate half. Emoji modifiers/tags,
// regional pairs, ZWJ on either side, and virama continuations stay attached.
fn joins_previous(ch: char, previous: char) -> bool {
    let class = break_property(ch as u32);
    matches!(
        class,
        BreakClass::CombiningMark
            | BreakClass::ZeroWidthJoiner
            | BreakClass::NonBreakingGlue
            | BreakClass::Unknown
    ) || (class == BreakClass::ComplexContext
        && matches!(
            break_property(previous as u32),
            BreakClass::ComplexContext | BreakClass::CombiningMark
        ))
        || previous == '\u{200d}'
        || matches!(ch as u32, 0x0f7f | 0xfe00..=0xfe0f | 0xe0100..=0xe01ef | 0x1f3fb..=0x1f3ff | 0xe0020..=0xe007f)
        || matches!(
            previous as u32,
            0x094d | 0x09cd | 0x0a4d | 0x0acd | 0x0b4d | 0x0bcd | 0x0c4d | 0x0ccd | 0x0d4d | 0x0dca
        )
}

/// Conservative grapheme ranges used by emergency breaking and host spacing.
/// Uses the walker's UAX table, including emoji ZWJ, flags and Indic joins;
/// hosts must not substitute a different segmenter's boundaries.
/// @ref LLP 1043.000 §3 D6 — one source of break/cluster boundaries.
pub fn grapheme_ranges(text: &str) -> impl Iterator<Item = Range<usize>> + '_ {
    let mut chars = text.char_indices().peekable();
    std::iter::from_fn(move || {
        let (start, mut previous) = chars.next()?;
        let mut regional = usize::from(matches!(previous as u32, 0x1f1e6..=0x1f1ff));
        while let Some(&(_, ch)) = chars.peek() {
            let regional_here = matches!(ch as u32, 0x1f1e6..=0x1f1ff);
            if !joins_previous(ch, previous)
                && !(regional_here && regional % 2 == 1)
                && !(space(ch) && space(previous))
            {
                break;
            }
            chars.next();
            regional = if regional_here { regional + 1 } else { 0 };
            previous = ch;
        }
        Some(start..chars.peek().map_or(text.len(), |(at, _)| *at))
    })
}
