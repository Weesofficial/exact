//! Markdown source stays editable at every UTF-16 offset. Parsing can
//! restart after a closing fence or a blank line outside a fence.
use crate::{Decoration, Document};
use exact_markdown as md;
use ropey::{Rope, RopeSlice};
use std::ops::Range;

const CODE: u32 = 0x126553ff;
const GROUP: usize = 32;
/// The longest line that Return parses, and the most text that it parses before the line.
const PARSED: usize = 4096;

#[derive(Clone, Copy)]
pub enum Format {
    Bold,
    Italic,
    Code,
    Strike,
    Link,
    Task,
    ToggleTask,
    Heading(u8),
    Bullet,
    Ordered,
    Quote,
    Indent,
    Outdent,
}

pub(super) struct Formatting {
    pub at: Range<usize>,
    pub text: String,
    pub selection: Range<usize>,
}

fn style(source: &str) -> md::Styled {
    // Reveal all syntax. A hidden delimiter would change TSF hit testing.
    let end = source.encode_utf16().count() as u32;
    md::style(source, Some(md::Range::new(0, end)))
}

// Each rope has one character per hard line. Newlines in blocks mark
// safe restarts. Code lines and table rows can stand alone for layout.
// Keep them with their opener in the block index for structural edits.
const FENCE: char = 'f';
const BODY: char = 'c';
const RULE: char = 'r';
const ROW: char = 't';
// A marker on the next line ends the current block.
const MARKED: char = 'm';

#[derive(Clone, Default)]
pub(super) struct Index {
    blocks: Rope,
    groups: Rope,
}

fn around(index: &Rope, line: usize) -> Range<usize> {
    let i = index.char_to_line(line);
    index.line_to_char(i)..index.line_to_char(i + 1)
}

fn lines(text: &Rope, range: Range<usize>) -> RopeSlice<'_> {
    text.slice(text.line_to_char(range.start)..text.line_to_char(range.end))
}

impl Index {
    fn in_code_or_table(&self, row: usize) -> bool {
        matches!(self.blocks.char(row), BODY | FENCE | ROW | RULE)
            || self.blocks.get_char(row + 1) == Some(RULE)
    }

    fn splice(&mut self, at: Range<usize>, blocks: &str, groups: &str) {
        let start = at.start;
        self.blocks.remove(at.clone());
        self.groups.remove(at);
        self.blocks.insert(start, blocks);
        self.groups.insert(start, groups);
    }

    // A join can form a closer in code or remove the last pipe in a row.
    fn retain_rows(&mut self, text: &Rope, old: Range<usize>, kind: char) -> bool {
        let end = text.len_lines() - (self.blocks.len_chars() - old.end);
        if !self.blocks.slice(old.clone()).chars().all(|c| c == kind) {
            return false;
        }
        let part = lines(text, old.start..end).to_string();
        let size = end - old.start;
        let same = match kind {
            BODY => !md::has_fence_marker(&part),
            _ => part.split('\n').take(size).all(md::continues_table),
        };
        if same && end != old.end {
            self.splice(old, &kind.to_string().repeat(size), &"\n".repeat(size));
        }
        same
    }

    // A split or join within one proven group shifts the suffix without
    // changing its breaks. Recheck new text before trusting either edge.
    fn retain(&mut self, text: &Rope, group: Range<usize>, marked: bool) -> bool {
        let end = text.len_lines() - (self.blocks.len_chars() - group.end);
        let size = end - group.start;
        // Deleting across a fence or table can change the following rows.
        let old = self.blocks.slice(group.clone());
        if size > 2 * GROUP || old.chars().any(|c| matches!(c, FENCE | RULE)) {
            return false;
        }
        let part = lines(text, group.start..end).to_string();
        let last = self.blocks.char(group.end - 1);
        let blank = part.split('\n').take(size).position(md::is_blank_line);
        if blank != (last == '\n').then_some(size - 1) {
            return false;
        }
        let spaces = || " ".repeat(size - 1);
        let marks = if marked {
            marked_breaks(&part, spaces())
        } else if size == group.len() {
            return independent(&part);
        } else {
            independent(&part).then(spaces)
        };
        let Some(marks) = marks else { return false };
        // The last break belongs to the unchanged suffix.
        let before = group.start..group.end - 1;
        if self.blocks.slice(before.clone()) != marks {
            self.splice(before, &marks, &marks.replace(MARKED, "\n"));
        }
        true
    }

