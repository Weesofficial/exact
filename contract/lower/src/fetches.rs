//! Sources declared in Contract (LLP 1162.001): each `source` checked, its
//! signature made the one its calls agree with, and its request written to
//! the plan's `fetches` table for the runner to make.

use crate::LowerError;
use contract_syntax::{
    SourceDecl, SourceForm, SourceProfile,
    SourceWord::{Bare, Number, Quoted},
    Span, Stmt,
};
use contract_types::Ty;
use exact_plan::collection::{
    paging_query_collision, paging_query_param_ok, parse_field_pointer, Paging,
};
use std::collections::BTreeMap;

/// The methods a declaration may name (LLP 1162.001 D1).
const METHODS: [&str; 5] = ["GET", "POST", "PUT", "PATCH", "DELETE"];

/// Fetch's forbidden request-header names, which a browser drops
/// (fetch.spec.whatwg.org, "forbidden request-header"), and the prefixes.
const FORBIDDEN: [&str; 21] = [
    "accept-charset",
    "accept-encoding",
    "access-control-request-headers",
    "access-control-request-method",
    "connection",
    "content-length",
    "cookie",
    "cookie2",
    "date",
    "dnt",
    "expect",
    "host",
    "keep-alive",
    "origin",
    "referer",
    "set-cookie",
    "te",
    "trailer",
    "transfer-encoding",
    "upgrade",
    "via",
];

/// A declaration, checked: what `PlanBuilder::fetch` writes.
pub(crate) struct Fetch {
    pub method: String,
    pub url: String,
    pub origin: String,
    pub params: Vec<String>,
    pub headers: Vec<(String, String)>,
    pub body: &'static str,
    pub document: String,
    pub pointer: String,
    pub refusal: Option<String>,
    /// Where `live` is written.
    pub live: Option<Span>,
    paging: Option<Paging>,
    /// The first kept secret a header names (`{secret:s}`), read by the template parser
    /// that checked it.
    pub secret: Option<String>,
}

fn fail(id: &'static str, message: String, span: Span) -> LowerError {
    LowerError { id, message, span }
}

/// The parameters a template may put in as text.
fn textual(ty: &Ty) -> bool {
    matches!(
        ty,
        Ty::String | Ty::Number | Ty::Bool | Ty::Enum(_) | Ty::Id(..)
    )
}

/// Each `{…}` of `template`, with its byte range, or why it has a stray brace.
fn expressions(template: &str) -> Result<Vec<&str>, String> {
    let mut out = Vec::new();
    let mut rest = template;
    loop {
        let open = rest.find('{');
        let close = rest.find('}');
        match (open, close) {
            (None, None) => return Ok(out),
            (Some(o), Some(c)) if o < c => {
                let inner = &rest[o + 1..c];
                if inner.contains('{') {
                    return Err("a `{` opens an expression that never closes".into());
                }
                out.push(inner);
                rest = &rest[c + 1..];
            }
            (Some(_), None) => return Err("a `{` opens an expression that never closes".into()),
            _ => return Err("a `}` closes no expression".into()),
        }
    }
}

/// `scheme://host[:port]`, lowercased, the default port left out, from the
/// literal head of `url`; or why the head names no origin.
fn origin(url: &str) -> Result<String, String> {
    contract_types::normalize_http_origin(url)
}

fn grant(url: &str, serving: bool) -> Result<String, String> {
    if !serving {
        return origin(url);
    }
    if !url.starts_with('/')
        || url.starts_with("//")
        || url.contains('\\')
        || url.trim() != url
        || url.chars().any(char::is_control)
    {
        return Err("`origin serving` needs a root-relative URL beginning with a single slash and containing no backslash or control character".into());
    }
    Ok(exact_plan::Plan::SERVING_ORIGIN.to_owned())
}

/// Whether `name` is an HTTP field name (RFC 9110 §5.6.2, a `token`).
fn token(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b))
}

