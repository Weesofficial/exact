//! Every fact a boot takes first lives here, including root size and display scale.
//! The display preferences (LLP 1061 D4; LLP 1069.000 D1), told to the
//! running host and kept for the next boot's first frame; the date (LLP
//! 1027.000.000) and where the viewer is, told to the running host, and
//! before each boot for its first settle (`set_launch_time`, `set_launch_place`);
//! and the host's live clock while it owns time (the timers RFC, D1), told to the
//! running host and kept for every boot (`set_live_clock`); and whether the
//! running plan reads the page's `onLine` (LLP 1069.000 D2).

use super::{not_booted, Bridge};
use exact_runner::DataSource;
use std::ffi::c_void;

impl<D: DataSource> Bridge<D> {
    /// The modes of subsequent boots (`exact_launch_modes`): bit 0 omits layout-only boxes inside quiet collection
    /// rows (LLP 1171 D4), bit 1 turns on stage 5's owner layout (`Kernel::set_owner_layout`), bit 2 says the host
    /// marks the person's acts, so the session keeps the budget of geometry corrections (LLP 1123 D6).
    pub fn set_launch_modes(&mut self, bits: u32) {
        self.launch_layout.flat_nodes = bits & 1 != 0;
        self.launch_layout.owner_layout = bits & 2 != 0;
        self.launch_layout.mark_inputs = bits & 4 != 0;
    }

    /// Frame tasks at their presentation target after timer admission.
    pub fn admitted_frame(&mut self, target_ms: f64, wall_ms: f64) -> u32 {
        let out = self
            .host
            .as_mut()
            .map_or_else(not_booted, |h| h.admitted_frame(target_ms, wall_ms));
        self.emit(out)
    }

    /// Delegate ordinary live timers to independent platform callbacks.
    pub fn native_timers(&mut self, enabled: bool) {
        self.native_timers = enabled;
        if let Some(h) = self.host.as_mut() {
            h.runner_mut().use_native_timers(enabled);
        }
    }

    /// Deliver one platform timer instance; stale generations do nothing.
    pub fn fire_native_timer(&mut self, index: u32, generation: u64, now: f64) -> u32 {
        let out = self
            .host
            .as_mut()
            .map_or_else(not_booted, |h| h.fire_native_timer(index, generation, now));
        self.emit(out)
    }

    /// Rebind a retiring list row to the item its list needs next (LLP
    /// 1078), in the running host and every one booted later. Only a
    /// presenter that resets what it keeps by view on `renew` turns it on.
    pub fn set_row_reuse(&mut self, on: bool) {
        self.row_reuse = on;
        if let Some(h) = self.host.as_mut() {
            h.runner_mut().set_row_reuse(on);
        }
    }

    /// Set whether the display drives frame tasks.
    pub fn present_frames(&mut self, on: bool) {
        if let Some(h) = self.host.as_mut() {
            h.present_frames(on);
        }
    }

    /// Configure and admit timer waits through the host's batch boundary.
    pub fn timer_waits(&mut self, kinds: u8, cutoff: f64, mode: u32) -> u32 {
        if mode == 0 {
            self.wait_kinds = kinds;
        }
        let out = self
            .host
            .as_mut()
            .map_or_else(not_booted, |h| h.timer_waits(kinds, cutoff, mode));
        self.emit(out)
    }

    /// 1 when the running plan reads `onLine`, and before boot: the host
    /// watches the network only then.
    pub fn reads_on_line(&self) -> u32 {
        self.host
            .as_ref()
            .map_or(1, |h| u32::from(h.runner().reads_page_field("onLine")))
    }

    /// The running session's role overrides (LLP 1121 stage 5), bound
    /// around each call to it (`registry::with_entry`).
    pub fn roles(&self) -> Option<std::rc::Rc<exact_kernel::style::roles::Roles>> {
        self.host.as_ref().map(|h| h.runner().roles().clone())
    }

