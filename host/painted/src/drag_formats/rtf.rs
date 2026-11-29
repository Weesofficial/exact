//! A drag's formatted text as "Rich Text Format" (LLP 1094.000 D19, D20):
//! each element and declaration by both D19 tables' RTF columns, the
//! defaults CSS's user-agent sheet and the author's `style` above them. A
//! `px` is three quarters of a point (15 twips, `\fs` 1.5 half points), an
//! `em` the run's size and a `rem` 16 px. Lists are Word 97's
//! (`\listtable`, `\ls`), which AppKit, Word and LibreOffice read as lists,
//! each item also led by its marker as `\listtext` for a reader that does
//! not. A PNG or JPEG picture is a `\pict`; another is left out, journaled.
//! RTF 1.9.1: <https://learn.microsoft.com/openspecs/exchange_server_protocols/ms-oxrtfcp>.

use super::canonical::{parse, El, Node};
use std::fmt::Write as _;

/// A picture's bytes, read when the RTF is made.
pub struct Picture {
    /// The file's bytes, a PNG's or a JPEG's to be carried.
    pub bytes: Vec<u8>,
}

/// `html`, a canonical form, as RTF. `picture` gives a picture's bytes by
/// its entry; `left` hears why a picture the RTF leaves out is left out.
pub fn rtf(
    html: &str,
    picture: &mut dyn FnMut(&str) -> Option<Picture>,
    left: &mut dyn FnMut(String),
) -> String {
    let mut w = Writer {
        fonts: vec!["Segoe UI".into()],
        colours: Vec::new(),
        lists: Vec::new(),
        items: Vec::new(),
        pending_top: 0,
        picture,
        left,
    };
    w.holder(&parse(html), &Run::default(), &Block::default());
    w.finish()
}

/// CSS's body size, 16 px, which a `rem` is.
const BODY: f32 = 16.;
/// Twips a `px`.
const TWIPS: f32 = 15.;

/// What a run's text shows, as its control words.
#[derive(Clone)]
struct Run {
    font: usize,
    size: f32,
    bold: bool,
    italic: bool,
    caps: bool,
    scale: Option<u32>,
    colour: Option<usize>,
    background: Option<usize>,
    highlight: Option<usize>,
    underline: Option<&'static str>,
    line_style: &'static str,
    underline_colour: Option<usize>,
    strike: bool,
    vertical: Option<String>,
    kern: Option<i32>,
    shadow: bool,
    outline: bool,
    pre: bool,
}

impl Default for Run {
    fn default() -> Run {
        Run {
            font: 0,
            size: BODY,
            bold: false,
            italic: false,
            caps: false,
            scale: None,
            colour: None,
            background: None,
            highlight: None,
            underline: None,
            line_style: "\\ul",
            underline_colour: None,
            strike: false,
            vertical: None,
            kern: None,
            shadow: false,
            outline: false,
            pre: false,
        }
    }
}

/// What a paragraph takes from the blocks around it.
#[derive(Clone, Default)]
struct Block {
    align: Option<&'static str>,
    rtl: bool,
    left: i32,
    right: i32,
    indent: i32,
    line: Option<String>,
    tab: Option<i32>,
    hyphens: Option<bool>,
    /// The list it is in: its `\ls` number and nesting level.
    list: Option<(usize, usize)>,
    outline: Option<u8>,
}

/// A paragraph, or a table's row, as it goes into the document.
enum Item {
    Para {
        block: Block,
        runs: String,
        marker: Option<String>,
        top: i32,
        bottom: i32,
        border: Option<String>,
    },
    Raw(String),
}

struct Writer<'a> {
    fonts: Vec<String>,
    colours: Vec<[u8; 3]>,
    /// Each list's `\listtable` entry.
    lists: Vec<String>,
    items: Vec<Item>,
    pending_top: i32,
    picture: &'a mut dyn FnMut(&str) -> Option<Picture>,
    left: &'a mut dyn FnMut(String),
}

const BLOCKS: [&str; 15] = [
    "p",
    "div",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "blockquote",
    "pre",
    "ul",
    "ol",
    "dl",
    "hr",
    "table",
];

