//! The canonical form read back into its tree. The commit quotes each
//! attribute, escapes text as `escapeHtml` does and puts every run at the
//! top in a `div` (`exact_plan::canonical_html`), so this reads no more.

/// A node of the canonical form.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Node {
    Text(String),
    El(El),
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct El {
    pub tag: String,
    pub attrs: Vec<(String, String)>,
    pub kids: Vec<Node>,
}

impl El {
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }

    /// Its `style`'s declarations, in order; a canonical `style` splits at
    /// each `;`, since no value of it holds one.
    pub fn style(&self) -> Vec<(&str, &str)> {
        self.attr("style")
            .unwrap_or_default()
            .split(';')
            .filter_map(|d| d.trim().split_once(": "))
            .collect()
    }
}

const VOID: [&str; 3] = ["br", "img", "hr"];

/// The canonical form's top-level nodes.
pub(super) fn parse(html: &str) -> Vec<Node> {
    let mut stack: Vec<El> = vec![El {
        tag: String::new(),
        attrs: Vec::new(),
        kids: Vec::new(),
    }];
    let mut rest = html;
    while !rest.is_empty() {
        if let Some(tag) = rest.strip_prefix('<') {
            let close = tag.find('>').unwrap_or(tag.len());
            let (inside, after) = (&tag[..close], tag.get(close + 1..).unwrap_or(""));
            rest = after;
            if let Some(name) = inside.strip_prefix('/') {
                let el = stack.pop().filter(|el| el.tag == name);
                if let (Some(el), Some(parent)) = (el, stack.last_mut()) {
                    parent.kids.push(Node::El(el));
                }
                continue;
            }
            let name = inside.split(' ').next().unwrap_or_default().to_string();
            let el = El {
                attrs: attributes(inside),
                tag: name,
                kids: Vec::new(),
            };
            match VOID.contains(&el.tag.as_str()) {
                true => stack.last_mut().expect("the root").kids.push(Node::El(el)),
                false => stack.push(el),
            }
            continue;
        }
        let end = rest.find('<').unwrap_or(rest.len());
        stack
            .last_mut()
            .expect("the root")
            .kids
            .push(Node::Text(unescaped(&rest[..end])));
        rest = &rest[end..];
    }
    stack.swap_remove(0).kids
}

fn attributes(tag: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut rest = tag.split_once(' ').map_or("", |(_, r)| r);
    while let Some((name, after)) = rest.split_once("=\"") {
        let end = after.find('"').unwrap_or(after.len());
        out.push((name.trim().to_string(), unescaped(&after[..end])));
        rest = after.get(end + 1..).unwrap_or("");
    }
    out
}

/// Text as the canonical form escapes it, read back.
pub(super) fn unescaped(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&amp;", "&")
}
