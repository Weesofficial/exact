//! Reader pieces lower into the same elements and rows as ordinary text.
#[path = "markup-row.rs"]
pub(crate) mod row;
use crate::{
    events::Template,
    plan::Plan,
    projection::{escape, props::html_attribute},
    resource::quote,
};
use exact_kernel_style::{PropId, StyleId};
use exact_markdown::{Paragraph, ParagraphKind, Piece, Role};
use exact_plan::NodesId;
use std::collections::BTreeMap;

#[derive(Default)]
struct Node {
    tag: &'static str,
    attrs: BTreeMap<&'static str, String>,
    text: Option<String>,
    children: Vec<Node>,
}
impl Node {
    fn new(tag: &'static str) -> Self {
        Self {
            tag,
            ..Self::default()
        }
    }
    fn styled(tag: &'static str, style: impl Into<String>) -> Self {
        let mut node = Self::new(tag);
        let style = style.into();
        if !style.is_empty() {
            node.attrs.insert("style", style);
        }
        node
    }
    fn decoration(text: &str, style: &str) -> Self {
        let mut node = Self::styled("span", style);
        node.attrs.insert("aria-hidden", "true".into());
        node.text = Some(text.into());
        node
    }
    fn links_allowed(&self, allowed: &impl Fn(&str) -> bool) -> bool {
        self.attrs.get("href").is_none_or(|href| allowed(href))
            && self
                .children
                .iter()
                .all(|child| child.links_allowed(allowed))
    }
    fn html(
        &self,
        site: Option<(usize, &str)>,
        serial: &mut usize,
        links: &mut Option<(&Plan, &mut Vec<String>)>,
    ) -> String {
        if let Some((plan, links)) = links {
            let href = self.attrs.get("href").map(String::as_str);
            if let Some(target) = crate::routes::local_target(plan, href) {
                links.push(target.into());
            }
        }
        let n = *serial;
        *serial += 1;
        let key = site.map_or(String::new(), |(site, suffix)| {
            format!(" data-k=\"m{site}-{n}{suffix}\"")
        });
        let attrs = self
            .attrs
            .iter()
            .map(|(k, v)| html_attribute(k, v))
            .collect::<String>();
        if self.tag == "br" {
            return format!("<br{key}{attrs}>");
        }
        format!(
            "<{}{key}{attrs}>{}{}</{}>",
            self.tag,
            self.text.as_deref().map(escape).unwrap_or_default(),
            self.children
                .iter()
                .map(|n| n.html(site, serial, links))
                .collect::<String>(),
            self.tag
        )
    }
    fn row(&self, site: usize, serial: &mut usize, suffix: &str) -> String {
        let n = *serial;
        *serial += 1;
        let content = if let Some(text) = &self.text {
            format!("text:{}", quote(text))
        } else {
            format!(
                "children:[{}]",
                crate::resource::comma(self.children.iter().map(|c| c.row(site, serial, suffix)))
            )
        };
        format!(
            "{{tag:{},key:'m{site}-{n}'{suffix},attrs:{},{content}}}",
            quote(self.tag),
            crate::sanitize::escape_inline_script(&serde_json::to_string(&self.attrs).unwrap())
        )
    }
}
#[derive(Clone, Copy, Default)]
pub(crate) struct Markers {
    pub(crate) outside: bool,
    pub(crate) inside: bool,
}
impl Markers {
    pub(crate) fn include(&mut self, content: &Content) {
        self.outside |= content.markers.outside;
        self.inside |= content.markers.inside;
    }
}

#[derive(Default)]
pub(crate) struct Content {
    markers: Markers,
    nodes: Vec<Node>,
}
impl Content {
    pub(crate) fn links_allowed(&self, allowed: impl Fn(&str) -> bool) -> bool {
        self.nodes.iter().all(|node| node.links_allowed(&allowed))
    }

    pub(crate) fn html(
        &self,
        site: Option<(usize, &str)>,
        mut links: Option<(&Plan, &mut Vec<String>)>,
    ) -> String {
        let mut serial = 0;
        self.nodes
            .iter()
            .map(|n| n.html(site, &mut serial, &mut links))
            .collect()
    }
    pub(crate) fn rows(&self, site: usize) -> String {
        self.descriptors(site, "+k")
    }
    fn data(&self, site: usize) -> String {
        self.descriptors(site, "")
    }
    fn descriptors(&self, site: usize, suffix: &str) -> String {
        let mut serial = 0;
        format!(
            "[{}]",
            crate::resource::comma(self.nodes.iter().map(|n| n.row(site, &mut serial, suffix)))
        )
    }
}
pub(crate) fn content(plan: &Plan, site: usize) -> Result<Option<Content>, String> {
    let Some(text) = text_binding(plan, NodesId(site as u32))? else {
        return Ok(None);
    };
    let Some(source) = fixed_text(plan, text.expr)? else {
        return Err("markup needs constant text; lower its reader pieces before publishing".into());
    };
    parse(plan, site, &source).map(Some)
}

