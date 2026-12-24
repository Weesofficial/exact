//! The package worker serializes posts and withdrawals for one session (LLP 1231.000 D29).
use super::*;
use gtk4::{gio, glib, prelude::*};
use std::collections::BTreeSet;
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::time::Duration;

const MAX_REMINDERS: usize = 128;
const DESKTOP: &str = "org.freedesktop.portal.Desktop";
const PATH: &str = "/org/freedesktop/portal/desktop";
const INTERFACE: &str = "org.freedesktop.portal.Notification";

struct Reminders {
    prefix: glib::GString,
    bus: Option<gio::DBusConnection>,
    posted: BTreeSet<String>,
    closed: Sender<Result<(), String>>,
}

impl Package {
    /// The window has closed when the runner returns. Give the worker a bounded
    /// chance to withdraw its posts before the executable exits.
    pub fn with_reminders(
        bytes: &[u8],
        run: impl FnOnce(Self) -> Result<(), String>,
    ) -> Result<(), String> {
        let (closed, receive) = channel();
        let package = Self::linked(bytes, move || {
            Box::new(Reminders {
                prefix: glib::uuid_string_random(),
                bus: None,
                posted: BTreeSet::new(),
                closed,
            })
        })?;
        let result = run(package);
        let cleanup = match receive.recv_timeout(Duration::from_secs(3)) {
            Ok(answer) => answer,
            Err(RecvTimeoutError::Disconnected) => Ok(()), // No call opened the worker.
            Err(RecvTimeoutError::Timeout) => Err("Timed out withdrawing Linux reminders".into()),
        };
        result.and(cleanup)
    }
}

fn failure(error: glib::Error) -> String {
    match gio::DBusError::remote_error(&error).as_deref() {
        Some(
            "org.freedesktop.DBus.Error.AccessDenied" | "org.freedesktop.portal.Error.NotAllowed",
        ) => "PermissionDenied: Allow notifications in desktop settings.".into(),
        _ => "Unavailable: Check the session bus and the XDG notification portal.".into(),
    }
}

pub(super) fn validate(args: &Fields) -> Result<(), String> {
    if args
        .get("id")
        .and_then(Json::as_str)
        .is_none_or(|id| id.trim().is_empty())
        || args
            .values()
            .filter_map(Json::as_str)
            .any(|s| s.contains('\0'))
    {
        return Err("Use a nonempty reminder id and text without null characters".into());
    }
    Ok(())
}

impl Service for Reminders {
    fn invoke(&mut self, ctx: &Context, _: &str, args: &Fields) -> Result<Json, String> {
        let id = args
            .get("id")
            .and_then(Json::as_str)
            .ok_or("Missing reminder id")?;
        let title = args
            .get("title")
            .and_then(Json::as_str)
            .ok_or("Missing reminder title")?;
        let body = args.get("body").and_then(Json::as_str);
        let id = format!("{}.{id}", self.prefix);
        if self.posted.len() >= MAX_REMINDERS && !self.posted.contains(&id) {
            return Err("Unavailable: Reuse an existing reminder id in this session.".into());
        }
        let mut fields = BTreeMap::from([("title", title.to_variant())]);
        if let Some(text) = body {
            fields.insert("body", text.to_variant());
        }
        let bus =
            gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE).map_err(failure)?;
        if ctx.cancelled() {
            return Err("Cancelled".into());
        }
        let reply = bus.call_sync(
            Some(DESKTOP),
            PATH,
            INTERFACE,
            "AddNotification",
            Some(&(id.as_str(), fields).to_variant()),
            Some(glib::VariantTy::UNIT),
            gio::DBusCallFlags::NONE,
            2000,
            gio::Cancellable::NONE,
        );
        // A timeout leaves delivery uncertain. The portal may already have the post.
        if reply.is_ok()
            || reply
                .as_ref()
                .is_err_and(|e| e.matches(gio::IOErrorEnum::TimedOut))
        {
            self.bus = Some(bus);
            self.posted.insert(id);
        }
        reply.map(|_| Json::Null).map_err(failure)
    }
}

impl Drop for Reminders {
    fn drop(&mut self) {
        let result = self.bus.as_ref().map_or(Ok(()), |bus| {
            let removals = self.posted.iter().map(|id| {
                bus.call_future(
                    Some(DESKTOP),
                    PATH,
                    INTERFACE,
                    "RemoveNotification",
                    Some(&(id,).to_variant()),
                    Some(glib::VariantTy::UNIT),
                    gio::DBusCallFlags::NO_AUTO_START,
                    750,
                )
            });
            glib::MainContext::new()
                .block_on(futures_util::future::join_all(removals))
                .into_iter()
                .try_for_each(|reply| reply.map(|_| ()).map_err(failure))
        });
        let _ = self.closed.send(result);
    }
}