/// The names referenced by a checked source declaration's headers.
pub fn header_secrets(decl: &SourceDecl) -> impl Iterator<Item = (&str, Span)> {
    decl.lines
        .iter()
        .filter(|line| line.key == "header")
        .filter_map(|line| match line.words.get(1) {
            Some(Bare(value) | Quoted(value)) => Some((value, line.span)),
            _ => None,
        })
        .flat_map(|(value, span)| {
            expressions(value)
                .unwrap_or_default()
                .into_iter()
                .filter_map(move |expr| Some((expr.strip_prefix("secret:")?, span)))
        })
}

/// A kept secret's name, as `secret.keep` takes one.
fn secret_name(name: &str) -> bool {
    (1..=64).contains(&name.len())
        && name.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'_' | b'-')
        })
}

/// Check one declaration against its parameters' types, `params`.
pub(crate) fn check(decl: &SourceDecl, params: &[Ty]) -> Result<Fetch, Vec<LowerError>> {
    let name = &decl.name;
    let mut errors = Vec::new();
    let mut seen: BTreeMap<&str, Span> = BTreeMap::new();
    let mut fetch = Fetch {
        method: String::new(),
        url: String::new(),
        origin: String::new(),
        params: decl.params.iter().map(|p| p.name.clone()).collect(),
        headers: Vec::new(),
        body: "",
        document: String::new(),
        pointer: String::new(),
        refusal: None,
        live: None,
        paging: None,
        secret: None,
    };
    let param = |p: &str| decl.params.iter().position(|q| q.name == p);
    // A `{…}` in a URL or header names a parameter of a textual type; in a
    // header it may name a kept secret.
    let template = |text: &str, secrets: bool| -> Result<(), String> {
        for e in expressions(text)? {
            if let Some(secret) = e.strip_prefix("secret:") {
                if !secrets {
                    return Err(format!("`{{{e}}}`: a kept secret goes in a header, never the URL, which the journal names"));
                }
                if !secret_name(secret) {
                    return Err(format!(
                        "`{{{e}}}`: a secret's name is 1 to 64 of `a-z 0-9 . _ -`"
                    ));
                }
                continue;
            }
            match param(e) {
                Some(i) if textual(&params[i]) => {}
                Some(i) => {
                    return Err(format!(
                        "`{{{e}}}` is a `{}`; a parameter written into a URL or a header is a `string`, `number` or `bool` (a record goes in `body json`)",
                        params[i]
                    ))
                }
                None => {
                    let names: Vec<String> =
                        decl.params.iter().map(|p| format!("`{}`", p.name)).collect();
                    return Err(format!(
                        "`{{{e}}}` names no parameter of `{name}` ({})",
                        if names.is_empty() { "it has none".into() } else { names.join(", ") }
                    ));
                }
            }
        }
        Ok(())
    };
    let serving = decl.lines.iter().any(|l| l.key == "origin");
    let mut method = None;
    for line in &decl.lines {
        let at = line.span;
        let mut bad = |why: String| errors.push(fail("source-line", why, at));
        let key = line.key.as_str();
        let one = || match line.words.as_slice() {
            [Bare(word) | Quoted(word)] => Some(word.clone()),
            _ => None,
        };
        if key != "header" {
            if let Some(first) = seen.insert(key, at) {
                bad(format!(
                    "`{key}` is written twice in `source {name}` (first on line {})",
                    first.line
                ));
                continue;
            }
        }
        match key {
            "origin" => {
                if one().as_deref() != Some(exact_plan::Plan::SERVING_ORIGIN) {
                    bad("Use `origin serving` with a root-relative URL, or write an absolute URL without an origin line.".into());
                }
            }
            "url" => match one() {
                Some(url) => {
                    if url.contains('#') {
                        bad("the URL has no fragment (`#…`): a fragment never reaches the server".into());
                    }
                    match (grant(&url, serving), template(&url, false)) {
                        (Ok(o), Ok(())) => fetch.origin = o,
                        (Err(why), _) | (_, Err(why)) => bad(why),
                    }
                    fetch.url = url;
                }
                None => bad("`url` takes the URL in quotes: `url \"https://api.example.com/items/{id}\"`".into()),
            },
            "method" => match one() {
                Some(m) if METHODS.contains(&m.as_str()) => method = Some(m),
                _ => bad(format!("`method` is one of {}, in capitals", METHODS.map(|m| format!("`\"{m}\"`")).join(", "))),
            },
            "header" => match line.words.as_slice() {
                [Bare(field) | Quoted(field), Bare(value) | Quoted(value)] => {
                    let lower = field.to_ascii_lowercase();
                    if !token(field) {
                        bad(format!("`{field}` is not a header name"));
                    } else if FORBIDDEN.contains(&lower.as_str())
                        || lower.starts_with("proxy-")
                        || lower.starts_with("sec-")
                    {
                        bad(format!("`{field}` is a header the browser sets itself and drops from a request; leave it to the host"));
                    } else if fetch.headers.iter().any(|(n, _)| n.eq_ignore_ascii_case(field)) {
                        bad(format!("the header `{field}` is written twice"));
                    } else if decl.profile == SourceProfile::Shape
                        && lower == "accept"
                        && value.split(',').all(|range| {
                            range.split(';').next().unwrap_or("").trim().eq_ignore_ascii_case("text/event-stream")
                        })
                    {
                        bad(format!("`source {name}` expects one JSON response. This Accept header requests an event stream. Use a JSON endpoint for this source."));
                    } else if let Err(why) = template(value, true) {
                        bad(why);
                    } else if value.contains(['\r', '\n', '\0']) {
                        bad(format!("the header `{field}`'s value has a line break"));
                    }
                    fetch.headers.push((field.clone(), value.clone()));
                }
                _ => bad("`header` takes a name and a value, each in quotes: `header \"Authorization\" \"Bearer {secret:api.token}\"`".into()),
            },
            "body" => match line.words.as_slice() {
                [Bare(word) | Quoted(word)] if word == "json" => fetch.body = "json",
                _ => bad("`body json` sends the parameters as one JSON object; it is the only body a declared source sends".into()),
            },
            "graphql" => match one() {
                Some(document) if !document.trim().is_empty() => {
                    fetch.body = "graphql";
                    fetch.document = document;
                }
                _ => bad("`graphql` takes the operation in quotes: `graphql \"query($id: ID!) { node(id: $id) { id } }\"`".into()),
            },
            key if key == SourceForm::Refusal.word() => {
                if decl.profile != SourceProfile::Shape {
                    bad("Use `refusal` only on an HTTP source that returns JSON.".into());
                } else {
                    match line.refusal_field(false) {
                        Ok(field) => fetch.refusal = field.map(str::to_owned),
                        Err(why) => bad(why.into()),
                    }
                }
            }
            key if key == SourceForm::Live.word() => {
                if !line.words.is_empty() {
                    bad("Write `live` alone on its line. Exact chooses when to ask again.".into());
                } else if decl.profile != SourceProfile::Shape {
                    bad("Use `live` only on an HTTP source that returns JSON.".into());
                }
                fetch.live = Some(at);
            }
            "pointer" => match one() {
                Some(p) if pointer_ok(&p) => fetch.pointer = p,
                _ => bad("`pointer` takes a JSON Pointer in quotes (RFC 6901): `\"/data/items\"`, `\"\"` for the whole reply; `~` is written `~0` and `/` in a key `~1`".into()),
            },
            key if key == SourceForm::Paged.word() || key == "max-pages" => {}
            "parallel" | "concurrency" => errors.push(fail(
                "lower-collection-next-parallel",
                format!("remove `{key}`: request the next page after the current page is accepted"),
                at,
            )),
            other => bad(format!(
                "`{other}` is no line of a `source`: it takes `url`, `origin serving`, `method`, `header`, `body json`, `graphql`, `pointer`, `refusal` and `live`"
            )),
        }
    }
    if !seen.contains_key("url") {
        errors.push(fail(
            "source-line",
            format!("`source {name}` needs a `url` line"),
            decl.span,
        ));
    }
    match paging(decl, &fetch, method.as_deref()) {
        Ok(paging) => fetch.paging = paging,
        Err(error) => errors.push(error),
    }
    if seen.contains_key("graphql") && (seen.contains_key("method") || seen.contains_key("body")) {
        errors.push(fail(
            "source-line",
            format!("`source {name}` is a GraphQL operation, a `POST` of its document and variables: it takes no `method` or `body`"),
            decl.span,
        ));
    }
    fetch.method = match (&method, fetch.body) {
        (_, "graphql") => "POST".into(),
        (Some(m), "json") if m == "GET" => {
            errors.push(fail(
                "source-line",
                format!("`source {name}` sends a body, which a `GET` cannot: name its `method`"),
                decl.span,
            ));
            m.clone()
        }
        (None, "json") => {
            errors.push(fail(
                "source-line",
                format!("`source {name}` sends a body: name its `method` (`\"POST\"`, `\"PUT\"`, `\"PATCH\"`)"),
                decl.span,
            ));
            "POST".into()
        }
        (Some(m), _) => m.clone(),
        (None, _) => "GET".into(),
    };
    let asks = match fetch.body {
        "graphql" => exact_plan::launch_set::is_readonly_graphql_document(&fetch.document),
        _ => matches!(fetch.method.as_str(), "GET" | "POST"),
    };
    if let Some(at) = fetch.live.filter(|_| !asks) {
        errors.push(fail(
            "source-line",
            format!("Remove `live` from `source {name}`. Exact sends a live request again and again, so it takes a `GET`, a `POST` that only reads, or a GraphQL query."),
            at,
        ));
    }
    fetch.secret = (fetch.headers.iter())
        .filter_map(|(_, value)| expressions(value).ok())
        .flatten()
        .find_map(|e| e.strip_prefix("secret:"))
        .map(str::to_string);
    if decl.profile == SourceProfile::RemoteX3rs {
        let is_https = fetch.origin.starts_with("https://");
        let is_loopback = fetch.origin.starts_with("http://127.0.0.1")
            || fetch.origin.starts_with("http://localhost")
            || fetch.origin.starts_with("http://[::1]");
        if !fetch.origin.is_empty() && !is_https && !is_loopback {
            errors.push(fail(
                "source-remote-https",
                format!(
                    "`source {name} as remote X3RS` requires an `https://` origin (or literal loopback in dev/test), got `{}`",
                    fetch.origin
                ),
                decl.span,
            ));
        }
        if seen.contains_key("graphql") || seen.contains_key("pointer") {
            errors.push(fail(
                "source-line",
                format!("`source {name} as remote X3RS` streams binary X3RS frames and takes no `graphql` or `pointer` line"),
                decl.span,
            ));
        }
        if !fetch
            .headers
            .iter()
            .any(|(k, _)| k.eq_ignore_ascii_case("accept"))
        {
            fetch
                .headers
                .push(("Accept".into(), "application/vnd.exact.x3rs+bin".into()));
        }
    }
    if errors.is_empty() {
        Ok(fetch)
    } else {
        Err(errors)
    }
}

