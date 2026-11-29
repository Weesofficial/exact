//! The elements and attributes of a drag's formatted text (LLP 1094.000
//! D19, its elements' table) and where each may stand.

/// An element of the vocabulary, its aliases folded in (`strong` is `B`,
/// `em` is `I`, `del` is `S`, `ins` is `U`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tag {
    P,
    Div,
    H(u8),
    Blockquote,
    Pre,
    Ul,
    Ol,
    Li,
    Dl,
    Dt,
    Dd,
    Hr,
    Table,
    Caption,
    Thead,
    Tbody,
    Tfoot,
    Tr,
    Th,
    Td,
    B,
    I,
    U,
    S,
    Mark,
    Small,
    Sup,
    Sub,
    Code,
    Kbd,
    Span,
    Br,
    A,
    Img,
}

impl Tag {
    pub fn named(name: &str) -> Option<Tag> {
        Some(match name {
            "p" => Tag::P,
            "div" => Tag::Div,
            "h1" => Tag::H(1),
            "h2" => Tag::H(2),
            "h3" => Tag::H(3),
            "h4" => Tag::H(4),
            "h5" => Tag::H(5),
            "h6" => Tag::H(6),
            "blockquote" => Tag::Blockquote,
            "pre" => Tag::Pre,
            "ul" => Tag::Ul,
            "ol" => Tag::Ol,
            "li" => Tag::Li,
            "dl" => Tag::Dl,
            "dt" => Tag::Dt,
            "dd" => Tag::Dd,
            "hr" => Tag::Hr,
            "table" => Tag::Table,
            "caption" => Tag::Caption,
            "thead" => Tag::Thead,
            "tbody" => Tag::Tbody,
            "tfoot" => Tag::Tfoot,
            "tr" => Tag::Tr,
            "th" => Tag::Th,
            "td" => Tag::Td,
            "b" | "strong" => Tag::B,
            "i" | "em" => Tag::I,
            "u" | "ins" => Tag::U,
            "s" | "del" => Tag::S,
            "mark" => Tag::Mark,
            "small" => Tag::Small,
            "sup" => Tag::Sup,
            "sub" => Tag::Sub,
            "code" => Tag::Code,
            "kbd" => Tag::Kbd,
            "span" => Tag::Span,
            "br" => Tag::Br,
            "a" => Tag::A,
            "img" => Tag::Img,
            _ => return None,
        })
    }

    /// The canonical form's name.
    pub fn name(self) -> &'static str {
        match self {
            Tag::P => "p",
            Tag::Div => "div",
            Tag::H(1) => "h1",
            Tag::H(2) => "h2",
            Tag::H(3) => "h3",
            Tag::H(4) => "h4",
            Tag::H(5) => "h5",
            Tag::H(_) => "h6",
            Tag::Blockquote => "blockquote",
            Tag::Pre => "pre",
            Tag::Ul => "ul",
            Tag::Ol => "ol",
            Tag::Li => "li",
            Tag::Dl => "dl",
            Tag::Dt => "dt",
            Tag::Dd => "dd",
            Tag::Hr => "hr",
            Tag::Table => "table",
            Tag::Caption => "caption",
            Tag::Thead => "thead",
            Tag::Tbody => "tbody",
            Tag::Tfoot => "tfoot",
            Tag::Tr => "tr",
            Tag::Th => "th",
            Tag::Td => "td",
            Tag::B => "b",
            Tag::I => "i",
            Tag::U => "u",
            Tag::S => "s",
            Tag::Mark => "mark",
            Tag::Small => "small",
            Tag::Sup => "sup",
            Tag::Sub => "sub",
            Tag::Code => "code",
            Tag::Kbd => "kbd",
            Tag::Span => "span",
            Tag::Br => "br",
            Tag::A => "a",
            Tag::Img => "img",
        }
    }

    /// Whether it has no content and no end tag.
    pub fn void(self) -> bool {
        matches!(self, Tag::Br | Tag::Img | Tag::Hr)
    }

    /// A block: it stands at the top or in an element that holds blocks.
    pub fn block(self) -> bool {
        matches!(
            self,
            Tag::P
                | Tag::Div
                | Tag::H(_)
                | Tag::Blockquote
                | Tag::Pre
                | Tag::Ul
                | Tag::Ol
                | Tag::Dl
                | Tag::Hr
                | Tag::Table
        )
    }

    /// A run: it stands where text does.
    pub fn run(self) -> bool {
        matches!(
            self,
            Tag::B
                | Tag::I
                | Tag::U
                | Tag::S
                | Tag::Mark
                | Tag::Small
                | Tag::Sup
                | Tag::Sub
                | Tag::Code
                | Tag::Kbd
                | Tag::Span
                | Tag::Br
                | Tag::A
                | Tag::Img
        )
    }

    /// The attributes it takes besides `dir` and `style`.
    pub fn attrs(self) -> &'static [Attr] {
        match self {
            Tag::A => &[Attr::Href],
            Tag::Img => &[Attr::Src, Attr::Alt, Attr::Width, Attr::Height],
            Tag::Th | Tag::Td => &[Attr::Colspan, Attr::Rowspan],
            Tag::Ol => &[Attr::Start],
            _ => &[],
        }
    }
}