    /// App modes, `axis=value` pins comma-separated in the input buffer
    /// (LLP 1121 D5), set in one commit; after a `?`, only checked.
    pub fn set_mode(&mut self, len: usize) -> u32 {
        let text = std::str::from_utf8(&self.input[..len.min(self.input.len())]).unwrap_or("");
        // `?` first: only ask whether they would be taken.
        let (check, text) = match text.strip_prefix('?') {
            Some(rest) => (true, rest),
            None => (false, text),
        };
        let pins: Option<Vec<(String, String)>> = text
            .split(',')
            .filter(|pin| !pin.is_empty())
            .map(|pin| {
                pin.split_once('=')
                    .map(|(a, v)| (a.to_owned(), v.to_owned()))
            })
            .collect();
        let Some(pins) = pins else {
            return self.refuse("mode: expected axis=value pins");
        };
        let pins: Vec<(&str, &str)> = pins.iter().map(|(a, v)| (a.as_str(), v.as_str())).collect();
        let out = self.host.as_mut().map_or_else(not_booted, |h| match check {
            true => h.check_modes(&pins),
            false => h.set_modes(&pins),
        });
        self.emit(out)
    }

    /// A live design batch or snapshot frame from the dev stream in the
    /// input buffer (LLP 1121 stage 4), applied in place; returns the batch.
    pub fn design_rows(&mut self, len: usize) -> u32 {
        let text = std::str::from_utf8(&self.input[..len.min(self.input.len())])
            .unwrap_or("")
            .to_owned();
        let out = self
            .host
            .as_mut()
            .map_or_else(not_booted, |h| h.apply_live(&text));
        self.emit(out)
    }

    /// The binding core's answer (LLP 1121 D12, stage 5) to the request in
    /// the input buffer ([`Host::forma_json`]), UTF-8 in the output buffer.
    /// Not a batch: nothing changes.
    pub fn forma(&mut self, len: usize) -> u32 {
        let text = std::str::from_utf8(&self.input[..len.min(self.input.len())])
            .unwrap_or("")
            .to_owned();
        self.output = match self.host.as_mut() {
            Some(h) => h.forma_json(&text),
            None => exact_runner::json::error("forma: not booted"),
        }
        .into_bytes();
        self.output.len() as u32
    }

    /// The design digest the running app runs (its plan's, or the live
    /// table's applied since), UTF-8 in the output buffer; empty before
    /// boot. Not a batch: nothing changes.
    pub fn design_digest(&mut self) -> u32 {
        self.output = self
            .host
            .as_ref()
            .map(|h| h.runner().design())
            .unwrap_or_default()
            .into_bytes();
        self.output.len() as u32
    }

    /// The running plan's digest, UTF-8 in the output buffer; empty before boot.
    pub fn plan_digest(&mut self) -> u32 {
        self.output = self
            .host
            .as_ref()
            .map(|h| h.runner().inspection_digest().as_bytes().to_vec())
            .unwrap_or_default();
        self.output.len() as u32
    }

    /// The user's display preferences changed or became known (LLP 1061
    /// D4; LLP 1069.000 D1): bit 0 reduced motion, bit 1 reduced
    /// transparency, bit 2 contrast more, bit 3 contrast less, bit 4 a dark
    /// system.
    pub fn set_preferences(&mut self, bits: u32) -> u32 {
        let preferences = exact_runner::Preferences::from_bits(bits);
        self.preferences = preferences;
        let out = self
            .host
            .as_mut()
            .map_or_else(not_booted, |h| h.set_preferences(preferences));
        self.emit(out)
    }

    /// The date changed (LLP 1027.000.000), told to the running host.
    pub fn set_time(&mut self, epoch_at_zero: f64, utc_offset: f64) -> u32 {
        let out = self
            .host
            .as_mut()
            .map_or_else(not_booted, |h| h.set_time(epoch_at_zero, utc_offset));
        self.emit(out)
    }

    /// The date the next boot's first settle reads
    /// (`exact_runner::time::launching`), told before each boot or
    /// candidate; the running host is not told. A date that does not
    /// validate leaves the last one.
    pub fn set_launch_time(&mut self, epoch_at_zero: f64, utc_offset: f64) {
        let time = exact_runner::time::WallTime {
            epoch_at_zero,
            utc_offset,
        };
        if time.validate().is_ok() {
            self.launch_facts.time = Some(time);
        }
    }