impl Writer<'_> {
    /// The content of the top or of an element that holds blocks: each
    /// block in turn, the runs between them a paragraph each.
    fn holder(&mut self, nodes: &[Node], run: &Run, block: &Block) {
        let mut runs: Vec<Node> = Vec::new();
        for node in nodes {
            match node {
                Node::El(el) if BLOCKS.contains(&el.tag.as_str()) => {
                    if !runs.is_empty() {
                        self.paragraph(&std::mem::take(&mut runs), run, block);
                    }
                    self.element(el, run, block);
                }
                _ => runs.push(node.clone()),
            }
        }
        if !runs.is_empty() {
            self.paragraph(&runs, run, block);
        }
    }

    /// A block element: the user-agent sheet's defaults, the author's
    /// `style` above them, then its content.
    fn element(&mut self, el: &El, outer: &Run, outer_block: &Block) {
        let (mut run, mut block) = (outer.clone(), outer_block.clone());
        let em = |run: &Run, n: f32| (run.size * n * TWIPS).round() as i32;
        let (mut top, mut bottom) = (0, 0);
        if let Some((scale, margin)) = heading(&el.tag) {
            run.size = outer.size * scale;
            run.bold = true;
            (top, bottom) = (em(&run, margin), em(&run, margin));
            block.outline = el.tag[1..].parse::<u8>().ok().map(|n| n - 1);
        }
        match el.tag.as_str() {
            "p" | "dl" => (top, bottom) = (em(&run, 1.), em(&run, 1.)),
            "blockquote" => {
                (top, bottom) = (em(&run, 1.), em(&run, 1.));
                block.left += 40 * TWIPS as i32;
            }
            "dd" => block.left += 40 * TWIPS as i32,
            "pre" => {
                (top, bottom) = (em(&run, 1.), em(&run, 1.));
                run.font = self.font("Courier New");
                run.pre = true;
            }
            "ul" | "ol" if outer_block.list.is_none() => {
                (top, bottom) = (em(&run, 1.), em(&run, 1.))
            }
            "hr" => (top, bottom) = (em(&run, 0.5), em(&run, 0.5)),
            _ => {}
        }
        if let Some(dir) = el.attr("dir") {
            block.rtl = dir == "rtl";
        }
        let style = el.style();
        self.apply(&style, &mut run, &mut block, outer.size);
        for (name, value) in &style {
            match *name {
                "margin-top" => top = length(value, &run).map_or(top, |v| (v * TWIPS) as i32),
                "margin-bottom" => {
                    bottom = length(value, &run).map_or(bottom, |v| (v * TWIPS) as i32)
                }
                "margin-left" => {
                    block.left += length(value, &run).map_or(0, |v| (v * TWIPS) as i32)
                }
                "margin-right" => {
                    block.right += length(value, &run).map_or(0, |v| (v * TWIPS) as i32)
                }
                _ => {}
            }
        }
        self.pending_top = self.pending_top.max(top);
        let before = self.items.len();
        match el.tag.as_str() {
            "ul" | "ol" => self.list(el, &run, &block, &style),
            "dl" => {
                for kid in &el.kids {
                    if let Node::El(kid) = kid {
                        self.element(kid, &run, &block);
                    }
                }
            }
            "table" => self.table(el, &run, &block),
            "hr" => {
                let colour = style
                    .iter()
                    .find(|(n, _)| n.ends_with("-color"))
                    .and_then(|(_, v)| self.colour(v));
                let border = format!(
                    "\\brdrb\\brdrs\\brdrw15\\brsp20{}",
                    colour.map_or(String::new(), |c| format!("\\brdrcf{c}"))
                );
                self.items.push(Item::Para {
                    block,
                    runs: String::new(),
                    marker: None,
                    top: std::mem::take(&mut self.pending_top),
                    bottom: 0,
                    border: Some(border),
                });
            }
            "div" | "blockquote" | "dd" | "li" => self.holder(&el.kids, &run, &block),
            _ => self.paragraph(&el.kids, &run, &block),
        }
        match self
            .items
            .get_mut(before..)
            .and_then(|items| items.last_mut())
        {
            Some(Item::Para { bottom: b, .. }) => *b = (*b).max(bottom),
            Some(Item::Raw(_)) => {}
            None => self.pending_top = self.pending_top.max(bottom),
        }
    }

    /// A list as Word 97's: one `\listtable` entry, each item's first
    /// paragraph in it at its level, led by its marker.
    fn list(&mut self, el: &El, run: &Run, outer: &Block, style: &[(&str, &str)]) {
        let level = outer.list.map_or(0, |(_, l)| l + 1);
        let bullets = ["disc", "circle", "square"];
        let kind = style
            .iter()
            .find(|(n, _)| *n == "list-style-type")
            .map(|(_, v)| *v)
            .unwrap_or(if el.tag == "ol" {
                "decimal"
            } else {
                bullets[level.min(2)]
            });
        let start = el
            .attr("start")
            .and_then(|s| s.parse().ok())
            .unwrap_or(1i64);
        self.lists
            .push(list_entry(self.lists.len() + 1, kind, start));
        let ls = self.lists.len();
        let mut block = outer.clone();
        block.left += 40 * TWIPS as i32;
        block.list = Some((ls, level));
        let mut number = start;
        for kid in &el.kids {
            let Node::El(li) = kid else { continue };
            let before = self.items.len();
            let own = li
                .style()
                .into_iter()
                .find(|(n, _)| *n == "list-style-type")
                .map(|(_, v)| v);
            self.element(li, run, &block);
            if self.items.len() == before {
                self.items.push(Item::Para {
                    block: block.clone(),
                    runs: String::new(),
                    marker: None,
                    top: std::mem::take(&mut self.pending_top),
                    bottom: 0,
                    border: None,
                });
            }
            if let Some(Item::Para { marker, .. }) = self.items.get_mut(before) {
                *marker = Some(marker_text(own.unwrap_or(kind), number));
            }
            number += 1;
        }
    }

    /// A table: its caption, centred, above it; its rows in HTML's order,
    /// the head's first and the foot's last; each cell at its place in the
    /// grid, a span merged across (`\clmgf`, `\clmrg`) and down (`\clvmgf`,
    /// `\clvmrg`).
    fn table(&mut self, el: &El, run: &Run, block: &Block) {
        let (mut head, mut body, mut foot) = (Vec::new(), Vec::new(), Vec::new());
        for kid in &el.kids {
            let Node::El(kid) = kid else { continue };
            let rows = || {
                kid.kids.iter().filter_map(|n| match n {
                    Node::El(tr) => Some(tr.clone()),
                    Node::Text(_) => None,
                })
            };
            match kid.tag.as_str() {
                "caption" => {
                    let mut centred = block.clone();
                    centred.align = Some("\\qc");
                    let div = El {
                        tag: "div".into(),
                        attrs: kid.attrs.clone(),
                        kids: kid.kids.clone(),
                    };
                    self.element(&div, run, &centred);
                }
                "thead" => head.extend(rows()),
                "tfoot" => foot.extend(rows()),
                "tbody" => body.extend(rows()),
                _ => body.push(kid.clone()),
            }
        }
        let rows: Vec<El> = head.into_iter().chain(body).chain(foot).collect();
        // Each row's cells by column: the cell that starts there, and how far it spans
        let mut grid: Vec<Vec<Option<(usize, usize, bool)>>> = vec![Vec::new(); rows.len()];
        let mut columns = 0;
        for (r, tr) in rows.iter().enumerate() {
            let mut c = 0;
            for (k, cell) in cells(tr).enumerate() {
                while grid[r].get(c).is_some_and(Option::is_some) {
                    c += 1;
                }
                let span = cell
                    .attr("colspan")
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(1usize)
                    .max(1);
                let down = cell
                    .attr("rowspan")
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(1usize)
                    .clamp(1, rows.len() - r);
                for (row, slots) in grid.iter_mut().enumerate().skip(r).take(down) {
                    if slots.len() < c + span {
                        slots.resize(c + span, None);
                    }
                    for (col, slot) in slots.iter_mut().enumerate().skip(c).take(span) {
                        // A cell's own slot names it; the slots it spans into name it as merged
                        *slot = Some((k, row - r, col > c));
                    }
                }
                c += span;
                columns = columns.max(c);
            }
        }
        // Each column as wide as a one-column cell's `width` says, else an equal share of 6.5 inches
        let mut widths = vec![9360 / columns.max(1) as i32; columns];
        for (r, tr) in rows.iter().enumerate() {
            for (c, slot) in grid[r].iter().enumerate() {
                let Some((k, 0, false)) = slot else { continue };
                let Some(cell) = cells(tr)
                    .nth(*k)
                    .filter(|cell| cell.attr("colspan").is_none_or(|s| s == "1"))
                else {
                    continue;
                };
                let width = cell
                    .style()
                    .into_iter()
                    .find(|(n, _)| *n == "width")
                    .and_then(|(_, v)| length(v, run));
                if let Some(px) = width {
                    widths[c] = (px * TWIPS) as i32;
                }
            }
        }
        let pending = std::mem::take(&mut self.pending_top);
        for r in 0..rows.len() {
            let mut defs = String::from("\\trowd\\trgaph108\\trleft0");
            let mut content = String::new();
            let mut right = 0;
            for (c, width) in widths.iter().enumerate() {
                let slot = grid[r].get(c).copied().flatten();
                // The cell whose slot this is, in this row or one above
                let owner = slot.and_then(|(k, down, _)| cells(&rows[r - down]).nth(k));
                if let Some((_, down, across)) = slot {
                    let wide = owner
                        .and_then(|o| o.attr("colspan"))
                        .is_some_and(|s| s != "1");
                    defs.push_str(match (down > 0, across) {
                        (false, false) if wide => "\\clmgf",
                        (_, true) => "\\clmrg",
                        _ => "",
                    });
                    let tall = owner
                        .and_then(|o| o.attr("rowspan"))
                        .is_some_and(|s| s != "1");
                    defs.push_str(match (tall, down > 0) {
                        (true, false) => "\\clvmgf",
                        (_, true) => "\\clvmrg",
                        _ => "",
                    });
                }
                let mut cell_run = run.clone();
                let mut cell_block = Block {
                    rtl: block.rtl,
                    ..Block::default()
                };
                if let Some(owner) = owner {
                    if owner.tag == "th" {
                        cell_run.bold = true;
                        cell_block.align = Some("\\qc");
                    }
                    defs.push_str(&self.cell_words(owner, &mut cell_run, &mut cell_block));
                }
                right += width;
                let _ = write!(defs, "\\cellx{right}");
                let starts = matches!(slot, Some((_, 0, false)));
                content.push_str(&self.cell(owner.filter(|_| starts), &cell_run, &cell_block));
            }
            self.items
                .push(Item::Raw(format!("{defs}\n{content}\\row\n")));
        }
        self.pending_top = pending;
    }

    /// A cell's own words: its background, borders, padding and vertical
    /// alignment; its other declarations go to its runs and paragraphs.
    fn cell_words(&mut self, cell: &El, run: &mut Run, block: &mut Block) -> String {
        let style = cell.style();
        let size = run.size;
        self.apply(&style, run, block, size);
        run.background = None;
        let mut out = String::new();
        let sides = [("top", "t"), ("left", "l"), ("bottom", "b"), ("right", "r")];
        for (side, letter) in sides {
            let value = |part: &str| {
                style
                    .iter()
                    .find(|(n, _)| *n == format!("border-{side}-{part}"))
                    .map(|(_, v)| *v)
            };
            if let Some(kind) = value("style").filter(|s| *s != "none") {
                let width = value("width").and_then(|v| length(v, run)).unwrap_or(3.);
                let _ = write!(
                    out,
                    "\\clbrdr{letter}{}\\brdrw{}",
                    border_kind(kind),
                    (width * TWIPS) as i32
                );
                if let Some(c) = value("color").and_then(|v| self.colour(v)) {
                    let _ = write!(out, "\\brdrcf{c}");
                }
            }
            if let Some(px) = style
                .iter()
                .find(|(n, _)| *n == format!("padding-{side}"))
                .and_then(|(_, v)| length(v, run))
            {
                let _ = write!(
                    out,
                    "\\clpad{letter}{}\\clpadf{letter}3",
                    (px * TWIPS) as i32
                );
            }
        }
        for (name, value) in &style {
            match *name {
                "background-color" => {
                    if let Some(c) = self.colour(value) {
                        let _ = write!(out, "\\clcbpat{c}");
                    }
                }
                "vertical-align" => out.push_str(match *value {
                    "middle" => "\\clvertalc",
                    "bottom" => "\\clvertalb",
                    _ => "\\clvertalt",
                }),
                _ => {}
            }
        }
        out
    }

    /// A cell's paragraphs, each in the table (`\intbl`), the last ended
    /// by `\cell`; a cell another spans over is empty.
    fn cell(&mut self, cell: Option<&El>, run: &Run, block: &Block) -> String {
        let mut inner = Writer {
            fonts: std::mem::take(&mut self.fonts),
            colours: std::mem::take(&mut self.colours),
            lists: std::mem::take(&mut self.lists),
            items: Vec::new(),
            pending_top: 0,
            picture: &mut *self.picture,
            left: &mut *self.left,
        };
        if let Some(cell) = cell {
            inner.holder(&flatten_tables(&cell.kids), run, block);
        }
        let paragraphs = inner.render_items(true);
        (self.fonts, self.colours, self.lists) = (inner.fonts, inner.colours, inner.lists);
        if paragraphs.is_empty() {
            "\\pard\\intbl\\cell\n".into()
        } else {
            format!(
                "{}\\cell\n",
                paragraphs.strip_suffix("\\par\n").unwrap_or(&paragraphs)
            )
        }
    }

    /// One paragraph of runs. An empty block makes none, as CSS gives it no
    /// line, and its margins pass to the next.
    fn paragraph(&mut self, nodes: &[Node], run: &Run, block: &Block) {
        let mut runs = String::new();
        self.inline(nodes, run, &mut runs);
        if runs.is_empty() {
            return;
        }
        self.items.push(Item::Para {
            block: block.clone(),
            runs,
            marker: None,
            top: std::mem::take(&mut self.pending_top),
            bottom: 0,
            border: None,
        });
    }

    /// Runs and text, each element's defaults and style above what it
    /// holds; each run of text a group of its own words.
    fn inline(&mut self, nodes: &[Node], outer: &Run, out: &mut String) {
        for node in nodes {
            match node {
                Node::Text(text) => {
                    let words = self.run_words(outer);
                    let _ = write!(out, "{{{words} {}}}", escaped(text, outer.pre));
                }
                Node::El(el) => match el.tag.as_str() {
                    "br" => out.push_str("\\line "),
                    "img" => self.picture_of(el, out),
                    tag => {
                        let mut run = outer.clone();
                        match tag {
                            "b" => run.bold = true,
                            "i" => run.italic = true,
                            "u" => run.underline = Some("\\ul"),
                            "s" => run.strike = true,
                            "mark" => {
                                run.highlight = self.colour("#ffff00");
                                run.colour = self.colour("#000000");
                            }
                            "small" => run.size = outer.size * 0.83,
                            "sup" => run.vertical = Some("\\super".into()),
                            "sub" => run.vertical = Some("\\sub".into()),
                            "code" | "kbd" => run.font = self.font("Courier New"),
                            _ => {}
                        }
                        let mut block = Block::default();
                        self.apply(&el.style(), &mut run, &mut block, outer.size);
                        match (tag, el.attr("href")) {
                            ("a", Some(href)) => {
                                let mut result = String::new();
                                self.inline(&el.kids, &run, &mut result);
                                let _ = write!(
                                    out,
                                    "{{\\field{{\\*\\fldinst{{HYPERLINK \"{}\"}}}}{{\\fldrslt{result}}}}}",
                                    link(href)
                                );
                            }
                            _ => self.inline(&el.kids, &run, out),
                        }
                    }
                },
            }
        }
    }

    /// A PNG or JPEG picture as `\pict`, at its own size; another, or one
    /// whose bytes were not read, left out.
    fn picture_of(&mut self, el: &El, out: &mut String) {
        let Some(src) = el.attr("src") else { return };
        let Some(picture) = (self.picture)(src) else {
            return;
        };
        let Some((kind, width, height)) = picture_kind(&picture.bytes) else {
            (self.left)(format!("drag: the picture {src} is neither a PNG nor a JPEG, which RTF carries, so the RTF leaves it out"));
            return;
        };
        let _ = write!(
            out,
            "{{\\pict{kind}\\picw{width}\\pich{height}\\picwgoal{}\\pichgoal{}\n",
            width * TWIPS as u32,
            height * TWIPS as u32
        );
        for chunk in picture.bytes.chunks(64) {
            for b in chunk {
                let _ = write!(out, "{b:02x}");
            }
            out.push('\n');
        }
        out.push('}');
    }

    /// The property table's RTF column, onto a run and its paragraph.
    fn apply(&mut self, style: &[(&str, &str)], run: &mut Run, block: &mut Block, parent: f32) {
        for (name, value) in style {
            match *name {
                "font-family" => {
                    let first = value
                        .split(", ")
                        .next()
                        .unwrap_or_default()
                        .trim_matches('"');
                    let family = match first {
                        "serif" => "Times New Roman",
                        "sans-serif" => "Arial",
                        "monospace" => "Courier New",
                        "system-ui" => "Segoe UI",
                        other => other,
                    };
                    run.font = self.font(family);
                }
                "font-size" => {
                    if let Some(px) = length(
                        value,
                        &Run {
                            size: parent,
                            ..Run::default()
                        },
                    ) {
                        run.size = px;
                    }
                }
                "font-weight" => run.bold = value.parse::<f32>().is_ok_and(|w| w >= 600.),
                "font-style" => run.italic = *value != "normal",
                "font-variant-caps" => run.caps = *value == "small-caps",
                "font-stretch" => {
                    run.scale = value
                        .trim_end_matches('%')
                        .parse::<f32>()
                        .ok()
                        .map(|p| p.round() as u32)
                }
                "color" => run.colour = self.colour(value),
                "background-color" => run.background = self.colour(value),
                "text-decoration-line" => {
                    run.underline = value.contains("underline").then_some(run.line_style);
                    run.strike = value.contains("line-through");
                }
                "text-decoration-style" => {
                    run.line_style = match *value {
                        "double" => "\\uldb",
                        "dotted" => "\\uld",
                        "dashed" => "\\uldash",
                        "wavy" => "\\ulwave",
                        _ => "\\ul",
                    };
                    if run.underline.is_some() {
                        run.underline = Some(run.line_style);
                    }
                }
                "text-decoration-color" => run.underline_colour = self.colour(value),
                "vertical-align" => {
                    run.vertical = match *value {
                        "super" => Some("\\super".into()),
                        "sub" => Some("\\sub".into()),
                        "baseline" => None,
                        other => length(other, run).map(|px| {
                            let half = (px * 1.5).round() as i32;
                            if half >= 0 {
                                format!("\\up{half}")
                            } else {
                                format!("\\dn{}", -half)
                            }
                        }),
                    }
                }
                "letter-spacing" => run.kern = length(value, run).map(|px| (px * TWIPS) as i32),
                "text-shadow" => run.shadow = *value != "none",
                "-webkit-text-stroke-width" => {
                    run.outline = length(value, run).is_some_and(|px| px > 0.)
                }
                "text-align" => {
                    block.align = Some(match *value {
                        "right" => "\\qr",
                        "center" => "\\qc",
                        "justify" => "\\qj",
                        "end" if !block.rtl => "\\qr",
                        "start" if block.rtl => "\\qr",
                        _ => "\\ql",
                    })
                }
                "direction" => block.rtl = *value == "rtl",
                "text-indent" => {
                    block.indent = length(value, run).map_or(0, |px| (px * TWIPS) as i32)
                }
                "line-height" => {
                    block.line = match value.parse::<f32>() {
                        Ok(n) => Some(format!("\\sl{}\\slmult1", (n * 240.).round() as i32)),
                        Err(_) if *value == "normal" => None,
                        Err(_) => length(value, run)
                            .map(|px| format!("\\sl-{}\\slmult0", (px * TWIPS) as i32)),
                    }
                }
                "tab-size" => {
                    // A space is about a third of an em, and three fifths in a monospaced face
                    let space = if run.pre { 0.6 } else { 0.3 };
                    block.tab = match value.parse::<f32>() {
                        Ok(n) => Some((n * run.size * space * TWIPS) as i32),
                        Err(_) => length(value, run).map(|px| (px * TWIPS) as i32),
                    }
                }
                "hyphens" => block.hyphens = Some(*value == "auto"),
                "white-space" => run.pre = *value == "pre",
                _ => {}
            }
        }
    }

    fn run_words(&self, run: &Run) -> String {
        let mut out = format!("\\f{}\\fs{}", run.font, (run.size * 1.5).round() as i32);
        for (on, word) in [
            (run.bold, "\\b"),
            (run.italic, "\\i"),
            (run.caps, "\\scaps"),
            (run.strike, "\\strike"),
            (run.shadow, "\\shad"),
            (run.outline, "\\outl"),
        ] {
            if on {
                out.push_str(word);
            }
        }
        if let Some(u) = run.underline {
            out.push_str(u);
            if let Some(c) = run.underline_colour {
                let _ = write!(out, "\\ulc{c}");
            }
        }
        if let Some(v) = &run.vertical {
            out.push_str(v);
        }
        if let Some(s) = run.scale {
            let _ = write!(out, "\\charscalex{s}");
        }
        if let Some(k) = run.kern {
            let _ = write!(out, "\\expndtw{k}");
        }
        if let Some(c) = run.colour {
            let _ = write!(out, "\\cf{c}");
        }
        if let Some(c) = run.background {
            let _ = write!(out, "\\chcbpat{c}");
        }
        if let Some(c) = run.highlight {
            let _ = write!(out, "\\highlight{c}");
        }
        out
    }

    fn font(&mut self, family: &str) -> usize {
        match self.fonts.iter().position(|f| f == family) {
            Some(at) => at,
            None => {
                self.fonts.push(family.to_string());
                self.fonts.len() - 1
            }
        }
    }

    /// A canonical colour's index in the colour table, 1 up; `#rrggbb[aa]`
    /// as its channels, a Display P3 colour clipped to sRGB.
    fn colour(&mut self, value: &str) -> Option<usize> {
        let rgb = srgb(value)?;
        Some(match self.colours.iter().position(|c| *c == rgb) {
            Some(at) => at + 1,
            None => {
                self.colours.push(rgb);
                self.colours.len()
            }
        })
    }

    /// The items as RTF, each paragraph's spacing the larger of the margins
    /// between it and the one before, as CSS collapses them.
    fn render_items(&mut self, in_cell: bool) -> String {
        let mut out = String::new();
        let mut previous_bottom: Option<i32> = None;
        let count = self.items.len();
        for (at, item) in std::mem::take(&mut self.items).into_iter().enumerate() {
            match item {
                Item::Raw(raw) => {
                    out.push_str(&raw);
                    previous_bottom = None;
                }
                Item::Para {
                    block,
                    runs,
                    marker,
                    top,
                    bottom,
                    border,
                } => {
                    let before = previous_bottom.map_or(0, |b| (top - b).max(0));
                    let after = if at + 1 == count { 0 } else { bottom };
                    previous_bottom = Some(bottom);
                    out.push_str("\\pard");
                    if in_cell {
                        out.push_str("\\intbl");
                    }
                    out.push_str(if block.rtl { "\\rtlpar" } else { "\\ltrpar" });
                    if let Some(a) = block.align {
                        out.push_str(a);
                    }
                    if let Some(level) = block.outline {
                        let _ = write!(out, "\\outlinelevel{level}");
                    }
                    let first = if marker.is_some() { -360 } else { block.indent };
                    let _ = write!(
                        out,
                        "\\li{}\\ri{}\\fi{first}\\sb{before}\\sa{after}",
                        block.left, block.right
                    );
                    if let Some(line) = &block.line {
                        out.push_str(line);
                    }
                    if let Some(tab) = block.tab.filter(|t| *t > 0) {
                        for n in 1..=12 {
                            let _ = write!(out, "\\tx{}", block.left + tab * n);
                        }
                    }
                    if let Some(h) = block.hyphens {
                        out.push_str(if h { "\\hyphpar1" } else { "\\hyphpar0" });
                    }
                    if let Some(border) = &border {
                        out.push_str(border);
                    }
                    if let (Some((ls, level)), Some(marker)) = (block.list, &marker) {
                        let _ = write!(
                            out,
                            "\\ls{ls}\\ilvl{} {{\\listtext {}\\tab}}",
                            level.min(8),
                            escaped(marker, false)
                        );
                    } else {
                        out.push(' ');
                    }
                    out.push_str(&runs);
                    out.push_str("\\par\n");
                }
            }
        }
        out
    }

    fn finish(mut self) -> String {
        let body = self.render_items(false);
        let mut out = String::from("{\\rtf1\\ansi\\ansicpg1252\\deff0\\uc1\n{\\fonttbl");
        for (at, family) in self.fonts.iter().enumerate() {
            let kind = match family.as_str() {
                "Courier New" => "\\fmodern",
                "Times New Roman" => "\\froman",
                _ => "\\fswiss",
            };
            let _ = write!(out, "{{\\f{at}{kind} {};}}", escaped(family, false));
        }
        out.push_str("}\n{\\colortbl;");
        for [r, g, b] in &self.colours {
            let _ = write!(out, "\\red{r}\\green{g}\\blue{b};");
        }
        out.push_str("}\n");
        if !self.lists.is_empty() {
            out.push_str("{\\*\\listtable");
            for list in &self.lists {
                out.push_str(list);
            }
            out.push_str("}\n{\\*\\listoverridetable");
            for n in 1..=self.lists.len() {
                let _ = write!(
                    out,
                    "{{\\listoverride\\listid{n}\\listoverridecount0\\ls{n}}}"
                );
            }
            out.push_str("}\n");
        }
        out.push_str(&body);
        out.push('}');
        out
    }
}