fn fixed_text(plan: &Plan, code: exact_plan::Code) -> Result<Option<String>, String> {
    match crate::lowering::text(plan, code) {
        text @ Ok(Some(_)) => text,
        other => crate::bindings::fixed_value(plan, code)
            .map_or(other, |value| Ok(value.as_str().map(str::to_owned))),
    }
}

/// Parse settled Markdown text directly on a non-live (`!live`) static document (`LLP 1235` D4).
pub(crate) fn settled_content(
    plan: &Plan,
    site: usize,
    settled_text: &str,
) -> Result<Option<Content>, String> {
    let Some(_) = text_binding(plan, NodesId(site as u32))? else {
        return Ok(None);
    };
    parse(plan, site, settled_text).map(Some)
}

fn text_binding(plan: &Plan, site: NodesId) -> Result<Option<exact_plan::BindingsRow>, String> {
    let binding = |prop| crate::plan::first_prop(plan, &plan.node(site), prop);
    let Some(markup) = binding(PropId::Markup) else {
        return Ok(None);
    };
    if crate::lowering::text(plan, markup.expr)?.as_deref() != Some("markdown") {
        return Err("markup needs the constant markdown reader".into());
    }
    if crate::projection::nodes::textarea(plan, &plan.node(site)) {
        return Ok(None);
    }
    binding(PropId::Text)
        .map(Some)
        .ok_or_else(|| "markup needs text".into())
}

pub(crate) fn preview_paragraph(plan: &Plan, site: usize) -> bool {
    crate::mode::parent(plan, &plan.node(NodesId(site as u32)))
        .is_some_and(|id| crate::events::source_selection(plan, &plan.node(id)))
}

fn parse(plan: &Plan, site: usize, source: &str) -> Result<Content, String> {
    let aligned = crate::mode::ancestry(plan, Some(NodesId(site as u32))).any(|id| {
        [StyleId::TextAlign, StyleId::Direction]
            .into_iter()
            .any(|style| crate::mode::style(plan, &plan.node(id), style).is_some())
    });
    let pieces = exact_markdown::pieces(source);
    if pieces.iter().any(|p| p.atom.is_some()) {
        return Err("markup atoms need their own reader activation".into());
    }
    let blocks = exact_markdown::style(source, None).paragraphs;
    let structured = structure(blocks, &pieces, aligned);
    let list_markers_in_css = structured.is_some();
    let mut content = structured.unwrap_or_else(|| flat(&pieces));
    if preview_paragraph(plan, site) {
        // A fixed reader ships no parser. Keep its map with the first rendered
        // child so a keyed replacement also replaces the source coordinates.
        if let Some(first) = content.nodes.first_mut() {
            let mut ranges = Vec::new();
            for piece in pieces {
                let text = if list_markers_in_css && piece.hang && piece.role == Role::Marker {
                    marker_parts(&piece.text).0
                } else {
                    &piece.text
                };
                // A line break renders as an element, so only the text on
                // either side contributes to the browser's character offset.
                let widths: Vec<_> = text.split('\n').map(|s| s.encode_utf16().count()).collect();
                if widths.iter().all(|&n| n == 0) {
                    continue;
                }
                ranges.push((
                    widths,
                    piece.source.map(|r| r.start),
                    piece.source.map(|r| r.end),
                ));
            }
            first.attrs.insert(
                "data-exact-source-ranges",
                serde_json::to_string(&(source, ranges)).unwrap(),
            );
        }
    }
    Ok(content)
}

// Only quote bars remain in the DOM when CSS draws a list marker.
fn marker_parts(prefix: &str) -> (&str, &str) {
    let symbol = prefix.trim_start_matches("▎ ");
    prefix.split_at(prefix.len() - symbol.len())
}

