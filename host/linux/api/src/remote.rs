//! The addresses a Linux app may open or read, and the requests its plan may declare.
use super::{
    clock,
    streams::{declared_url, sends_headers, socket_message},
    App, Provider,
};
use exact_plan::{FetchesRow, Plan};

pub const LOOPBACK_CLIENT_HEADER: &str = "X-Exact-Loopback-Client";

pub const HEADERS_REPAIR: &str = "For a page GET, omit `Accept` and `{secret:…}`. Pass the token as a source argument. On POST and PATCH the only custom header is `X-Exact-Loopback-Client`. On every method it requires http://127.0.0.1 or http://[::1] and a fixed value of 1 to 64 letters, digits, dots, hyphens or underscores.";

/// Whether `value` may name the app, in public, to the local service at `url`.
pub fn loopback_client(url: &str, value: &str) -> bool {
    url.starts_with("http://")
        && read_url(url)
        && (1..=64).contains(&value.len())
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
}

/// Whether a request names the app to a local service.
pub fn names_client(plan: &Plan) -> bool {
    plan.fetches.iter().any(|request| {
        plan.fetch_parts(request.headers)
            .any(|(name, _)| name.eq_ignore_ascii_case(LOOPBACK_CLIENT_HEADER))
    })
}

/// Whether a resource sends a `POST` that is no GraphQL document. A presenter can predate that.
pub fn asks_by_post(plan: &Plan) -> bool {
    plan.fetches.iter().any(|request| {
        let source = plan.sources.get(request.source.0 as usize);
        plan.str(request.method) == "POST"
            && plan.str(request.body) != "graphql"
            && source.is_some_and(|s| plan.resources.iter().any(|r| r.source == s.name))
    })
}

/// Only an account fills a secret. For an ordinary GET the engine supplies Accept.
/// A picture source can choose its own format (LLP 1162.003).
pub fn request_headers(plan: &Plan, request: &FetchesRow) -> bool {
    plan.fetch_parts(request.headers).all(|(name, value)| {
        if name.eq_ignore_ascii_case(LOOPBACK_CLIENT_HEADER) {
            loopback_client(plan.str(request.url), value)
        } else if plan.str(request.method) == "GET" {
            !value.contains("{secret:")
                && (!name.eq_ignore_ascii_case("accept") || plan.answers_picture(request))
        } else {
            name.eq_ignore_ascii_case("content-type")
                && value == "application/json"
                && !plan.str(request.body).is_empty()
        }
    })
}

/// An older presenter can read a picture with headers but refuse a page that uses them.
pub fn reads_with_headers(plan: &Plan) -> bool {
    plan.fetches
        .iter()
        .any(|r| !r.headers.is_empty() && plan.str(r.method) == "GET" && !plan.answers_picture(&r))
}

/// The compiler expands path arguments. An argument must never select an authority.
pub fn read_url(url: &str) -> bool {
    let Some((scheme, rest)) = url.split_once("://") else {
        return false;
    };
    let host = rest.split(['/', '?']).next().unwrap_or_default();
    if host.contains(['@', '{', '}']) || url.contains(['#', '\\']) {
        return false;
    }
    let Ok(authority) = host.parse::<http::uri::Authority>() else {
        return false;
    };
    let name = authority.host();
    if name.is_empty() || (name.len() != host.len() && authority.port_u16().is_none()) {
        return false;
    }
    match scheme {
        "https" => true,
        "http" => matches!(name, "127.0.0.1" | "[::1]"),
        _ => false,
    }
}

/// Whether `url` is what [`read_url`] accepts, with the scheme of a WebSocket.
pub fn socket_url(url: &str) -> bool {
    let rest = url.strip_prefix("ws");
    rest.is_some_and(|rest| read_url(&format!("http{rest}")))
}

/// The address rule for WebSocket sources on both desktop hosts.
pub fn invalid_socket_url(url: &str) -> Option<&'static str> {
    (url.starts_with("ws") && !socket_url(url)).then_some(
        "Use wss:// for a WebSocket, or ws:// on a numeric loopback address (127.0.0.1 or [::1]) in a development build.",
    )
}

pub fn web_link(value: &str) -> bool {
    let base = value.split('#').next().unwrap_or_default();
    value.starts_with("https://") && read_url(base) && value.chars().all(|c| !c.is_control())
}

// Reserve host facts before matching operations. A URL cannot claim the
// same slot and a second slot cannot masquerade as the same source.
pub(crate) fn window_sources(
    app: &App,
    plan: &Plan,
    provider: Provider,
) -> Result<std::collections::BTreeSet<usize>, String> {
    let mut ids = std::collections::BTreeSet::new();
    let mut names = std::collections::BTreeSet::new();
    for (id, source) in plan.sources.iter().enumerate() {
        let name = plan.str(source.name);
        if !names.insert(name) {
            return Err("duplicate Linux data source".into());
        }
        if matches!(name, "exactPage" | "exactViewport")
            || name == "exactGeometry" && super::presenter::list_geometry(plan)
        {
            let window = provider.data_commands() || super::module_commands(app, plan);
            if !window && !plan.split_source(source.name) {
                return Err("Linux window facts require a window presenter".into());
            }
            ids.insert(id);
        }
        // Its two zeros need no window.
        if name == exact_plan::FRAMES || name == "exactTime" && clock(app, plan) {
            ids.insert(id);
        }
        if name == "exactSurface" && app.surfaces.is_some() {
            ids.insert(id);
        }
    }
    Ok(ids)
}