fn paging(
    decl: &SourceDecl,
    fetch: &Fetch,
    method: Option<&str>,
) -> Result<Option<Paging>, LowerError> {
    let line = |key| decl.lines.iter().find(|line| line.key == key);
    let cap = line("max-pages");
    let Some(next) = line(SourceForm::Paged.word()) else {
        return cap.map_or(Ok(None), |cap| {
            Err(fail(
                "lower-collection-max-pages",
                "declare `next` before setting `max-pages`".into(),
                cap.span,
            ))
        });
    };
    let bad = |id, message: &str| fail(id, message.into(), next.span);
    if method.is_some_and(|m| m != "GET") || !fetch.body.is_empty() {
        return Err(bad(
            "lower-collection-next-method",
            "use `GET` without `body json` or `graphql` for `next`",
        ));
    }
    let max_pages = match cap {
        None => 50,
        Some(cap) => {
            let pages = match cap.words.as_slice() {
                [Number(text)] if text.bytes().all(|b| b.is_ascii_digit()) => text.parse().ok(),
                _ => None,
            };
            pages.filter(|n| (1..=1000).contains(n)).ok_or_else(|| {
                fail(
                    "lower-collection-max-pages",
                    "write `max-pages` with an unquoted integer from 1 to 1000".into(),
                    cap.span,
                )
            })?
        }
    };
    let next = match next.words.as_slice() {
        [Bare(link)] if link == "link" => Paging::new(max_pages, None),
        [Bare(from), Quoted(pointer), Bare(query), Quoted(param)]
            if from == "from" && query == "query" =>
        {
            let cursor = parse_field_pointer(pointer).ok_or_else(|| {
                bad(
                    "lower-collection-next-pointer",
                    "give `next from` a nonempty RFC 6901 JSON Pointer with at most 127 tokens",
                )
            })?;
            let items = parse_field_pointer(&fetch.pointer).unwrap_or_default();
            if items.starts_with(&cursor) || cursor.starts_with(&items) {
                return Err(bad(
                    "lower-collection-next-overlap",
                    "give the items and cursor disjoint JSON Pointers",
                ));
            }
            if !paging_query_param_ok(param) {
                return Err(bad("lower-collection-next-query", "use a query parameter name of 1 to 256 bytes without whitespace, control characters, or `?&=#`"));
            }
            if paging_query_collision(&fetch.url, param) {
                return Err(fail("lower-collection-next-query", format!("remove the `{param}` parameter from `url` or choose a different name for `next`"), next.span));
            }
            Paging::new(max_pages, Some((pointer.clone(), param.clone())))
        }
        [Bare(mode), ..] if mode == "offset" || mode == "page" => {
            return Err(bad(
                "lower-collection-next-offset",
                r#"use `next from "/cursor" query "cursor"` or `next link`"#,
            ));
        }
        _ => {
            return Err(bad(
                "lower-collection-next",
                r#"write `next from "/cursor" query "cursor"` or `next link`"#,
            ))
        }
    };
    Ok(Some(next))
}