fn structure(blocks: Vec<Paragraph>, pieces: &[Piece], aligned: bool) -> Option<Content> {
    use ParagraphKind::{Bullet, Fence, Heading, Ordered, Task};
    let mut nodes: Vec<Node> = Vec::new();
    let mut markers = Markers::default();
    let mut levels: Vec<(u8, f32)> = Vec::new();
    let mut quote: u8 = 0;
    // Newlines can coalesce across empty blocks. Check the parser's UTF-16
    // ranges and synthetic prefixes before assigning a row to a paragraph.
    // If either stream gets ahead, keep the entire flat document.
    let synthetic = |p: &Piece| p.source.is_none() && p.role == Role::Ink;
    let mut rows = pieces.split_inclusive(|p| synthetic(p) && p.scale == 1.0);
    for block in blocks.into_iter().filter(|b| b.kind != Fence) {
        let row = rows.next()?;
        let (gap, mut runs) = row.split_at(row.partition_point(|p| synthetic(p) && p.scale != 1.0));
        let marker = runs
            .first()
            .filter(|p| p.source.is_none() && p.role == Role::Marker);
        let prefix = marker.map_or("", |p| p.text.as_str());
        let (bars, symbol) = marker_parts(prefix);
        let item = marker.filter(|p| p.hang);
        let range = block.range;
        let mut sources = runs.iter().filter_map(|p| p.source);
        if sources.any(|r| r.start < range.start || r.end > range.end)
            || bars.len() != usize::from(block.quote) * "▎ ".len()
            || item.is_some() != matches!(block.kind, Bullet | Ordered | Task(_))
        {
            return None;
        }
        let mut parent = &mut nodes;
        for _ in 0..quote.min(block.quote) {
            parent = &mut parent.last_mut().unwrap().children;
        }
        if quote != block.quote || item.is_none() {
            levels.clear();
        }
        let tag = if block.kind == Ordered { "ol" } else { "ul" };
        let depth = levels.partition_point(|&(depth, _)| depth < block.depth);
        parent = last_item(parent, depth);
        let continues = levels.get(depth).is_some_and(|l| l.0 == block.depth)
            && parent.last().is_some_and(|n| n.tag == tag);
        levels.truncate(depth);
        if !gap.is_empty() {
            // Keep spacing inside a loose list's previous item. Between
            // lists of different kinds the gap belongs to their parent.
            let mut target = &mut *parent;
            if continues || depth > 0 {
                let space = last_item(target, usize::from(continues)).push_mut(Node::new("div"));
                target = &mut space.children;
            }
            inlines(target, gap, Some(""));
        }
        for _ in quote..block.quote {
            let container = parent.push_mut(Node::styled("blockquote", "margin:0"));
            parent = &mut container.children;
        }
        quote = block.quote;
        if let Some(marker) = item {
            if !continues {
                let indent = marker.indent - levels.last().map_or(0.0, |l| l.1);
                let mut style = format!("margin:0;padding:0 0 0 {indent}px");
                style.push_if(depth > 0, ";text-indent:0");
                parent.push(Node::styled(tag, style));
            }
            levels.push((block.depth, marker.indent));
            let list = parent.last_mut().unwrap();
            let task = matches!(block.kind, Task(_));
            parent = list_item(list, marker, bars, symbol, aligned || task, &mut markers);
            runs = &runs[1..];
        }
        if let Heading(level) = block.kind {
            let tag = ["h1", "h2", "h3", "h4", "h5", "h6"][usize::from(level - 1)];
            let heading = parent.push_mut(Node::styled(tag, "margin:0;font:inherit"));
            parent = &mut heading.children;
        }
        if (item.is_some() || matches!(block.kind, Heading(_)))
            && runs.len() > 1
            && runs.last().is_some_and(synthetic)
        {
            runs = &runs[..runs.len() - 1];
        }
        inlines(parent, runs, Some(if item.is_some() { "" } else { bars }));
    }
    rows.next().is_none().then_some(Content { nodes, markers })
}

fn last_item(mut nodes: &mut Vec<Node>, levels: usize) -> &mut Vec<Node> {
    for _ in 0..levels {
        let items = &mut nodes.last_mut().unwrap().children;
        nodes = &mut items.last_mut().unwrap().children;
    }
    nodes
}