    pub fn new(text: &Rope) -> Self {
        let mut index = Self::default();
        index.update(text, (0, 0));
        index
    }

    pub fn update(&mut self, text: &Rope, (first, last): (usize, usize)) {
        let block = around(&self.blocks, first);
        let mut group = around(&self.groups, first);
        if group != block {
            let retained = match self.blocks.char(group.end - 1) {
                FENCE | RULE => false,
                // A closing fence has its own group. Removing it can put every
                // following line in code even when the new line is blank.
                '\n' if group.len() == 1 => false,
                kind @ (BODY | ROW) => self.retain_rows(text, first..last + 1, kind),
                end => {
                    // Adding a pipe on the line after a table can extend it.
                    let prev = group.start.checked_sub(1).map(|i| self.blocks.char(i));
                    let begins = prev == Some(MARKED);
                    let marked = begins || end == MARKED;
                    if marked && last < block.end {
                        // Losing a marker can join the previous block. A
                        // deletion can also span the break before the next.
                        if begins && first == group.start {
                            group.start = around(&self.groups, first - 1).start;
                        }
                        group.end = around(&self.groups, last).end;
                    }
                    !matches!(prev, Some(RULE | ROW))
                        && last < group.end
                        && self.retain(text, group, marked)
                }
            };
            if retained {
                return;
            }
        }

        let start = block.start;
        let mut end = around(&self.blocks, last).end;
        loop {
            let next = text.len_lines() - (self.blocks.len_chars() - end);
            let part = lines(text, start..next);
            let source = part.to_string();
            let breaks = restarts(&source, next - start);
            if next == text.len_lines() || breaks.ends_with('\n') {
                let (blocks, groups) = groups(part, &source, &breaks);
                self.splice(start..end, &blocks, &groups);
                return;
            }
            // A missing separator or a newly open fence can invalidate
            // later breaks. Double the search to bound repeated parsing.
            let probe = (end + (next - start) - 1).min(self.blocks.len_chars() - 1);
            end = around(&self.blocks, probe).end;
        }
    }
}

// A hard break supplies whitespace, which ends a bare URL. Count both
// halves of each actual pair. An unused marker or bracket could still
// match across the break.
fn independent(source: &str) -> bool {
    let mut markers = 0;
    let mut brackets = 0;
    // Between letters or digits an underscore cannot open or close
    // emphasis. A star between spaces has neither flank. A single
    // tilde cannot pair with a strikethrough delimiter.
    for (i, byte) in source.bytes().enumerate() {
        // Slice only at the ASCII markers below, on UTF-8 boundaries.
        let before = || source[..i].chars().next_back().unwrap_or(' ');
        let after = || source[i + 1..].chars().next().unwrap_or(' ');
        match byte {
            b'_' if before().is_alphanumeric() && after().is_alphanumeric() => (),
            b'*' if before().is_whitespace() && after().is_whitespace() => (),
            b'~' if before() != '~' && after() != '~' => (),
            b'[' | b']' => brackets += 1,
            b'`' | b'*' | b'_' | b'~' => markers += 1,
            _ => {}
        }
    }
    // Escapes and angle links stop at a line break. A quote prefix
    // can change which paragraph the next line continues.
    let quoted = source.contains('>') && source.lines().any(|s| s.trim_start().starts_with('>'));
    if quoted || md::has_fence_marker(source) || md::has_table_rule(source) {
        return false;
    }
    if markers == 0 && brackets == 0 && !source.contains("://") {
        return true;
    }
    let parsed = style(source);
    // A URL on a line by itself can become an embed only after a split.
    let embed = |p: &md::Paragraph| p.kind == md::ParagraphKind::Embed;
    if brackets != 2 * parsed.links.len() || parsed.paragraphs.iter().any(embed) {
        return false;
    }
    // Code delimiters include padding spaces. Counting those spaces as
    // markers can conceal an unmatched opener elsewhere in the group.
    let units: Vec<_> = source.encode_utf16().collect();
    let paired = parsed
        .delimiters
        .into_iter()
        .flat_map(|(open, close)| [open, close])
        .flat_map(|r| &units[r.start as usize..r.end as usize])
        .filter(|&&unit| unit != u16::from(b' '))
        .count();
    markers == paired
}

