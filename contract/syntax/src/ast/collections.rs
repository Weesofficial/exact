use super::{File, NameSpans};
use crate::Span;
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct CollectionSyntax {
    pub(crate) declarations: Vec<CollectionDecl>,
    pub(crate) writes: BTreeMap<Span, CollectionWrite>,
    pub(crate) reads: Vec<Span>,
}

/// The call the parser writes for the repeat key of a window over a two-field key, its
/// arguments the two fields: a name no app can declare, lowered by
/// `exact_plan::collection::composite_key`.
pub const COMPOSITE_KEY: &str = "composite key";

// Keep the census's rows tied to the enum the parser admits and the declaration reports.
macro_rules! collection_forms {
    ($($(#[$doc:meta])* $form:ident = $word:literal $([$($tail:literal),+])?, $example:literal;)*) => {
        /// Additional collection forms. The parser reads the words and the census parses each example.
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum CollectionForm { $($(#[$doc])* $form),* }
        impl CollectionForm {
            /// Every row, in declaration order.
            pub const ALL: &[Self] = &[$(Self::$form),*];
            /// The word that admits the form where the parser reads it.
            pub const fn word(self) -> &'static str {
                match self { $(Self::$form => $word),* }
            }
            /// The remaining words the parser reads after the first.
            pub const fn tail(self) -> &'static [&'static str] {
                match self { $(Self::$form => &[$($($tail),+)?]),* }
            }
            /// A declaration that uses this form and no other.
            pub const fn example(self) -> &'static str {
                match self { $(Self::$form => $example),* }
            }
        }
    };
}

collection_forms! {
    /// `key (a, b)`: a two-field key, opened after `key`.
    CompositeKey = "(", "collection items: Item key (id, tag) from get()\n  order (id, tag)\n";
    /// `order served`: the rows in the order the reply holds them.
    ServedOrder = "served", "collection items: Item key id from get()\n  order served\n";
    /// `<field> from "<pointer>"`: a field read at a JSON Pointer inside its row.
    MappedField = "from", "collection items: Item key id from get()\n  order (id)\n  name from \"/meta/name\"\n";
    /// An account owns these rows and they remain sealed after sign-out.
    AccountPartition = "partition" ["account", "keep-sealed"], "collection items: Item key id origin\n  order (id)\n  partition account keep-sealed\n";
}

/// Wire profile for a declared `source` or `resource` (`LLP 1162.001`, `LLP 1210.000` D4.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SourceProfile {
    /// Ordinary typed `as shape T` HTTP/JSON data source.
    #[default]
    Shape,
    /// `as remote X3RS` first-party reactive-document screen stream.
    RemoteX3rs,
}

/// One argument of a source line.
#[derive(Debug, Clone, PartialEq)]
pub enum SourceWord {
    /// An unquoted keyword or identifier.
    Bare(String),
    /// The decoded contents of a quoted string.
    Quoted(String),
    /// The authored spelling of a number.
    Number(String),
    /// A build setting followed by the optional endpoint path until the loader resolves it.
    ApiBase(String),
}
impl SourceWord {
    /// Join a literal or resolved API base to a relative endpoint.
    pub fn api_url(base: &str, path: Option<&str>) -> Self {
        let base = base.trim_end_matches('/');
        Self::Quoted(match path {
            None => base.to_owned(),
            Some(path) if base.is_empty() || path.starts_with('/') => format!("{base}{path}"),
            Some(path) => format!("{base}/{path}"),
        })
    }
}

impl crate::spans::VisitSpans for SourceWord {
    fn visit_spans(&mut self, _: &mut impl FnMut(&mut Span)) {
        match self {
            Self::Bare(_) | Self::Quoted(_) | Self::Number(_) | Self::ApiBase(_) => {}
        }
    }
}

impl super::SourceLine {
    /// Check API defaults before merging so an override cannot hide a bad declaration.
    pub fn refusal_field(&self, api: bool) -> Result<Option<&str>, &'static str> {
        match self.words.as_slice() {
            [SourceWord::Bare(word)] if !api && word == "none" => Ok(None),
            [SourceWord::Quoted(name)] => match name.as_str() {
                "reason" => Err("Remove `refusal \"reason\"`. Exact checks `reason` first. Use `refusal none` on a source to clear a default."),
                "constructor" | "__proto__" | "prototype" => Err("This member is reserved. Choose another refusal field."),
                _ if name.trim().is_empty() || name.len() > 128 || name.bytes().any(|b| b.is_ascii_control()) =>
                    Err("Use a nonblank refusal field of at most 128 UTF-8 bytes without control characters."),
                _ if name.contains(['/', '.']) => Err("Use a top-level refusal field without dots or slashes. A JSON Pointer selects successful replies only."),
                _ => Ok(Some(name)),
            },
            _ => Err("Use one quoted top-level member name, such as `refusal \"error\"`."),
        }
    }
}

/// Optional forms of a declared HTTP source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceForm {
    /// `next` selects a cursor pointer or a Link header.
    Paged,
    /// The fallback member of an HTTP error body.
    Refusal,
    /// `live` keeps the answer on screen up to date (LLP 1016.004).
    Live,
}