fn list_item<'a>(
    list: &'a mut Node,
    marker: &Piece,
    bars: &str,
    symbol: &str,
    inline: bool,
    markers: &mut Markers,
) -> &'a mut Vec<Node> {
    // Only the reader's hanging prefix reaches CSS. A quote bar is
    // decoration, separate from the item's bullet, task box or number.
    let number = symbol.trim_end_matches(['.', ')', ' ']).parse::<u32>().ok();
    let mut li = Node::new("li");
    if let Some(n) = number {
        let previous = list.children.last().and_then(|p| p.attrs.get("value"));
        if n as usize != list.children.len() + 1 || previous.is_some() {
            li.attrs.insert("value", n.to_string());
        }
    }
    let decimal = number.is_some_and(|n| symbol == format!("{n}. "));
    let inside = inline || !bars.is_empty() || marker.scale != 1.0;
    if inside {
        markers.inside = true;
        li.attrs.insert("data-exact-layout", "i".into());
        let mut line = Node::new("span");
        if marker.scale != 1.0 {
            line.attrs
                .insert("style", format!("font-size:{}em", marker.scale));
        }
        if !bars.is_empty() {
            line.children.push(Node::decoration(bars, ""));
        }
        let mut glyph = Node::new("span");
        glyph.attrs.insert("role", "none".into());
        line.children.push(glyph);
        li.children.push(line);
    } else {
        markers.outside = true;
        if !list.attrs.contains_key("data-exact-layout") {
            list.attrs.insert("data-exact-layout", "m".into());
            if list.tag == "ul" {
                let style = list.attrs.get_mut("style").unwrap();
                style.push_str(&format!(";list-style:'{symbol}'"));
            }
        }
    }
    if !decimal && (inside || number.is_some()) {
        li.attrs.insert("style", format!("list-style:'{symbol}'"));
    }
    &mut list.children.push_mut(li).children
}

fn flat(pieces: &[Piece]) -> Content {
    let mut content = Content::default();
    inlines(&mut content.nodes, pieces, None);
    content
}

// A structured row supplies its quote prefix, empty outside quotes.
// Flat runs own their indentation and line breaks.
fn inlines(nodes: &mut Vec<Node>, pieces: &[Piece], prefix: Option<&str>) {
    let flat = prefix.is_none();
    let bars = prefix.unwrap_or_default();
    let mut paragraph = None;
    for (index, p) in pieces.iter().enumerate() {
        let mut style = String::new();
        if p.scale != 1.0 {
            style.push_str(&format!("font-size:{}em;", p.scale));
        }
        if p.weight != 0 {
            style.push_str(&format!("font-weight:{};", p.weight));
        }
        style.push_if(p.italic, "font-style:italic;");
        style.push_if(p.mono, "font-family:ui-monospace,monospace;");
        style.push_if(p.strike, "text-decoration:line-through;");
        style.push_if(
            matches!(p.role, Role::Marker | Role::Quote),
            "opacity:0.62;",
        );
        style.push_if(p.hang, "display:inline-flex;justify-content:flex-end;width:40px;white-space:pre;text-indent:0;");
        let href = p.href.trim();
        let link = p.role == Role::Link
            && !href.is_empty()
            && crate::sanitize::admit_url_scheme(&p.href, crate::sanitize::UrlSink::Href, &[])
                .is_ok()
            && url::Url::parse("https://markup.invalid/")
                .and_then(|base| base.join(href))
                .is_ok_and(|u| matches!(u.scheme(), "http" | "https" | "mailto" | "tel"));
        for (i, raw) in p.text.split_inclusive('\n').enumerate() {
            let mut line = raw.strip_suffix('\n').unwrap_or(raw);
            // A continuation inside a link can be a separate anchor. Keep its label.
            if !link && !bars.is_empty() && (index == 0 || i > 0) && line.starts_with(bars) {
                nodes.push(Node::decoration(bars, &style));
                line = &line[bars.len()..];
                if line.is_empty() && !raw.ends_with('\n') {
                    continue;
                }
            }
            let mut node = Node::styled(if link { "a" } else { "span" }, &style);
            if link {
                node.attrs.insert("href", href.into());
                let lower = href.to_ascii_lowercase();
                if lower.starts_with("http:") || lower.starts_with("https:") {
                    node.attrs.insert("target", "_blank".into());
                    node.attrs.insert("rel", "external noopener".into());
                }
            }
            let newline = raw.ends_with('\n');
            if flat && p.indent > 0.0 && paragraph.is_none() {
                let mut indent = format!("display:block;padding-left:{}px;", p.indent);
                indent.push_if(p.hang, "text-indent:-40px;");
                paragraph = Some(nodes.len());
                nodes.push(Node::styled("span", indent));
            }
            if line.is_empty() || flat && newline {
                if !line.is_empty() {
                    node.children.push_mut(Node::new("span")).text = Some(line.into());
                }
                node.children.push(Node::new("br"));
            } else {
                node.text = Some(line.into());
            }
            match paragraph {
                Some(i) => nodes[i].children.push(node),
                None => nodes.push(node),
            }
            if newline {
                paragraph = None;
                if !flat && !line.is_empty() {
                    nodes.push(Node::new("br"));
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "markup_tests.rs"]
mod tests;