type Signatures = BTreeMap<String, (Vec<Ty>, Ty)>;

/// Where an action calls the named source, optionally including command sends.
pub fn send_using(body: &[Stmt], name: &str, commands: bool) -> Option<Span> {
    body.iter().find_map(|stmt| match stmt {
        Stmt::Send { source, span, .. } if source == name => Some(*span),
        Stmt::Command {
            name: source, span, ..
        } if commands && source == name => Some(*span),
        Stmt::If {
            then, otherwise, ..
        } => send_using(then, name, commands).or_else(|| send_using(otherwise, name, commands)),
        Stmt::Match { some, none, .. } => {
            send_using(&some.1, name, commands).or_else(|| send_using(none, name, commands))
        }
        Stmt::MatchArms { arms, .. } => arms
            .iter()
            .find_map(|arm| send_using(&arm.body, name, commands)),
        Stmt::Call { body, .. } => send_using(body, name, commands),
        Stmt::Let { .. }
        | Stmt::Assign { .. }
        | Stmt::Command { .. }
        | Stmt::Send { .. }
        | Stmt::Refresh { .. }
        | Stmt::More { .. }
        | Stmt::Retry { .. } => None,
    })
}

impl crate::Lowerer<'_> {
    /// Check every `source` of `file`, and make each one a call uses the
    /// signature in `sources`: the calls' agreed one must be the declared
    /// one (`type-source-declared`). The checked requests of the used ones,
    /// by name.
    pub(crate) fn declared_sources(
        &mut self,
        file: &contract_syntax::File,
        sources: &mut Signatures,
    ) -> Result<BTreeMap<String, Fetch>, Vec<LowerError>> {
        let mut errors = Vec::new();
        let mut out = BTreeMap::new();
        for decl in &file.sources {
            let name = &decl.name;
            let resolve = |t: &contract_syntax::TypeExpr| {
                self.types
                    .shapes
                    .resolve(t)
                    .map_err(|e| fail(e.id, e.message, e.span))
            };
            let params: Result<Vec<Ty>, _> = (decl.params.iter())
                .map(|p| resolve(p.ty.as_ref().expect("a source's parameter is typed")))
                .collect();
            let (params, shape) = match (params, resolve(&decl.shape)) {
                (Ok(p), Ok(s)) => (p, s),
                (Err(e), _) | (_, Err(e)) => {
                    errors.push(e);
                    continue;
                }
            };
            let owned = if exact_plan::is_account_source(name) {
                Some("the account host's")
            } else if exact_plan::runner_owned_source(name) {
                Some("the runner's own")
            } else if file.modules.iter().any(|m| &m.name == name) {
                Some("a native module's")
            } else {
                None
            };
            if let Some(whose) = owned {
                errors.push(fail(
                    "source-declared-taken",
                    format!(
                        "`{name}` is {whose} source; a declared source takes a name of its own"
                    ),
                    decl.span,
                ));
                continue;
            }
            let mut fetch = match check(decl, &params) {
                Ok(f) => f,
                Err(e) => {
                    errors.extend(e);
                    continue;
                }
            };
            let Some((used, answers)) = sources.get(name) else {
                continue;
            };
            if let Some(paging) = fetch.paging.take() {
                let resources = file.components.iter().flat_map(|c| &c.resources);
                let actions = file.components.iter().flat_map(|c| &c.actions);
                let used = resources
                    .filter_map(|r| match &r.placeholder {
                        _ if r.source == *name => Some(r.span),
                        Some(p) if p.source == *name => Some(p.span),
                        _ => None,
                    })
                    .chain(actions.filter_map(|a| send_using(&a.body, name, false)))
                    .next();
                let origin = self.origin.as_mut().filter(|o| o.serves(name));
                if let (None, Some(origin)) = (used, origin) {
                    origin.set_paging(paging);
                } else {
                    errors.push(fail(
                        "lower-source-paged-resource",
                        format!("use `{name}` through its served collection or remove `next` for a single reply"),
                        used.unwrap_or(decl.span),
                    ));
                    continue;
                }
            }
            if let Some((why, at)) = fetch.live.and_then(|_| not_live(file, name)) {
                errors.push(fail("source-live-use", why, at));
                continue;
            }
            let fits = |used: &Ty, declared: &Ty| {
                used.unify(declared).as_ref() == Some(declared)
                    || (*declared == Ty::String && matches!(used, Ty::Enum(_)))
            };
            let same = used.len() == params.len()
                && used.iter().zip(&params).all(|(u, d)| fits(u, d))
                && answers == &shape;
            if !same {
                let list = |ts: &[Ty]| {
                    ts.iter()
                        .map(|t| t.to_string())
                        .collect::<Vec<_>>()
                        .join(", ")
                };
                errors.push(fail(
                    "type-source-declared",
                    format!(
                        "`{name}` is declared `({}) as shape {shape}`, and called as `({}) as shape {answers}`: a call passes the declared parameters and declares the same shape",
                        list(&params),
                        list(used)
                    ),
                    decl.span,
                ));
                continue;
            }
            sources.insert(name.clone(), (params, shape));
            out.insert(name.clone(), fetch);
        }
        if errors.is_empty() {
            Ok(out)
        } else {
            Err(errors)
        }
    }
}