impl SourceForm {
    /// The word the source's admission reads.
    pub const fn word(self) -> &'static str {
        match self {
            Self::Paged => "next",
            Self::Refusal => "refusal",
            Self::Live => "live",
        }
    }

    /// A declaration that uses this form.
    pub const fn example(self) -> &'static str {
        match self {
            Self::Refusal => {
                "source get() -> string:\n  url \"https://example.com/item\"\n  refusal \"error\"\n"
            }
            Self::Live => "source get() -> string:\n  url \"https://example.com/item\"\n  live\n",
            Self::Paged => {
                "source get() -> Item[]:\n  url \"https://example.com/items\"\n  next link\n"
            }
        }
    }
}

/// `from <source>(…)`: the declared source that serves the collection's rows.
#[derive(Debug, Clone, PartialEq)]
pub struct ServedFrom {
    /// The source's name.
    pub source: String,
    /// The authored source name.
    pub span: Span,
    /// The call's arguments; a served collection's source takes none in this slice.
    pub arguments: Vec<super::Expr>,
}

/// `<field> from "<pointer>"`: a served collection field read at a JSON Pointer inside its row.
#[derive(Debug, Clone, PartialEq)]
pub struct CollectionFieldPath {
    /// The declared shape field name.
    pub field: String,
    /// The authored field name's range.
    pub field_span: Span,
    /// The authored RFC 6901 JSON Pointer inside each row.
    pub pointer: String,
    /// The authored pointer literal's range.
    pub pointer_span: Span,
}

/// An origin partition sealed for its account at sign-out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CollectionPartition {
    /// The partition clause's range.
    pub span: Span,
}

/// One collection and its single order (LLP 1172.026.006): its rows are the origin's, or a
/// declared source's when it is served.
#[derive(Debug, Clone, PartialEq)]
pub struct CollectionDecl {
    /// The collection's name.
    pub name: String,
    /// Its declared row shape.
    pub shape: String,
    /// The authored shape name.
    pub shape_span: Span,
    /// The first (or sole) field holding each row's key: a string, or for a served collection a number.
    pub key: String,
    /// The `key` keyword's range.
    pub key_kw_span: Span,
    /// Optional second key field for a served collection's two-field composite key.
    pub second_key: Option<(String, Span)>,
    /// The first field in the key order, or empty for `order served`.
    pub order: String,
    /// Whether the order is descending.
    pub descending: bool,
    /// Whether the collection keeps the order the server served (`order served`).
    pub order_served: bool,
    /// The order keyword, or the key if the order is implicit.
    pub order_span: Span,
    /// The declaration keyword.
    pub span: Span,
    /// The authority word, or the key line for a collection with implicit origin authority.
    pub origin_span: Span,
    /// A served collection's source; none for an origin collection.
    pub served: Option<ServedFrom>,
    /// Whether the origin belongs to an account.
    pub partition: Option<CollectionPartition>,
    /// The authored first key field.
    pub key_span: Span,
    /// Per-field JSON Pointer mappings declared inside a served collection block.
    pub field_paths: Vec<CollectionFieldPath>,
}

impl CollectionDecl {
    /// The additional forms the declaration uses. Every field and every row is named, so a field
    /// added for a new form is classified here, as a row, before the crate compiles.
    pub fn forms(&self) -> Vec<CollectionForm> {
        let Self {
            name: _,
            shape: _,
            shape_span: _,
            key: _,
            key_kw_span: _,
            second_key,
            order: _,
            descending: _,
            order_served,
            order_span: _,
            span: _,
            origin_span: _,
            served: _,
            partition,
            key_span: _,
            field_paths,
        } = self;
        let uses = |form: &CollectionForm| match form {
            CollectionForm::CompositeKey => second_key.is_some(),
            CollectionForm::ServedOrder => *order_served,
            CollectionForm::MappedField => !field_paths.is_empty(),
            CollectionForm::AccountPartition => partition.is_some(),
        };
        CollectionForm::ALL.iter().copied().filter(uses).collect()
    }
}

/// The point operation requested by a collection write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CollectionOp {
    /// Insert a row with a generated key.
    Add,
    /// Store a row with a supplied key.
    Put,
    /// Change the named fields of the row at a key.
    Set,
    /// Remove a row by key.
    Remove,
}

/// Authored operands beside a write statement's argument expressions.
#[derive(Debug, Clone, PartialEq)]
pub struct CollectionWrite {
    /// The action containing the authored statement.
    pub action: Span,
    /// The collection being written.
    pub target: String,
    /// The collection name's range.
    pub target_span: Span,
    /// The requested point operation.
    pub op: CollectionOp,
    /// The operation's name, where a refusal of the call as a whole points.
    pub op_span: Span,
    /// An optional status name and its range.
    pub result: Option<(String, Span)>,
}

impl NameSpans {
    /// Collection writes by the span of their statement.
    pub fn collection_writes(&self) -> impl Iterator<Item = (&Span, &CollectionWrite)> {
        self.collections.iter().flat_map(|syntax| &syntax.writes)
    }

    /// The list operands of collection repeats with a key supplied by the declaration.
    pub fn collection_reads(&self) -> &[Span] {
        self.collections
            .as_deref()
            .map_or(&[], |syntax| &syntax.reads)
    }
}

impl File {
    /// The collections declared by the file, in source order.
    pub fn collections(&self) -> &[CollectionDecl] {
        self.names
            .collections
            .as_deref()
            .map_or(&[], |syntax| &syntax.declarations)
    }
}
