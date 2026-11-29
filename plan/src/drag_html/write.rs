//! The canonical form as it is written (LLP 1094.000 D19, "The commit" and
//! "The canonical form"): the admitted tree, whitespace collapsed as
//! `white-space: normal` lays it out, runs beside a block given a `div` of
//! their own, and each element's attributes in one order.

use super::tags::{Attr, Tag};
use super::{escape_html, is_space, push_escaped};

/// The admitted elements and text, built as the tokens come.
#[derive(Default)]
pub(super) struct Tree {
    root: Vec<Node>,
    open: Vec<El>,
    pub(super) refused: Vec<String>,
}

enum Node {
    Text(String),
    El(El),
}

struct El {
    tag: Tag,
    attrs: Vec<(Attr, String)>,
    /// Whether its tags are written: a refused link keeps only its text.
    keep: bool,
    kids: Vec<Node>,
}

/// The most columns a table's row holds (D19's bounds).
const COLUMNS: i64 = 1_000;

impl Tree {
    fn kids(&mut self) -> &mut Vec<Node> {
        match self.open.last_mut() {
            Some(el) => &mut el.kids,
            None => &mut self.root,
        }
    }

    pub(super) fn text(&mut self, text: String) {
        self.kids().push(Node::Text(text));
    }

    /// An element's start; a refused picture is left out.
    pub(super) fn open(&mut self, tag: Tag, mut attrs: Vec<(Attr, String)>, keep: bool) {
        attrs.sort_by_key(|(a, _)| *a);
        let el = El {
            tag,
            attrs,
            keep,
            kids: Vec::new(),
        };
        if !tag.void() {
            self.open.push(el);
        } else if keep {
            self.kids().push(Node::El(el));
        }
    }

    pub(super) fn close(&mut self, _tag: Tag) {
        let el = self.open.pop().expect("the nesting rules matched it");
        self.kids().push(Node::El(el));
    }

    pub(super) fn finish(mut self) -> (String, Vec<String>) {
        let root = std::mem::take(&mut self.root);
        let mut writer = Writer {
            out: String::new(),
            refused: self.refused,
            columns_refused: false,
        };
        writer.blocks(&root, true, false);
        (writer.out, writer.refused)
    }
}

struct Writer {
    out: String,
    refused: Vec<String>,
    columns_refused: bool,
}

impl Writer {
    /// The content of the top or of an element that holds blocks: runs
    /// beside a block, and every run at the top, go in a `div` of their own,
    /// as CSS gives them an anonymous block, and text that is only
    /// whitespace between blocks is dropped.
    fn blocks(&mut self, kids: &[Node], top: bool, pre: bool) {
        let has_block = kids
            .iter()
            .any(|n| matches!(n, Node::El(el) if el.tag.block()));
        if !top && !has_block {
            let mut flow = Flow::new(pre);
            flow.nodes(kids);
            self.out.push_str(&flow.out);
            return;
        }
        let mut group: Vec<&Node> = Vec::new();
        for kid in kids {
            match kid {
                Node::El(el) if el.tag.block() => {
                    self.anonymous(&mut group, pre);
                    self.element(el, pre, None);
                }
                _ => group.push(kid),
            }
        }
        self.anonymous(&mut group, pre);
    }

    fn anonymous(&mut self, group: &mut Vec<&Node>, pre: bool) {
        let shows = group.iter().any(|n| match n {
            Node::Text(t) => !t.chars().all(is_space),
            Node::El(_) => true,
        });
        if shows {
            let mut flow = Flow::new(pre);
            for node in group.iter() {
                flow.node(node);
            }
            self.out.push_str("<div>");
            self.out.push_str(&flow.out);
            self.out.push_str("</div>");
        }
        group.clear();
    }

    fn element(&mut self, el: &El, pre: bool, colspan: Option<i64>) {
        let pre = white_space(&el.attrs).unwrap_or(pre || el.tag == Tag::Pre);
        start_tag(&mut self.out, el, colspan);
        match el.tag {
            Tag::Div | Tag::Blockquote | Tag::Li | Tag::Dd | Tag::Th | Tag::Td => {
                self.blocks(&el.kids, false, pre)
            }
            Tag::Ul | Tag::Ol | Tag::Dl | Tag::Table | Tag::Thead | Tag::Tbody | Tag::Tfoot => {
                for kid in &el.kids {
                    if let Node::El(kid) = kid {
                        self.element(kid, pre, None);
                    }
                }
            }
            Tag::Tr => self.row(el, pre),
            Tag::Hr => return,
            _ => {
                let mut flow = Flow::new(pre);
                flow.first_newline = el.tag == Tag::Pre;
                flow.nodes(&el.kids);
                self.out.push_str(&flow.out);
            }
        }
        self.out.push_str("</");
        self.out.push_str(el.tag.name());
        self.out.push('>');
    }