/// The first use of live source `name` that is not a resource with one answer.
fn not_live(file: &contract_syntax::File, name: &str) -> Option<(String, Span)> {
    let again = "Declare a second source without `live` for it";
    let resources = file.components.iter().flat_map(|c| &c.resources);
    let resource = resources.filter_map(|r| {
        let form = match (&r.placeholder, &r.each, &r.pages) {
            (Some(p), ..) if p.source == name => {
                return Some((
                    format!("`{name}` is `live`, and a placeholder is asked once. {again}."),
                    p.span,
                ));
            }
            _ if r.source != name => return None,
            (_, Some(each), _) => ("for", each.span),
            (_, _, Some(pages)) => ("pages", pages.span),
            _ => return None,
        };
        let why = format!("`{name}` is `live`, which works on a resource with one answer. Remove `live` from `{name}`, or `{}` from `{}`.", form.0, r.name);
        Some((why, form.1))
    });
    let actions = file.components.iter().flat_map(|c| &c.actions);
    let sends = actions
        .filter_map(|a| send_using(&a.body, name, false))
        .map(|at| (format!("`{name}` is `live`, so it is asked again and again, and a `send` must happen once. {again}."), at));
    let served = file.collections().iter().filter_map(|c| {
        let from = c.served.as_ref().filter(|f| f.source == name)?;
        let why = format!(
            "`{name}` is `live`, and collection `{}` reads its source once. {again}.",
            c.name
        );
        Some((why, from.span))
    });
    resource.chain(sends).chain(served).next()
}