// Inline formatting can cross continuation lines. Only split before
// explicit block markers, which a table or code fence could hide.
fn marked_breaks(source: &str, mut marks: String) -> Option<String> {
    if md::has_fence_marker(source) || md::has_table_rule(source) {
        return None;
    }
    for (i, raw) in source.split_terminator('\n').skip(1).enumerate() {
        if md::starts_marked_block(raw.strip_suffix('\r').unwrap_or(raw)) {
            marks.replace_range(i..i + 1, "m");
        }
    }
    Some(marks)
}

fn groups(text: RopeSlice<'_>, source: &str, breaks: &str) -> (String, String) {
    let mut blocks = breaks.to_owned();
    let mut marks = breaks.to_owned();
    let slice = |lo, hi| &source[text.line_to_byte(lo)..text.line_to_byte(hi)];
    let mut next = 0;
    for block in breaks.split_inclusive(['\n', RULE, ROW]) {
        let start = next;
        next += block.len();
        // Prose ends before a fence or the two-line table header. Keep
        // the header with the last group in case a new pipe moves it.
        let table = block.ends_with(RULE);
        let prose = if table {
            &block[..block.len() - 2]
        } else {
            block.split_once(FENCE).map_or(block, |(before, _)| before)
        };
        if prose.len() <= 2 * GROUP {
            continue;
        }
        let end = start + prose.len();
        let part = slice(start, end);
        // One marker per full chunk bounds a section to less than two
        // chunks. These breaks survive unfinished emphasis while typing.
        let chunks = (start..end).step_by(GROUP);
        let chunk = |i| slice(i, (i + GROUP).min(end));
        let dense = chunks
            .clone()
            .take(prose.len() / GROUP)
            .all(|i| chunk(i).lines().any(md::starts_marked_block));
        if !dense && chunks.clone().all(|i| independent(chunk(i))) {
            for line in chunks.skip(1) {
                marks.replace_range(line - 1..line, "\n");
            }
        } else if let Some(cuts) = marked_breaks(part, prose.to_owned()) {
            blocks.replace_range(start..end, &cuts);
            marks.replace_range(start..end, &cuts);
        }
        if end < next && !table {
            marks.replace_range(end - 1..end, "\n");
        }
    }
    let groups = marks.replace([FENCE, BODY, RULE, ROW, MARKED], "\n");
    (blocks, groups)
}

fn restarts(source: &str, count: usize) -> String {
    use md::SourceLine::*;
    md::source_lines(source)
        .take(count)
        .map(|line| match line {
            Text => ' ',
            Blank | CloseFence => '\n',
            OpenFence => FENCE,
            Code => BODY,
            TableRule => RULE,
            TableRow => ROW,
        })
        .collect()
}

// Join the shared command's edits into one undoable replacement.
fn splice(rope: &Rope, base: usize, edit: md::Edit) -> Option<Formatting> {
    let mut parts = edit.replacements.into_iter();
    let (first, mut text) = parts.next()?;
    let start = base + first.start as usize;
    let mut end = base + first.end as usize;
    for (span, replacement) in parts {
        let from = rope.utf16_cu_to_char(end);
        let to = rope.utf16_cu_to_char(base + span.start as usize);
        text.extend(rope.slice(from..to).chars());
        text.push_str(&replacement);
        end = base + span.end as usize;
    }
    Some(Formatting {
        at: start..end,
        text,
        selection: base + edit.selection.start as usize..base + edit.selection.end as usize,
    })
}

impl Document {
    pub fn with_markdown(mut self) -> Self {
        self.markdown = Some(Index::new(&self.text));
        self
    }

    /// The first line to parse for the block that holds `row`. A list can span the file, so a
    /// long block starts at the first line near enough that surely starts something. A table
    /// row never does, whatever its text looks like.
    fn opening(&self, index: &Index, row: usize) -> usize {
        let text = &self.text;
        let far = text.line_to_byte(row).saturating_sub(PARSED);
        let block = around(&index.blocks, row).start;
        let near = |line: &usize| text.line_to_byte(*line) >= far;
        let mut lines = (block.max(text.byte_to_line(far))..row).filter(near);
        let marked = |line: &usize| {
            let source = crate::content(text.line(*line)).to_string();
            *line == block
                || !index.in_code_or_table(*line)
                    && (index.in_code_or_table(*line - 1)
                        || source.trim_start().starts_with('>')
                        || md::starts_marked_block(&source))
        };
        lines.find(marked).unwrap_or(row)
    }