    /// A row's cells, those past its 1,000th column left out and a span
    /// that passes it cut there.
    fn row(&mut self, tr: &El, pre: bool) {
        let mut column = 0;
        for kid in &tr.kids {
            let Node::El(cell) = kid else { continue };
            let span = attr(&cell.attrs, Attr::Colspan).map_or(1, |s| s.parse().unwrap_or(1));
            if column + span > COLUMNS && !self.columns_refused {
                self.columns_refused = true;
                self.refused.push("html: a table's row passes 1,000 columns, so its cells past the 1,000th are left out".into());
            }
            if column >= COLUMNS {
                continue;
            }
            let cut = (column + span > COLUMNS).then_some(COLUMNS - column);
            column += span;
            self.element(cell, pre, cut);
        }
    }
}

/// An element's start tag, its attributes in the vocabulary's order.
fn start_tag(out: &mut String, el: &El, colspan: Option<i64>) {
    out.push('<');
    out.push_str(el.tag.name());
    for (attr, value) in &el.attrs {
        let value = match (attr, colspan) {
            (Attr::Colspan, Some(cut)) => cut.to_string(),
            _ => value.clone(),
        };
        out.push(' ');
        out.push_str(attr.name());
        out.push_str("=\"");
        out.push_str(&escape_html(&value));
        out.push('"');
    }
    out.push('>');
}

fn attr(attrs: &[(Attr, String)], want: Attr) -> Option<&str> {
    attrs
        .iter()
        .find(|(a, _)| *a == want)
        .map(|(_, v)| v.as_str())
}

/// Whether an element's own `style` keeps its whitespace. A canonical
/// `style` splits at each `;`, since no value of it holds one.
fn white_space(attrs: &[(Attr, String)]) -> Option<bool> {
    let style = attr(attrs, Attr::Style)?;
    style.split(';').find_map(|d| match d.trim_start() {
        "white-space: pre" => Some(true),
        "white-space: normal" => Some(false),
        _ => None,
    })
}

/// Runs and text as one block lays them out: each run of whitespace one
/// space, none at the block's start or end or beside a line break, unless
/// the whitespace is kept.
struct Flow {
    out: String,
    pre: bool,
    /// Whether the line has shown anything since the block began or its
    /// last break.
    shown: bool,
    /// Where a space is owed, written only when something shows after it.
    space: Option<usize>,
    /// Whether a `pre`'s first newline is still to drop.
    first_newline: bool,
}

impl Flow {
    fn new(pre: bool) -> Flow {
        Flow {
            out: String::new(),
            pre,
            shown: false,
            space: None,
            first_newline: false,
        }
    }

    fn nodes(&mut self, nodes: &[Node]) {
        for node in nodes {
            self.node(node);
        }
    }

    fn node(&mut self, node: &Node) {
        match node {
            Node::Text(text) => self.text(text),
            Node::El(el) => {
                self.first_newline = false;
                match el.tag {
                    Tag::Br => {
                        (self.space, self.shown) = (None, false);
                        self.out.push_str("<br>");
                    }
                    Tag::Img => {
                        self.show();
                        start_tag(&mut self.out, el, None);
                    }
                    _ if !el.keep => self.nodes(&el.kids),
                    _ => {
                        start_tag(&mut self.out, el, None);
                        let pre = self.pre;
                        self.pre = white_space(&el.attrs).unwrap_or(pre);
                        self.nodes(&el.kids);
                        self.pre = pre;
                        self.out.push_str("</");
                        self.out.push_str(el.tag.name());
                        self.out.push('>');
                    }
                }
            }
        }
    }

    /// Writes the space owed before what shows next.
    fn show(&mut self) {
        if let Some(at) = self.space.take() {
            self.out.insert(at, ' ');
        }
        self.shown = true;
    }

    fn text(&mut self, text: &str) {
        let kept;
        let text = if self.pre {
            kept = text.replace("\r\n", "\n").replace('\r', "\n");
            kept.as_str()
        } else {
            text
        };
        for c in text.chars() {
            if std::mem::take(&mut self.first_newline) && c == '\n' {
                continue;
            }
            if (c < ' ' && !is_space(c)) || c == '\u{7f}' {
                continue;
            }
            if self.pre {
                self.show();
                self.shown = c != '\n';
                push_escaped(&mut self.out, c);
            } else if is_space(c) {
                if self.shown && self.space.is_none() {
                    self.space = Some(self.out.len());
                }
            } else {
                self.show();
                push_escaped(&mut self.out, c);
            }
        }
    }
}
