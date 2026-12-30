//! Declared HTTP reads (LLP 1197 D1). Only the `reads` feature links a network client.
use crate::Sources;
use exact_plan::Plan;

#[cfg(not(feature = "reads"))]
type Carrier = ();

/// A plan without HTTP starts no network threads.
#[cfg(all(feature = "reads", not(feature = "storage")))]
type Carrier = Option<display::reads::Reads>;

/// The embedding can answer the requests itself.
#[cfg(feature = "storage")]
type Carrier = Option<Box<dyn display::Http>>;

/// A display session with the read carrier this build links.
pub type Host<C = ()> = display::Host<C, Carrier>;

#[cfg(feature = "loopback")]
pub(crate) fn local<C: Sources>(calls: &C) -> Option<&crate::LocalGet> {
    calls.local_get()
}

#[cfg(not(feature = "loopback"))]
pub(crate) fn local<C: Sources>(_: &C) -> Option<std::convert::Infallible> {
    None
}

/// Explain an image this display cannot show.
pub(crate) fn no_pictures(_plan: &Plan) -> String {
    #[cfg(feature = "web-pictures")]
    if let Some(source) = local_picture(_plan) {
        return format!("`{source}`: Windows shows a picture from HTTPS or numeric loopback HTTP");
    }
    "This display cannot show a picture. Build exact-windows with --features web-pictures.".into()
}

/// A literal image source that no request can reach would stay blank.
#[cfg(feature = "web-pictures")]
fn local_picture(plan: &Plan) -> Option<&str> {
    use exact_core_plan::vocab::{NodeType, PropId};
    let images = plan
        .nodes
        .iter()
        .filter(|node| node.node_type == NodeType::Image as u8);
    let sources = images.flat_map(|node| node.bindings.iter().map(|id| plan.binding(id)));
    sources
        .filter(|b| b.kind == exact_plan::BindingKind::Prop && b.id == PropId::ImageSource as u16)
        .filter_map(|b| exact_core_plan::direct(plan.code(b.expr), exact_plan::Opcode::Str))
        .map(|id| plan.str(exact_plan::StrId(id)))
        .find(|source| !source.is_empty() && !exact_linux_api::read_url(source))
}

/// Whether the display can show the plan's images.
pub(crate) fn pictures<C: Sources>(_plan: &Plan, _calls: &C) -> bool {
    #[cfg(feature = "picture-preview")]
    if !C::NAMES.is_empty() && _calls.preview().is_some() {
        return true;
    }
    #[cfg(feature = "artwork")]
    if _calls.artwork().is_some() {
        return true;
    }
    web_pictures(_plan, _calls)
}

/// A window's own provider takes precedence over the network.
fn web_pictures<C: Sources>(_plan: &Plan, _calls: &C) -> bool {
    #[cfg(feature = "artwork")]
    if _calls.artwork().is_some() {
        return crate::artwork::remote(_plan);
    }
    #[cfg(feature = "web-pictures")]
    if _calls.preview().is_none() {
        let image = exact_core_plan::vocab::NodeType::Image as u8;
        return _plan.nodes.iter().any(|node| node.node_type == image)
            && local_picture(_plan).is_none();
    }
    false
}

/// Whether the window can run without a network worker or its wake.
pub(crate) fn offline<C: Sources>(plan: &Plan, calls: &C) -> bool {
    plan.fetches.is_empty() && !web_pictures(plan, calls)
}

#[cfg(feature = "picture-preview")]
type Install<C> = Box<dyn FnOnce(&mut Host<C>) -> Result<(), String>>;