    /// Split, continue or exit one list item. Other positions use a literal break.
    pub fn list_break(&self) -> Option<(Range<usize>, String)> {
        let index = self.markdown.as_ref()?;
        if self.marked.is_some() || !self.selection.is_empty() {
            return None;
        }
        let caret = self.selection.start;
        let row = self.text.char_to_line(self.text.utf16_cu_to_char(caret));
        if index.in_code_or_table(row) {
            return None;
        }
        let line = crate::content(self.text.line(row));
        let end = self.text.line_to_char(row) + line.len_chars();
        if line.len_bytes() > PARSED
            || self.text.char_to_utf16_cu(end) < caret
            || !md::starts_list_item(&line.to_string())
        {
            return None;
        }
        // A number other than 1 starts no list within a paragraph.
        let first = self.text.line_to_char(self.opening(index, row));
        let start = self.text.char_to_utf16_cu(first);
        let item = self.text.char_to_utf16_cu(self.text.line_to_char(row));
        let source = self.text.slice(first..end).to_string();
        let pos = md::Range::caret((caret - start) as u32);
        let edit = md::edit(&source, pos, md::Command::Newline);
        let Formatting {
            at,
            text,
            selection,
        } = splice(&self.text, start, edit)?;
        if text.is_empty() {
            return (at == (item..caret)).then_some((at, text));
        }
        let inserted = text.encode_utf16().count();
        // The host places the caret at the end of a replacement.
        (text != "\n" && selection.end == at.start + inserted && self.fits(at.len(), inserted))
            .then_some((at, text))
    }

    pub fn markdown(&self) -> Option<Markdown> {
        Some(Markdown {
            index: self.markdown.clone()?,
            text: self.text.clone(),
            lines: 0..0,
            styled: md::Styled::default(),
        })
    }
}

/// A layout pass shares the document's rope and parses each contiguous
/// group of visible lines together, even when layout starts in the middle.
pub struct Markdown {
    index: Index,
    text: Rope,
    lines: Range<usize>,
    styled: md::Styled,
}

/// The heading destinations for one immutable Markdown snapshot.
pub struct Outline {
    text: Rope,
    rows: Vec<(u32, Option<std::num::NonZeroU32>)>,
}

/// Line numbers start at one. Parents are zero-based outline indices.
pub struct Heading<'a> {
    pub line: usize,
    pub level: u8,
    pub caret: usize,
    pub parent: Option<usize>,
    text: RopeSlice<'a>,
}

impl Heading<'_> {
    pub fn title(&self) -> impl Iterator<Item = char> + '_ {
        self.text.chars()
    }
}

impl Outline {
    pub fn len(&self) -> usize {
        self.rows.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// Section containing the UTF-16 caret, including its marker.
    pub fn current(&self, caret: usize) -> Option<usize> {
        let at = self.text.try_utf16_cu_to_char(caret).ok()?;
        let line = self.text.char_to_line(at);
        let end = self.text.line_to_char(line) + crate::content(self.text.line(line)).len_chars();
        self.rows
            .partition_point(|&(start, _)| start as usize <= end)
            .checked_sub(1)
    }

    pub fn heading(&self, item: usize) -> Option<Heading<'_>> {
        let &(start, parent) = self.rows.get(item)?;
        let at = start as usize;
        let line = self.text.char_to_line(at);
        let source = crate::content(self.text.line(line));
        // Three spaces, six hashes and a separator determine the level.
        let (level, _) = md::heading_bytes(source.bytes().take(10))?;
        Some(Heading {
            line: line + 1,
            level,
            caret: self.text.char_to_utf16_cu(at),
            parent: parent.map(|p| p.get() as usize - 1),
            text: source.slice(at - self.text.line_to_char(line)..),
        })
    }
}

impl Markdown {
    fn heading_marker(&self, row: usize, line: RopeSlice<'_>) -> Option<(u8, usize)> {
        if !matches!(line.get_byte(0), Some(b'#' | b' ')) {
            return None;
        }
        let marker = md::heading_bytes(crate::content(line).bytes())?;
        (!self.index.in_code_or_table(row)).then_some(marker)
    }

