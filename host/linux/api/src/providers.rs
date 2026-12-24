//! A linked presenter accepts only its own app and provider inputs (LLP 1231.000 D29).
use super::*;
use exact_module_schema::local::{provider_interface, NOTIFICATIONS};

pub fn reminders(plan: &Plan) -> bool {
    plan.modules
        .iter()
        .any(|m| provider_interface(plan.str(m.package)) == NOTIFICATIONS)
}

pub fn describe(root: &Path, p: &Plan, dev: bool, input: [u8; 32]) -> Result<App, String> {
    describe_inner(root, p, dev, Some(Payload::Providers(input)))
}

pub(super) fn validate(app: &App, plan: &Plan) -> Result<(), String> {
    if app.provider(plan) != Provider::Providers
        || (plan.modules.is_empty()
            && plan.views.is_empty()
            && !exact_core_plan::clipboard_writer_required(plan))
        || plan
            .views
            .iter()
            .any(|v| !plan.str(v.package).starts_with("local/"))
        || app.workspace.is_some()
        || plan.modules.iter().any(|m| {
            if provider_interface(plan.str(m.package)) == NOTIFICATIONS {
                return !plan.str(m.package).starts_with("local/")
                    || m.live
                    || !m.send
                    || plan.str(m.declared) != "scheduleLocal"
                    || !plan.str(m.request).starts_with("schema:local:");
            }
            m.live
                || !(plan.str(m.package).starts_with("local/")
                    || exact_core_plan::clipboard_module(plan, m))
                || !plan.str(m.request).starts_with("schema:core:")
        })
    {
        return Err(
            "Use Linux providers for local operations, views, reminders or clipboard writes without streams.".into(),
        );
    }
    network(app, plan)
}

pub fn links(plan: &Plan) -> exact_core_plan::Links {
    exact_core_plan::Links {
        clipboard: Some(exact_core_plan::admit_clipboard::<true>),
        ..desktop_links()
    }
    .with_clipboard_writer(exact_core_plan::clipboard_writer_required(plan))
}

#[derive(Clone, Copy)]
pub enum Transport {
    Offline,
    Reads,
    Sends,
}

pub fn transport(app: &App, plan: &Plan) -> Transport {
    if plan.fetches.iter().any(|f| plan.str(f.method) != "GET") {
        Transport::Sends
    } else if app.images.remote() || !plan.fetches.is_empty() {
        Transport::Reads
    } else {
        Transport::Offline
    }
}

pub fn decode(bytes: &[u8], expected: [u8; 32]) -> Result<(App, Plan), String> {
    if Sha256::digest(bytes)[..] != expected {
        return Err("Linux executable and application come from different builds".into());
    }
    let (mut header, payload) = unpack(bytes)?;
    let (identity, data) = payload
        .split_at_checked(32)
        .ok_or("missing Linux module identity")?;
    header.app.payload = Some(Payload::Providers(identity.try_into().unwrap()));
    let plan = Plan::decode(data).map_err(|e| format!("{e:?}"))?;
    Ok((validate_header::<false, true>(header, &plan)?, plan))
}