fn heading(tag: &str) -> Option<(f32, f32)> {
    Some(match tag {
        "h1" => (2., 0.67),
        "h2" => (1.5, 0.83),
        "h3" => (1.17, 1.),
        "h4" => (1., 1.33),
        "h5" => (0.83, 1.67),
        "h6" => (0.67, 2.33),
        _ => return None,
    })
}

fn cells(tr: &El) -> impl Iterator<Item = &El> {
    tr.kids.iter().filter_map(|n| match n {
        Node::El(cell) => Some(cell),
        Node::Text(_) => None,
    })
}

/// A table in a cell, which RTF's rows cannot nest without `\itap`, as its
/// cells' content in turn.
fn flatten_tables(nodes: &[Node]) -> Vec<Node> {
    nodes
        .iter()
        .flat_map(|n| match n {
            Node::El(el) if el.tag == "table" => el
                .kids
                .iter()
                .flat_map(|section| match section {
                    Node::El(s) => s.kids.clone(),
                    Node::Text(_) => Vec::new(),
                })
                .flat_map(|row| match row {
                    Node::El(r) if r.tag == "tr" => r.kids.clone(),
                    other => vec![other],
                })
                .map(|cell| match cell {
                    Node::El(c) => Node::El(El {
                        tag: "div".into(),
                        attrs: Vec::new(),
                        kids: c.kids,
                    }),
                    other => other,
                })
                .collect(),
            other => vec![other.clone()],
        })
        .collect()
}