    /// Build an outline off the UI thread. Retain offsets and parents,
    /// so titles and the rest of the source stay in the shared rope.
    pub fn outline(&self, mut cancelled: impl FnMut() -> bool) -> Option<Outline> {
        let mut rows = Vec::new();
        let mut parents = [None; 6];
        let mut start = 0;
        for (i, line) in self.text.lines().enumerate() {
            if i % 256 == 0 && cancelled() {
                return None;
            }
            if let Some((level, marker)) = self.heading_marker(i, line) {
                let depth = level as usize;
                // Document positions fit in a signed 32-bit UTF-16 offset.
                rows.push(((start + marker) as u32, parents[depth - 1]));
                parents[depth..].fill(std::num::NonZeroU32::new(rows.len() as u32));
            }
            start += line.len_chars();
        }
        Some(Outline {
            text: self.text.clone(),
            rows,
        })
    }

    /// Find the next or previous heading's text in UTF-16 units.
    /// Wrap once, skipping the line containing the caret.
    pub fn heading_from(&self, caret: usize, back: bool) -> Option<usize> {
        let text = &self.text;
        let row = text.char_to_line(text.try_utf16_cu_to_char(caret).ok()?);
        let before = 0..row;
        let after = row + 1..text.len_lines();
        let ranges = if back {
            [before, after]
        } else {
            [after, before]
        };
        for range in ranges {
            let part = lines(text, range.clone());
            let (chunks, mut offset) = if back {
                (
                    part.chunks_at_byte(part.len_bytes()).0.reversed(),
                    text.line_to_byte(range.end),
                )
            } else {
                (part.chunks(), text.line_to_byte(range.start))
            };
            for chunk in chunks {
                if back {
                    offset -= chunk.len();
                }
                // Only look up lines with a possible opening hash.
                let candidate = |(i, _): (usize, &str)| {
                    if i > 0 && !matches!(chunk.as_bytes()[i - 1], b' ' | b'\n') {
                        return None;
                    }
                    let at = offset + i;
                    let n = text.byte_to_line(at);
                    if at - text.line_to_byte(n) > 3 {
                        return None;
                    }
                    let (_, marker) = self.heading_marker(n, text.line(n))?;
                    Some(text.char_to_utf16_cu(text.line_to_char(n)) + marker)
                };
                let mut hashes = chunk.match_indices('#');
                let found = if back {
                    hashes.rev().find_map(candidate)
                } else {
                    hashes.find_map(candidate)
                };
                if found.is_some() {
                    return found;
                }
                if !back {
                    offset += chunk.len();
                }
            }
        }
        None
    }

    // Parse from a known restart without touching the margins.
    #[cfg(windows)]
    pub(super) fn format(&self, at: Range<usize>, format: Format) -> Option<Formatting> {
        let block = |p| {
            let line = self.text.char_to_line(self.text.utf16_cu_to_char(p));
            around(&self.index.blocks, line)
        };
        let range = block(at.start).start..block(at.end).end;
        let base = self
            .text
            .char_to_utf16_cu(self.text.line_to_char(range.start));
        let source = lines(&self.text, range).to_string();
        let command = match format {
            Format::Bold => md::Command::Bold,
            Format::Italic => md::Command::Italic,
            Format::Code => md::Command::Code,
            Format::Strike => md::Command::Strike,
            Format::Link => md::Command::Link(String::new()),
            Format::Task => md::Command::Task,
            Format::ToggleTask => md::Command::ToggleTask,
            Format::Heading(level) => md::Command::Heading(level),
            Format::Bullet => md::Command::Bullet,
            Format::Ordered => md::Command::Ordered,
            Format::Quote => md::Command::Quote,
            Format::Indent => md::Command::Indent,
            Format::Outdent => md::Command::Outdent,
        };
        let local = md::Range::new((at.start - base) as u32, (at.end - base) as u32);
        splice(&self.text, base, md::edit(&source, local, command))
    }