/// RFC 6901: empty, or `/` and reference tokens in which `~` is `~0` or `~1`.
fn pointer_ok(p: &str) -> bool {
    (p.is_empty() || p.starts_with('/'))
        && p.match_indices('~')
            .all(|(i, _)| matches!(p.as_bytes().get(i + 1), Some(b'0' | b'1')))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_origin_is_the_literal_head_of_the_url() {
        // A URL that is its origin alone ends the authority at its end.
        assert_eq!(
            origin("https://api.example.com"),
            Ok("https://api.example.com".into())
        );
        assert_eq!(
            origin("http://127.0.0.1:8080"),
            Ok("http://127.0.0.1:8080".into())
        );
        assert_eq!(
            origin("https://API.example.com/v1/{id}"),
            Ok("https://api.example.com".into())
        );
        assert_eq!(
            origin("https://api.example.com:443/x"),
            Ok("https://api.example.com".into())
        );
        assert_eq!(
            origin("http://127.0.0.1:8080/x?q={q}"),
            Ok("http://127.0.0.1:8080".into())
        );
        assert_eq!(origin("http://[::1]:80/x"), Ok("http://[::1]".into()));
        assert!(origin("https://{host}/x").is_err());
        assert!(origin("https://api.example.com{path}").is_err());
        assert!(origin("ftp://example.com/x").is_err());
        assert!(origin("https://user@example.com/x").is_err());
        assert!(origin("/relative").is_err());
    }

    #[test]
    fn a_serving_grant_accepts_only_a_root_relative_path() {
        assert_eq!(
            grant("/api/{id}", true).unwrap(),
            exact_plan::Plan::SERVING_ORIGIN
        );
        assert!(grant("/api/{id}", false).is_err());
        for url in [
            "//other/path",
            "/\\other/path",
            "https://example.com/path",
            "relative",
            "/x\ny",
            "/x ",
        ] {
            assert!(grant(url, true).is_err(), "{url:?}");
        }
    }

    #[test]
    fn braces_open_and_close_expressions() {
        assert_eq!(expressions("a{b}c{d}"), Ok(vec!["b", "d"]));
        assert!(expressions("a{b").is_err());
        assert!(expressions("a}b").is_err());
        assert!(expressions("a{{b}}").is_err());
    }

    #[test]
    fn a_pointer_is_rfc_6901s() {
        assert!(pointer_ok(""));
        assert!(pointer_ok("/data/items/0"));
        assert!(pointer_ok("/a~1b/~0c"));
        assert!(!pointer_ok("data.items"));
        assert!(!pointer_ok("/a~2"));
    }
}