/// A list's `\listtable` entry: one level, its number format, its marker
/// as the level's text, and AppKit's own name for the marker, which its
/// reader takes the list's kind from.
fn list_entry(id: usize, kind: &str, start: i64) -> String {
    let (nfc, text, apple) = match kind {
        "decimal" => (0, "\\'02\\'00.;", "\\{decimal\\}."),
        "lower-alpha" => (4, "\\'02\\'00.;", "\\{lower-alpha\\}."),
        "upper-alpha" => (3, "\\'02\\'00.;", "\\{upper-alpha\\}."),
        "lower-roman" => (2, "\\'02\\'00.;", "\\{lower-roman\\}."),
        "upper-roman" => (1, "\\'02\\'00.;", "\\{upper-roman\\}."),
        "circle" => (23, "\\'01\\u9702 ?;", "\\{circle\\}"),
        "square" => (23, "\\'01\\u9642 ?;", "\\{square\\}"),
        "none" => (255, "\\'00;", ""),
        _ => (23, "\\'01\\u8226 ?;", "\\{disc\\}"),
    };
    let numbers = if nfc == 23 || nfc == 255 { "" } else { "\\'01" };
    format!("{{\\list\\listtemplateid{id}\\listhybrid{{\\listlevel\\levelnfc{nfc}\\levelnfcn{nfc}\\leveljc0\\leveljcn0\\levelfollow0\\levelstartat{start}\\levelspace360\\levelindent0{{\\*\\levelmarker {apple}}}{{\\leveltext\\leveltemplateid{id}{text}}}{{\\levelnumbers{numbers};}}\\fi-360\\li720\\lin720 }}{{\\listname ;}}\\listid{id}}}")
}