    pub(super) fn seed_window_state(&self, snapshot: &mut Vec<(String, Vec<u8>)>) {
        match &self.host {
            Some(host) => snapshot.extend(host.runner().window_state().into_iter().map(
                |(name, text)| {
                    (
                        format!("{}{name}", exact_runner::Store::WINDOW_STATE),
                        text.as_bytes().to_vec(),
                    )
                },
            )),
            None => snapshot.extend_from_slice(&self.restore_window),
        }
    }

    /// The window the session runs in, for every boot from here: its name,
    /// which the page's `name` reads, and whether the router launches
    /// rooted at the launch location (LLP 1030.004 D2).
    pub fn set_launch_window(&mut self, name: usize, rooted: bool, archive: usize) {
        let Some(bytes) = self.input.get(..name.saturating_add(archive)) else {
            return;
        };
        let (name, state) = bytes.split_at(name);
        if !state.is_empty() && self.host.is_none() {
            let values =
                serde_json::from_slice::<std::collections::BTreeMap<String, String>>(state);
            self.restore_window = values
                .unwrap_or_default()
                .into_iter()
                .filter(|(_, value)| value.len() <= exact_runner::runner::persist::PERSIST_LIMIT)
                .map(|(key, value)| {
                    (
                        format!("{}{key}", exact_runner::Store::WINDOW_STATE),
                        value.into_bytes(),
                    )
                })
                .collect();
        }
        let name = String::from_utf8_lossy(name).into_owned();
        self.launch_facts.window_name = Some(name);
        self.launch_facts.rooted = rooted;
    }

    /// The platform's layout direction for every boot from here
    /// (`exact_runner::time::Launch::direction`): 0 left to right, 1 right
    /// to left, anything else none (the strings table's).
    pub fn set_launch_direction(&mut self, direction: u32) {
        self.launch_facts.direction = u8::try_from(direction)
            .ok()
            .and_then(exact_kernel::Direction::from_wire);
    }

    /// Whether unsaid text is natural for every boot from here
    /// (`exact_runner::time::Launch::natural_text`, LLP 1060.000 D3).
    pub fn set_launch_natural_text(&mut self, on: bool) {
        self.launch_facts.natural_text = on;
    }

    /// Where the viewer is, for the next boot's first settle, as
    /// `set_place` reads it from the input buffer (`locale NUL timeZone NUL
    /// seed`); the running host is not told. A fact that does not validate
    /// (or a missing seed) leaves the last one and returns a refusal batch.
    pub fn set_launch_place(&mut self, len: usize) -> u32 {
        let text = std::str::from_utf8(&self.input[..len.min(self.input.len())]).unwrap_or("");
        if let Some(place) = exact_runner::time::Place::launched(text) {
            self.launch_facts.place = Some(place);
            0
        } else {
            // The refusal alone: a reload primes a place while a live host
            // runs, and its pending work is not this call's to pump (`emit`).
            self.prepare_error("invalid launch place")
        }
    }

    /// A boot's first viewport: the size, and the preferences last told. Its
    /// width is the window's where the host primed one, as a view change
    /// reads it (`Host::read_size`): a plan that replaces one running in a
    /// column of its window settles at the width it will keep.
    pub(super) fn boot_viewport(&self, width: f32, height: f32) -> exact_runner::Viewport {
        let primed = self.launch_layout.geometry.screen;
        let width = primed.map_or(width, |(w, _)| if w > 0.0 { w } else { width });
        exact_runner::Viewport {
            preferences: self.preferences,
            fold: self
                .launch_layout
                .geometry
                .fold
                .as_ref()
                .map(|(fold, _)| *fold)
                .unwrap_or_default(),
            ..exact_runner::Viewport::sized(width as f64, height as f64)
        }
    }

    /// What a boot is told at launch: the date and place last told, and a
    /// live clock's reading now, where a fresh runner's clock starts.
    pub(super) fn launch(&self) -> exact_runner::time::Launch {
        exact_runner::time::Launch {
            clock: self.live_clock.map(|wall| wall()),
            ..self.launch_facts.clone()
        }
    }