pub(crate) fn network(app: &App, plan: &Plan) -> Result<(), String> {
    if app.provider(plan).submits() && plan.app_id != app.id {
        return Err("use the declared app id for Linux submissions".into());
    }
    let mut sources = window_sources(app, plan, app.provider(plan))?;
    for call in plan.modules.iter() {
        if call.source.0 as usize >= plan.sources.len() || !sources.insert(call.source.0 as usize) {
            return Err("each Linux module operation needs its own source".into());
        }
    }
    #[cfg(all(feature = "providers", feature = "queries"))]
    if matches!(&app.payload, Some(super::Payload::Providers(data)) if data.has_queries()) {
        for name in exact_core_plan::app_source_names(plan) {
            if !plan
                .resources
                .iter()
                .any(|row| plan.str(row.source) == name)
            {
                return Err("Linux live Rust expects declared resource queries".into());
            }
            sources.extend(plan.sources.iter().position(|s| plan.str(s.name) == name));
        }
    }
    for read in plan.fetches.iter() {
        let method = plan.str(read.method);
        let body = plan.str(read.body);
        let source = plan
            .sources
            .get(read.source.0 as usize)
            .ok_or("missing Linux source")?
            .name;
        if method != "GET" && plan.resources.iter().any(|r| r.source == source) {
            let reads = body != "graphql"
                || exact_plan::launch_set::is_readonly_graphql_document(plan.str(read.document));
            if method != "POST" || !reads {
                return Err(format!(
                    "a Linux resource needs GET, or a POST that only reads. Change `{}`, or send it from an action",
                    plan.str(source)
                ));
            }
        }
        // A compile for Linux accepts this address only for a request that Linux never makes.
        if plan.str(read.origin) == Plan::SERVING_ORIGIN
            && plan.page_platform() == Some("linux")
            && sources.insert(read.source.0 as usize)
        {
            continue;
        }
        // The connection carries the message, so it has no address of its own.
        let message = socket_message(&app.streams, plan, &read);
        let headers = request_headers(plan, &read);
        let valid = match method {
            _ if message => true,
            "GET" => body.is_empty() && (headers || sends_headers(&app.streams, plan, &read)),
            "POST" | "PATCH" => matches!(body, "" | "json" | "graphql") && headers,
            _ => false,
        };
        if !valid
            || !sources.insert(read.source.0 as usize)
            || !(message || declared_url(&app.streams, plan, &read))
        {
            if let Some(why) = invalid_socket_url(plan.str(read.url)) {
                return Err(format!("Linux cannot open `{}`. {why}", plan.str(read.url)));
            }
            return Err(format!("Linux needs GET or a JSON POST or PATCH over HTTPS or numeric loopback HTTP. {HEADERS_REPAIR}"));
        }
    }
    if sources.len() != plan.sources.len() {
        return Err("Linux needs a declared URL for every remote source".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_resource_asks_with_a_post_unless_its_document_writes() {
        let app: App =
            serde_json::from_str(r#"{"id":"dev.example.preview","name":"Preview","dev":true}"#)
                .unwrap();
        let check = |lines: &str| {
            let mut plan = contract::compile(&format!(
                r#"source preview(excerpt: string) -> string:
  url "https://example.test/preview"
{lines}
component App:
  state draft = "a quoted excerpt"
  resource shown = preview(draft)
  view:
    text shown
"#
            ))
            .unwrap();
            plan.app_id.clone_from(&app.id);
            network(&app, &plan)
                .map(|()| crate::presenter::package_protocol(&app, &plan).ends_with("-posts"))
        };
        // A presenter that sends only GraphQL for a resource refuses the marked package.
        for (lines, marked) in [
            ("  method \"POST\"\n  body json\n  readonly\n", true),
            ("  method \"POST\"\n  body json\n", true),
            ("  method \"POST\"\n", true),
            (
                "  graphql \"query Find($excerpt: String) { find(text: $excerpt) }\"\n",
                false,
            ),
            ("  method \"GET\"\n", false),
        ] {
            assert_eq!(check(lines), Ok(marked), "{lines}");
        }
        for lines in [
            "  method \"PATCH\"\n  body json\n",
            "  graphql \"mutation Add($excerpt: String) { add(text: $excerpt) }\"\n",
        ] {
            let refusal = check(lines).unwrap_err();
            assert!(refusal.contains("`preview`"), "{lines}: {refusal}");
        }
    }

    /// Only a compile for Linux judged that no request of Linux needs the page's server.
    #[test]
    fn a_plan_for_linux_can_keep_a_path_of_the_web_page() {
        let app: App =
            serde_json::from_str(r#"{"id":"dev.example.client","name":"Client","dev":true}"#)
                .unwrap();
        let mut plan = contract::compile(
            r#"type Page = { platform: string }
source items() -> string:
  origin serving
  url "/items"
component App:
  resource page = exactPage() as shape Page
  resource value = items() when page.platform == "web" as shape string else empty()
  view:
    text value
"#,
        )
        .unwrap();
        plan.app_id.clone_from(&app.id);
        assert!(network(&app, &plan).is_err());
        plan.bind_page_target("linux").unwrap();
        assert_eq!(network(&app, &plan), Ok(()));
    }

    #[test]
    fn only_a_get_sends_headers_and_the_client_identifier_stays_on_loopback() {
        let app: App =
            serde_json::from_str(r#"{"id":"dev.example.client","name":"Client","dev":true}"#)
                .unwrap();
        let check = |method: &str, url: &str, headers: &[(&str, &str)]| {
            let calls = match method {
                "GET" => "  resource subject = mailbox(\"inbox\") as shape string\n  view:\n    text subject\n",
                _ => "  mutation subject as shape string\n  action file:\n    send subject = mailbox(\"inbox\")\n  view:\n    button \"File\" press=file\n",
            };
            let headers: String = headers
                .iter()
                .map(|(name, value)| format!("  header \"{name}\" \"{value}\"\n"))
                .collect();
            let mut plan = contract::compile(&format!(
                r#"source mailbox(name: string) -> string:
  url "{url}"
  method "{method}"
{headers}
component Inbox:
{calls}"#
            ))
            .unwrap();
            plan.app_id.clone_from(&app.id);
            network(&app, &plan)
        };
        let marker = (LOOPBACK_CLIENT_HEADER, "mail-reader");
        let local = "http://127.0.0.1:1/{name}";
        let long = "a".repeat(65);
        let reader = "https://example.test/{name}";
        let own = [
            (reader, &[("Authorization", "Bearer {name}")][..]),
            (local, &[("Content-Type", "application/json")]),
            (local, &[marker, ("X-Key", "k")]),
        ];
        for method in ["GET", "POST", "PATCH"] {
            for (url, headers) in own {
                let sent = check(method, url, headers);
                assert_eq!(
                    sent.is_ok(),
                    method == "GET",
                    "{method} {headers:?}: {sent:?}"
                );
            }
            for url in [local, "http://[::1]:1/{name}"] {
                assert_eq!(check(method, url, &[marker]), Ok(()), "{method}");
            }
            for (url, headers) in [
                ("https://example.test/{name}", &[marker][..]),
                ("https://127.0.0.1:1/{name}", &[marker]),
                (local, &[(LOOPBACK_CLIENT_HEADER, "two words")]),
                (local, &[(LOOPBACK_CLIENT_HEADER, "")]),
                (local, &[(LOOPBACK_CLIENT_HEADER, long.as_str())]),
                (local, &[(LOOPBACK_CLIENT_HEADER, "{name}")]),
            ] {
                let refusal =
                    check(method, url, headers).expect_err(&format!("{method} {url} {headers:?}"));
                assert!(refusal.contains(LOOPBACK_CLIENT_HEADER), "{refusal}");
            }
        }
    }

    #[test]
    fn a_picture_source_sends_its_headers_and_needs_a_presenter_that_keeps_pictures() {
        let app: App =
            serde_json::from_str(r#"{"id":"dev.example.photos","name":"Photos","dev":true}"#)
                .unwrap();
        let check = |shape: &str, name: &str, value: &str| {
            let mut plan = contract::compile(&format!(
                r#"source thumb(id: string, token: string) -> {shape}:
  url "https://photos.example/{{id}}"
  header "{name}" "{value}"
component App:
  resource picture = thumb("a", "t")
  view:
    text "Photo"
"#
            ))
            .unwrap();
            plan.app_id.clone_from(&app.id);
            network(&app, &plan)
                .map(|()| crate::presenter::package_protocol(&app, &plan).contains("-pictures"))
        };
        assert_eq!(check("Image", "Authorization", "Bearer {token}"), Ok(true));
        assert_eq!(check("Image", "X-Key", "k"), Ok(true));
        for (shape, name, value) in [
            ("string", "Accept", "application/xml"),
            ("string", "Authorization", "Bearer {secret:token}"),
            ("Image", "Authorization", "Bearer {secret:token}"),
            // This header names the app to a service on the same computer.
            ("Image", LOOPBACK_CLIENT_HEADER, "photos"),
        ] {
            let refusal = check(shape, name, value).unwrap_err();
            assert!(refusal.contains(HEADERS_REPAIR), "{name}: {refusal}");
        }
    }
}