/// A list item's marker as its kind writes it.
fn marker_text(kind: &str, n: i64) -> String {
    match kind {
        "decimal" => format!("{n}."),
        "lower-alpha" => format!("{}.", alpha(n).to_lowercase()),
        "upper-alpha" => format!("{}.", alpha(n)),
        "lower-roman" => format!("{}.", roman(n).to_lowercase()),
        "upper-roman" => format!("{}.", roman(n)),
        "circle" => "\u{25e6}".into(),
        "square" => "\u{25aa}".into(),
        "none" => String::new(),
        _ => "\u{2022}".into(),
    }
}

fn alpha(n: i64) -> String {
    if n <= 0 {
        return n.to_string();
    }
    let (mut v, mut out) = (n, Vec::new());
    while v > 0 {
        v -= 1;
        out.push(char::from(b'A' + (v % 26) as u8));
        v /= 26;
    }
    out.iter().rev().collect()
}

fn roman(n: i64) -> String {
    if !(1..4000).contains(&n) {
        return n.to_string();
    }
    let values = [
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ];
    let (mut v, mut out) = (n, String::new());
    for (value, s) in values {
        while v >= value {
            out.push_str(s);
            v -= value;
        }
    }
    out
}

fn border_kind(kind: &str) -> &'static str {
    match kind {
        "double" => "\\brdrdb",
        "dotted" => "\\brdrdot",
        "dashed" => "\\brdrdash",
        _ => "\\brdrs",
    }
}