    /// The presenter's clock owns time (`Some`), or the agent's seekable one
    /// does (`None`): the running runner and every one booted later take it.
    pub fn set_live_clock(&mut self, wall: Option<LiveClockFn>) {
        self.live_clock = wall;
        if let Some(h) = self.host.as_mut() {
            h.runner_mut().set_live_clock(wall.map(sampler));
        }
    }
}

impl<D: DataSource> Bridge<D> {
    /// Declare the packaged arm for this handle’s boots and reloads.
    pub fn link_activities(&mut self) {
        self.links.activities = true;
    }

    /// Activity facts or one send completion in the input buffer.
    pub fn activities(&mut self, len: usize) -> u32 {
        let text = String::from_utf8_lossy(&self.input[..len.min(self.input.len())]).into_owned();
        let out = self
            .host
            .as_mut()
            .map_or_else(not_booted, |h| h.activities(&text));
        self.emit(out)
    }

    /// MIDI ports or messages in the input buffer.
    pub fn midi(&mut self, len: usize) -> u32 {
        let text = std::str::from_utf8(&self.input[..len.min(self.input.len())])
            .unwrap_or("")
            .to_owned();
        let out = self
            .host
            .as_mut()
            .map_or_else(not_booted, |h| h.midi(&text));
        self.emit(out)
    }

    /// The session's app module (LLP 1067.000): `later(ctx, body, len,
    /// reply)` takes each long native call on the executor's thread and
    /// answers it once ([`crate::app_module::reply`]); `call` answers a
    /// `native.call` before it returns ([`crate::app_module::answer`]).
    pub fn set_app_module(
        &mut self,
        later: Option<crate::app_module::LaterFn>,
        call: Option<crate::app_module::CallFn>,
        ctx: *mut c_void,
    ) {
        let target = call.map(|call| (call as usize, ctx as usize));
        let changed = target != self.binding_target;
        if changed {
            self.clear_view_bindings();
            self.binding_target = target;
            self.binding_observer = call.map(|call| crate::app_module::binding_observer(call, ctx));
        }
        self.app_module = later.map(|later| crate::app_module::handler(later, ctx));
        self.app_call = call.map(|call| crate::app_module::caller(call, ctx));
        self.adopt_app_module();
        if changed {
            self.watch_view_bindings();
        }
    }

    fn watches_view_bindings(&self) -> bool {
        self.bound
            .as_deref()
            .is_some_and(|s| s.starts_with("view-bindings "))
    }

    fn watch_view_bindings(&mut self) {
        let Some(header) = self
            .bound
            .as_deref()
            .and_then(|s| s.lines().next())
            .and_then(|s| s.strip_prefix("view-bindings "))
        else {
            return;
        };
        if let Some(host) = &mut self.host {
            let props: Vec<_> = header
                .split_whitespace()
                .filter_map(|pair| pair.split_once('.'))
                .collect();
            host.runner_mut()
                .observe_view_bindings(&props, self.binding_observer.clone());
        }
    }

    pub(super) fn clear_view_bindings(&mut self) {
        if self.watches_view_bindings() {
            if let Some(host) = &mut self.host {
                host.runner_mut().observe_view_bindings(&[], None);
            }
            if let Some(observer) = &self.binding_observer {
                observer("{}");
            }
        }
    }

    /// The extensions the app's module composes, a name a line; `agent
    /// <name>` for one bound under the agent.
    pub fn bind_extensions(&mut self, len: usize) {
        let text = std::str::from_utf8(&self.input[..len.min(self.input.len())]).unwrap_or("");
        let text = text.to_owned();
        if self.watches_view_bindings() && !text.starts_with("view-bindings ") {
            self.clear_view_bindings();
        }
        self.bound = Some(text);
        self.rebind();
    }