/// Whether blocks stand in `parent`, `None` being the top.
pub fn holds_blocks(parent: Option<Tag>) -> bool {
    matches!(
        parent,
        None | Some(Tag::Div | Tag::Blockquote | Tag::Li | Tag::Dd | Tag::Th | Tag::Td)
    )
}

/// Whether text and runs stand in `parent`.
pub fn holds_text(parent: Option<Tag>) -> bool {
    match parent {
        None => true,
        Some(tag) => {
            tag.run()
                || matches!(
                    tag,
                    Tag::P
                        | Tag::Div
                        | Tag::H(_)
                        | Tag::Blockquote
                        | Tag::Pre
                        | Tag::Li
                        | Tag::Dt
                        | Tag::Dd
                        | Tag::Caption
                        | Tag::Th
                        | Tag::Td
                )
        }
    }
}

/// Why `child` may not stand in `parent`, inside an `a` or not, or `None`
/// when it may.
pub fn misplaced(child: Tag, parent: Option<Tag>, in_a: bool) -> Option<String> {
    let inside = |what: &str| {
        Some(format!(
            "puts {} `{}` {}",
            article(child.name()),
            child.name(),
            what
        ))
    };
    let at = parent.map_or("at the top".to_string(), |p| {
        format!("inside {} `{}`", article(p.name()), p.name())
    });
    match child {
        Tag::Li if !matches!(parent, Some(Tag::Ul | Tag::Ol)) => {
            inside(&format!("{at}; an `li` stands only in `ul` or `ol`"))
        }
        Tag::Dt | Tag::Dd if parent != Some(Tag::Dl) => {
            inside(&format!("{at}; it stands only in `dl`"))
        }
        Tag::Caption | Tag::Thead | Tag::Tbody | Tag::Tfoot if parent != Some(Tag::Table) => {
            inside(&format!("{at}; it stands only in `table`"))
        }
        Tag::Tr
            if !matches!(
                parent,
                Some(Tag::Table | Tag::Thead | Tag::Tbody | Tag::Tfoot)
            ) =>
        {
            inside(&format!(
                "{at}; a `tr` stands only in `table` or its sections"
            ))
        }
        Tag::Th | Tag::Td if parent != Some(Tag::Tr) => {
            inside(&format!("{at}; it stands only in `tr`"))
        }
        Tag::A if in_a => inside("inside an `a`"),
        tag if tag.block() && !holds_blocks(parent) => inside(&format!(
            "{at}; a block stands at the top or in `div`, `blockquote`, `li`, `dd`, `th` or `td`"
        )),
        tag if tag.run() && !holds_text(parent) => inside(&format!("{at}, which holds no text")),
        _ => None,
    }
}

/// `a` or `an` before an element's name, as it is read aloud: "an `li`",
/// "an `h1`", "a `ul`".
pub fn article(name: &str) -> &'static str {
    let an = matches!(
        name,
        "a" | "i" | "s" | "li" | "ol" | "hr" | "img" | "em" | "ins"
    ) || (name.starts_with('h')
        && name[1..].bytes().all(|b| b.is_ascii_digit())
        && name.len() > 1);
    if an || (name.starts_with(['a', 'e', 'i', 'o']) && name.len() > 2) {
        "an"
    } else {
        "a"
    }
}

/// An attribute of the vocabulary, in the canonical form's order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Attr {
    Href,
    Src,
    Alt,
    Width,
    Height,
    Colspan,
    Rowspan,
    Start,
    Dir,
    Style,
}

impl Attr {
    /// `tag`'s attribute `name`, if it takes one.
    pub fn of(tag: Tag, name: &str) -> Option<Attr> {
        let attr = match name {
            "href" => Attr::Href,
            "src" => Attr::Src,
            "alt" => Attr::Alt,
            "width" => Attr::Width,
            "height" => Attr::Height,
            "colspan" => Attr::Colspan,
            "rowspan" => Attr::Rowspan,
            "start" => Attr::Start,
            "dir" => return Some(Attr::Dir),
            "style" => return Some(Attr::Style),
            _ => return None,
        };
        tag.attrs().contains(&attr).then_some(attr)
    }

    pub fn name(self) -> &'static str {
        match self {
            Attr::Href => "href",
            Attr::Src => "src",
            Attr::Alt => "alt",
            Attr::Width => "width",
            Attr::Height => "height",
            Attr::Colspan => "colspan",
            Attr::Rowspan => "rowspan",
            Attr::Start => "start",
            Attr::Dir => "dir",
            Attr::Style => "style",
        }
    }

    /// The integer an attribute holds and its bounds, for those that hold
    /// one (D19: `colspan` 1 to 1,000, `rowspan` 1 to 65,534, `start`
    /// within ±2^31, a picture's size within 10,000 px).
    pub fn bounds(self) -> Option<(i64, i64)> {
        match self {
            Attr::Width | Attr::Height => Some((0, 10_000)),
            Attr::Colspan => Some((1, 1_000)),
            Attr::Rowspan => Some((1, 65_534)),
            Attr::Start => Some((-(1 << 31), (1 << 31) - 1)),
            _ => None,
        }
    }
}