#[cfg(feature = "picture-preview")]
pub(crate) fn provider<C: Sources>(
    _plan: &Plan,
    calls: &C,
    _http: &Carrier,
    _wake: std::sync::Weak<impl Fn() + Send + Sync + 'static>,
    #[cfg(feature = "artwork")] detail: crate::detail::Detail,
) -> Result<Option<Install<C>>, String> {
    if let Some(preview) = calls.preview().cloned() {
        return Ok(Some(Box::new(move |host| {
            host.smooth_pictures_with(Box::new(move |key| preview.take(key)));
            Ok(())
        })));
    }
    #[cfg(feature = "artwork")]
    if let Some(artwork) = calls.artwork().cloned() {
        let web = match web_pictures(_plan, calls) {
            true => Some(crate::web_pictures::open(
                artwork.codec.clone(),
                detail.clone(),
                display::Http::pictures(_http).cloned(),
                _wake.clone(),
            )?),
            false => None,
        };
        let (pictures, artist) = crate::artwork::pictures(artwork, web, detail, _wake);
        return Ok(Some(Box::new(move |host| {
            host.still_pictures_with(pictures);
            host.artwork_with(artist)
        })));
    }
    #[cfg(feature = "web-pictures")]
    if web_pictures(_plan, calls) {
        let (pictures, _) = crate::web_pictures::open(
            Default::default(),
            Default::default(),
            display::Http::pictures(_http).cloned(),
            _wake,
        )?;
        return Ok(Some(Box::new(move |host| {
            host.still_pictures_with(pictures);
            Ok(())
        })));
    }
    Ok(None)
}

/// The first turn can start a read, so connect the workers before the session boots.
#[cfg(not(feature = "storage"))]
pub(crate) fn open<C: Sources>(
    _plan: &Plan,
    _calls: &C,
    _wake: std::sync::Weak<impl Fn() + Send + Sync + 'static>,
) -> Result<Carrier, String> {
    #[cfg(feature = "reads")]
    if !_plan.fetches.is_empty() && local(_calls).is_none() {
        return display::reads::Reads::open().map(Some);
    }
    Ok(Carrier::default())
}

/// The embedding's own carrier, or the shared one for a plan that only reads.
#[cfg(feature = "storage")]
pub(crate) fn open<C: Sources>(
    plan: &Plan,
    calls: &C,
    wake: std::sync::Weak<impl Fn() + Send + Sync + 'static>,
) -> Result<Carrier, String> {
    let wake = move || {
        if let Some(wake) = wake.upgrade() {
            wake();
        }
    };
    let mut http = calls.http(plan, std::sync::Arc::new(wake))?;
    if http.is_none() && !plan.fetches.is_empty() && local(calls).is_none() {
        http = Some(Box::new(display::reads::Reads::open()?));
    }
    Ok(http)
}

#[cfg(not(feature = "reads"))]
pub(crate) fn admit(_: &Plan) -> Result<(), String> {
    Err("This app loads data over HTTP. Build exact-windows with --features reads.".into())
}

/// The plan declares each URL, as on Linux (LLP 1231.000).
#[cfg(feature = "reads")]
pub(crate) fn admit(plan: &Plan) -> Result<(), String> {
    for read in plan.fetches.iter() {
        // A compile for Windows accepts this address only for a request that Windows never makes.
        if plan.str(read.origin) == Plan::SERVING_ORIGIN && plan.page_platform() == Some("windows")
        {
            continue;
        }
        if plan.str(read.method) != "GET"
            || !plan.str(read.body).is_empty()
            || !exact_linux_api::request_headers(plan, &read)
            || !exact_linux_api::read_url(plan.str(read.url))
        {
            return Err(format!(
                "`{}` {}: Windows needs GET over HTTPS or numeric loopback HTTP without a body. {}",
                plan.str(read.method),
                plan.str(read.url),
                exact_linux_api::HEADERS_REPAIR
            ));
        }
    }
    Ok(())
}

#[cfg(all(test, feature = "reads"))]
mod tests {
    use super::*;

    /// Only a compile for Windows judged that no request of Windows needs the page's server.
    #[test]
    fn a_plan_for_windows_can_keep_a_path_of_the_web_page() {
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
        assert!(admit(&plan).is_err());
        plan.bind_page_target("windows").unwrap();
        assert_eq!(admit(&plan), Ok(()));
    }
}