/// A canonical length in `px`: a `px`, an `em` of the run's size, a `rem`
/// of 16.
fn length(value: &str, run: &Run) -> Option<f32> {
    let number = |s: &str| s.parse::<f32>().ok();
    if let Some(n) = value.strip_suffix("rem") {
        return number(n).map(|n| n * BODY);
    }
    if let Some(n) = value.strip_suffix("em") {
        return number(n).map(|n| n * run.size);
    }
    value.strip_suffix("px").and_then(number)
}

/// A canonical colour's sRGB channels.
fn srgb(value: &str) -> Option<[u8; 3]> {
    if let Some(body) = value
        .strip_prefix("color(display-p3 ")
        .and_then(|b| b.strip_suffix(')'))
    {
        let n: Vec<f64> = body
            .replace("/ ", "")
            .split(' ')
            .filter_map(|v| v.parse().ok())
            .collect();
        let channel = |v: f64| (v.clamp(0., 1.) * 255.).round() as u8;
        let [r, g, b] = [n.first()?, n.get(1)?, n.get(2)?].map(|v| channel(*v));
        let c = exact_color::p3_8_to_srgb(exact_color::Rgba8 { r, g, b, a: 1. });
        return Some([c.r, c.g, c.b]);
    }
    let hex = value.strip_prefix('#')?;
    let byte = |at: usize| u8::from_str_radix(hex.get(at..at + 2)?, 16).ok();
    Some([byte(0)?, byte(2)?, byte(4)?])
}