    /// Search the same UTF-16 runs that DirectWrite receives. A caret
    /// uses the style to its right. Hard breaks have no ink.
    pub fn find_style(
        &mut self,
        mut at: Range<usize>,
        present: bool,
        backward: bool,
        style: fn(&Decoration) -> bool,
    ) -> Option<Range<usize>> {
        fn step<I: DoubleEndedIterator>(iter: &mut I, backward: bool) -> Option<I::Item> {
            let next = if backward { I::next_back } else { I::next };
            next(iter)
        }

        let row = |p| self.text.char_to_line(self.text.utf16_cu_to_char(p));
        let caret = at.is_empty();
        let mut rows = row(at.start)..=row(at.clone().last().unwrap_or(at.start));
        while let Some(n) = step(&mut rows, backward) {
            // All markup is visible, so even a heading has a marker
            // span. A parsed group without spans has no style runs.
            if !caret && self.lines.contains(&n) && self.styled.spans.is_empty() {
                continue;
            }
            let mut marks = self.line(n);
            marks.retain(style);
            let base = self.text.char_to_utf16_cu(self.text.line_to_char(n));
            if caret {
                let found = marks.iter().any(|d| d.range.contains(&(at.start - base)));
                return (found == present).then_some(at);
            }
            // A heading's weight covers its inline spans. A color change
            // can also split one continuous style into adjacent ranges.
            marks.dedup_by(|next, prev| {
                if next.range.start > prev.range.end {
                    return false;
                }
                prev.range.end = prev.range.end.max(next.range.end);
                true
            });
            let mut runs = marks.into_iter();
            while let Some(run) = step(&mut runs, backward) {
                let start = at.start.max(base + run.range.start);
                let end = at.end.min(base + run.range.end);
                if start >= end {
                    continue;
                }
                if present {
                    return Some(start..end);
                }
                let gap = if backward {
                    end..std::mem::replace(&mut at.end, start)
                } else {
                    std::mem::replace(&mut at.start, end)..start
                };
                if !gap.is_empty() {
                    return Some(gap);
                }
            }
        }
        (!present && !at.is_empty()).then_some(at)
    }

    pub fn context(&self, line: usize) -> Range<usize> {
        around(&self.index.groups, line)
    }

    pub fn line(&mut self, number: usize) -> Vec<Decoration> {
        let line = crate::content(self.text.line(number));
        if line.len_chars() == 0 {
            return Vec::new();
        }
        let kind = self.index.blocks.char(number);
        if kind == BODY {
            return vec![Decoration {
                range: 0..line.len_utf16_cu(),
                rgba: CODE,
                ..Decoration::default()
            }];
        }
        if !self.lines.contains(&number) {
            self.lines = self.context(number);
            self.styled = if kind == ROW {
                md::style_table_row(&line.to_string())
            } else {
                style(&lines(&self.text, self.lines.clone()).to_string())
            };
        }
        let position = |n| self.text.char_to_utf16_cu(self.text.line_to_char(n));
        let start = position(number) - position(self.lines.start);
        let end = start + line.len_utf16_cu();
        let mut runs = Vec::new();
        let blocks = &self.styled.paragraphs;
        let first = blocks.partition_point(|p| p.range.end as usize <= start);
        if let Some(heading) = blocks.get(first).filter(|p| {
            matches!(p.kind, md::ParagraphKind::Heading(_)) && (p.content as usize) < end
        }) {
            runs.push(Decoration {
                range: (heading.content as usize - start)..end - start,
                rgba: 0x203b60ff,
                bold: true,
                ..Decoration::default()
            });
        }
        let spans = &self.styled.spans;
        let first = spans.partition_point(|s| s.range.end as usize <= start);
        for span in &spans[first..] {
            let lo = start.max(span.range.start as usize);
            let hi = end.min(span.range.end as usize);
            if lo >= hi {
                break;
            }
            let rgba = match span.style {
                s if s & md::MARKER != 0 => 0x596679ff,
                s if s & md::CODE != 0 => CODE,
                s if s & (md::LINK | md::IMAGE) != 0 => 0x1558b2ff,
                _ => 0x713d97ff,
            };
            runs.push(Decoration {
                range: lo - start..hi - start,
                rgba,
                italic: span.style & md::ITALIC != 0,
                strike: span.style & md::STRIKE != 0,
                bold: span.style & md::BOLD != 0,
                #[cfg(feature = "decorations")]
                source: None,
            });
        }
        runs
    }
}