    /// The extensions last bound, into the live runner: also a replacement's
    /// (`commit_plan`), since the app's module, made once a session, does not
    /// bind them again.
    pub(super) fn rebind(&mut self) {
        let Some(text) = self.bound.as_deref() else {
            return;
        };
        let (agent, real): (Vec<&str>, Vec<&str>) = (text.lines())
            .filter(|l| !l.is_empty() && !l.starts_with("view-bindings "))
            .partition(|l| l.starts_with("agent "));
        let agent: Vec<&str> = agent.iter().map(|l| &l["agent ".len()..]).collect();
        // Binding tells the module its views' state at once (`retell_views`), which reaches it only through
        // the current source's native slot: before data is prepared that slot has not yet adopted the module.
        self.adopt_app_module();
        if let Some(h) = self.host.as_mut() {
            h.runner_mut().bind_extensions(&real, &agent);
        }
        self.watch_view_bindings();
    }

    /// A package picture's admission (`exact_picture`), on this target.
    pub fn picture(&mut self, len: usize, count: bool) -> u32 {
        let source = std::str::from_utf8(&self.input[..len.min(self.input.len())])
            .unwrap_or("")
            .to_owned();
        let target = if cfg!(target_os = "macos") {
            "macos"
        } else {
            "ios"
        };
        let out = (self.host.as_mut())
            .and_then(|h| {
                if count {
                    h.runner_mut().admit_picture(&source, target)
                } else {
                    h.runner_mut().check_picture(&source, target)
                }
            })
            .map(|v| v.to_string())
            .unwrap_or_default();
        self.emit(out)
    }

    /// The agent's `prefer extension` in the input buffer (`Host::extension`).
    pub fn extension(&mut self, len: usize) -> u32 {
        let text = std::str::from_utf8(&self.input[..len.min(self.input.len())])
            .unwrap_or("")
            .to_owned();
        let out = self
            .host
            .as_mut()
            .map_or_else(not_booted, |h| h.extension(&text));
        self.emit(out)
    }

    /// A module event the platform reported, in the input buffer
    /// (`Host::module_event`, LLP 1133.004 D6).
    pub fn module_event(&mut self, len: usize) -> u32 {
        let text = std::str::from_utf8(&self.input[..len.min(self.input.len())])
            .unwrap_or("")
            .to_owned();
        let out = self
            .host
            .as_mut()
            .map_or_else(not_booted, |h| h.module_event(&text));
        self.emit(out)
    }
}

/// The presenter's clock in the runner's milliseconds (`ExactEnv.wall`).
pub type LiveClockFn = extern "C" fn() -> f64;

/// The runner's sampler for `wall`.
pub(super) fn sampler(wall: LiveClockFn) -> Box<dyn FnMut() -> f64> {
    Box::new(move || wall())
}

#[cfg(test)]
#[path = "live_clock_tests.rs"]
mod live_clock_tests;
#[cfg(test)]
#[path = "rebind_tests.rs"]
mod rebind_tests;

impl<D: DataSource> Bridge<D> {
    /// The root font size in points (LLP 1069.000 D3): a relayout.
    /// The latest valid one is also the next boot's first layout's.
    pub fn set_root_font_size(&mut self, px: f64) -> u32 {
        if (px as f32).is_finite() && px as f32 > 0.0 {
            self.launch_layout.root_font_size = Some(px as f32);
        } else if self.host.is_none() {
            return self.refuse("root font size must be finite and positive");
        }
        let out = self
            .host
            .as_mut()
            .map_or_else(not_booted, |h| h.set_root_font_size(px));
        self.emit(out)
    }

    /// The display's scale (LLP 1115.000 D10.3): a relayout where a row is a
    /// hairline.
    /// The latest valid one is also the next boot's first layout's.
    pub fn set_display_scale(&mut self, scale: f64) -> u32 {
        if (scale as f32).is_finite() && scale as f32 > 0.0 {
            self.launch_layout.display_scale = Some(scale as f32);
        } else if self.host.is_none() {
            return self.refuse("display scale must be finite and positive");
        }
        let out = self
            .host
            .as_mut()
            .map_or_else(not_booted, |h| h.set_display_scale(scale));
        self.emit(out)
    }
}