/// A link for a `HYPERLINK` field, whose instruction quotes it: a `"`, a
/// space and a backslash percent-encoded.
fn link(href: &str) -> String {
    escaped(
        &href
            .replace('%', "%25")
            .replace('"', "%22")
            .replace(' ', "%20")
            .replace('\\', "%5C"),
        false,
    )
}

/// `bytes`' picture kind as RTF names it, and its size in pixels, for a
/// PNG or a JPEG.
fn picture_kind(bytes: &[u8]) -> Option<(&'static str, u32, u32)> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") && bytes.len() >= 24 {
        let be = |at: usize| {
            u32::from_be_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
        };
        return Some(("\\pngblip", be(16), be(20)));
    }
    if !bytes.starts_with(&[0xff, 0xd8]) {
        return None;
    }
    // A JPEG's size is in its first start-of-frame segment
    let mut at = 2;
    while at + 9 < bytes.len() {
        if bytes[at] != 0xff {
            return None;
        }
        let marker = bytes[at + 1];
        let length = usize::from(u16::from_be_bytes([bytes[at + 2], bytes[at + 3]]));
        if (0xc0..=0xcf).contains(&marker) && ![0xc4, 0xc8, 0xcc].contains(&marker) {
            let height = u16::from_be_bytes([bytes[at + 5], bytes[at + 6]]);
            let width = u16::from_be_bytes([bytes[at + 7], bytes[at + 8]]);
            return Some(("\\jpegblip", u32::from(width), u32::from(height)));
        }
        at += 2 + length;
    }
    None
}

/// Text as RTF writes it: `\`, `{` and `}` escaped, a tab `\tab`, a line
/// break `\line` (a `pre`'s newline too), and every character past ASCII
/// as `\uN?`, a signed UTF-16 unit with `?` for a reader that skips it.
fn escaped(text: &str, pre: bool) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\\' | '{' | '}' => {
                out.push('\\');
                out.push(c);
            }
            '\t' => out.push_str("\\tab "),
            '\n' if pre => out.push_str("\\line "),
            '\u{2028}' => out.push_str("\\line "),
            c if c.is_ascii() && !c.is_ascii_control() => out.push(c),
            c if c.is_ascii() => {}
            c => {
                let mut units = [0u16; 2];
                for unit in c.encode_utf16(&mut units) {
                    let _ = write!(out, "\\u{}?", *unit as i16);
                }
            }
        }
    }
    out
}
