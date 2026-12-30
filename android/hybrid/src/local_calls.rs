//! Android carrier for app-owned operations (LLP 1172.008.003 D3–D4).
//! Only the owner thread sees engine capabilities. Kotlin gets one-use session tickets.
use crate::Session;
#[cfg(feature = "ibex-carrier")]
use exact_core_engine::ibex_carrier::LocalCall;
use exact_core_engine::Capability;
use exact_engine_api::{CallFailure, CallFailureKind, Engine, Reply, Verdict};
use std::collections::BTreeMap;
#[cfg(exact_event_streams)]
use std::collections::VecDeque;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Module,
    AccountRead,
    AccountChange,
}

#[derive(Default)]
pub(crate) struct LocalCalls {
    serial: u64,
    activation: Activation,
    active: BTreeMap<u64, (Capability, Kind)>,
    sequences: BTreeMap<u64, u64>,
    /// What the streams brought while the account is being read.
    #[cfg(exact_event_streams)]
    pub(crate) heard: VecDeque<crate::streams::Heard>,
    /// The mount that each pressed call stays with, as a node and its generation.
    #[cfg(feature = "app-modules")]
    mounts: BTreeMap<u64, (u32, u32)>,
    pending: Vec<(u64, Vec<u8>)>,
    #[cfg(feature = "ibex-carrier")]
    scripts: BTreeMap<u64, (Capability, LocalCall)>,
    #[cfg(feature = "ibex-carrier")]
    continuations: BTreeMap<u64, (u64, u64)>,
}

#[derive(Default)]
struct Activation {
    serial: u64,
    // Direct control edits run input and change without posting an engine turn.
    turn: Option<u64>,
}

impl Activation {
    fn includes(&self, engine: &crate::core_engine::CoreEngine, ticket: u64) -> bool {
        // A timer due before a press can release a mutation in the same drain.
        self.serial != 0
            && self.turn.is_none_or(|index| {
                engine
                    .call_turns(index)
                    .next()
                    .is_some_and(|turn| turn.index == index && turn.released.contains(&ticket))
            })
    }
}

fn unavailable() -> Reply {
    Reply::Called(Err(failed(None)))
}

/// The app reads `code` from the failure, or `error` without one. A reason can follow the code
/// after a space.
fn failed(failure: Option<&str>) -> CallFailure {
    let (code, reason) = match failure.map(|text| text.split_once(' ').unwrap_or((text, ""))) {
        Some((code, reason)) => (Some(code), reason),
        None => (None, ""),
    };
    let message = match code {
        _ if !reason.is_empty() => reason,
        Some("targetGone") => "View command target is gone",
        Some("TooLarge") => "The call is too large for Android to pass on",
        Some("PermissionDenied") => {
            "The app has no permission for this call. The person can allow it in Settings"
        }
        _ => "Android module operation failed",
    };
    CallFailure::with_source_code(
        CallFailureKind::Unavailable,
        message,
        code.map(str::to_owned),
    )
}

/// The text at the start of `bytes`, in the encoding of a `Value`, and what follows it.
#[cfg(any(exact_restoration_state, not(exact_core_product)))]
fn subject_first(bytes: &[u8]) -> Option<(String, Vec<u8>)> {
    let (length, rest) = bytes.strip_prefix(&[2])?.split_first_chunk()?;
    let (subject, answer) = rest.split_at_checked(u32::from_le_bytes(*length) as usize)?;
    Some((String::from_utf8(subject.to_vec()).ok()?, answer.to_vec()))
}

impl LocalCalls {
    pub(super) fn activate(&mut self, turn: Option<u64>) {
        self.activation = Activation {
            serial: self.next(),
            turn,
        };
    }

    fn next(&mut self) -> u64 {
        self.serial = self
            .serial
            .checked_add(1)
            .filter(|s| *s <= i64::MAX as u64)
            .expect("call serial exhausted");
        self.serial
    }

    pub(crate) fn issue(
        &mut self,
        cap: Capability,
        package: &str,
        name: &str,
        args: &[u8],
        activation: u64,
    ) -> u64 {
        let id = self.next();
        let mut frame = id.to_le_bytes().to_vec();
        frame.extend_from_slice(&activation.to_le_bytes());
        for s in [package, name] {
            frame.extend_from_slice(&(s.len() as u32).to_le_bytes());
            frame.extend_from_slice(s.as_bytes());
        }
        frame.extend_from_slice(args);
        let kind = match (package, name) {
            ("exact/account", "exactAccount") => Kind::AccountRead,
            ("exact/account", _) => Kind::AccountChange,
            _ => Kind::Module,
        };
        self.active.insert(id, (cap, kind));
        self.pending.push((id, frame));
        id
    }

    // Each Promise can issue several requests. A continuation belongs to that invocation,
    // even when another invocation is waiting on the same function and arguments.
    #[cfg(feature = "ibex-carrier")]
    fn advance(
        &mut self,
        id: u64,
        cap: &Capability,
        mut call: LocalCall,
        activation: u64,
    ) -> Option<Reply> {
        if let Some(reply) = call.take_reply() {
            return Some(reply);
        }
        for request in call.take_requests() {
            let ticket = self.issue(
                cap.clone(),
                &request.package,
                &request.operation,
                &request.args,
                activation,
            );
            self.continuations.insert(ticket, (id, request.id));
        }
        self.scripts.insert(id, (cap.clone(), call));
        None
    }
}

impl Session {
    pub(super) fn activate_input(&mut self, verdict: Verdict) {
        if verdict == Verdict::Accepted {
            if let Some(turn) = self.engine.latest_turn() {
                self.local_calls.activate(Some(turn.index));
            }
        }
    }

    // A single drain owns both carriers. Giving either carrier the whole queue would
    // consume the other carrier's replies in apps using both Kotlin and TypeScript.
    pub(crate) fn pump_with_local_calls(&mut self, now_ms: u64) {
        for _ in 0..16 {
            let fenced = self.engine.sync_auth_fence();
            #[cfg(exact_app_library)]
            self.sync_app_libraries_account(fenced);
            #[cfg(not(exact_app_library))]
            let _ = fenced;
            #[cfg(all(exact_app_http, feature = "ibex-carrier"))]
            let mut progressed = self.drain_app_http();
            #[cfg(not(all(exact_app_http, feature = "ibex-carrier")))]
            let mut progressed = false;
            #[cfg(exact_app_library)]
            {
                progressed |= self.drain_app_libraries();
            }
            let _ = self.loader.pump(
                crate::core_engine::core(&mut self.engine),
                &mut self.transport,
                now_ms,
            );
            #[cfg(feature = "app-modules")]
            let calls = self.engine.take_module_calls(false);
            #[cfg(not(feature = "app-modules"))]
            let calls = self
                .engine
                .released_calls()
                .into_iter()
                .map(|c| (c, false, None::<u32>));
            let activation = std::mem::take(&mut self.local_calls.activation);
            for (call, _, _origin) in calls {
                if self.engine.sync_auth_fence() {
                    progressed = true;
                    break;
                }
                if self.engine.check_reply_admitted(&call.capability).is_err() {
                    continue;
                }
                let plan = self.engine.plan();
                let activated = if activation.includes(&self.engine, call.capability.ticket())
                    && plan
                        .mutations
                        .iter()
                        .any(|m| plan.str(m.name) == call.target)
                {
                    activation.serial
                } else {
                    0
                };
                if exact_plan::is_account_source(&call.source) {
                    self.local_calls.issue(
                        call.capability,
                        "exact/account",
                        &call.source,
                        &call.args,
                        activated,
                    );
                    continue;
                }
                if let Some(row) = plan.module_named(&call.source) {
                    let package = plan.str(row.package);
                    if package.starts_with("local/") {
                        let id = self.local_calls.issue(
                            call.capability,
                            package,
                            plan.str(row.declared),
                            &call.args,
                            activated,
                        );
                        #[cfg(feature = "app-modules")]
                        if let Some(mount) = _origin.and_then(|at| self.surviving_mount(at)) {
                            self.local_calls.mounts.insert(id, mount);
                        }
                        if row.live {
                            self.local_calls.sequences.insert(id, 0);
                        }
                        continue;
                    }
                }
                #[cfg(exact_app_library)]
                let Some(call) = self.route_app_library(call, activated) else {
                    continue;
                };
                #[cfg(exact_rust_sources)]
                if exact_core_plan::app_source_names(plan).any(|name| name == call.source) {
                    self.source_calls.pending.push(call);
                    continue;
                }
                if !self.answer_by_script(call, activated) {
                    continue;
                }
                progressed = true;
            }
            if !progressed {
                break;
            }
        }
    }

    /// Whether the call has its answer now. Otherwise a worker or a module gives one later.
    pub(crate) fn answer_by_script(
        &mut self,
        call: exact_engine_api::Call<Capability>,
        activated: u64,
    ) -> bool {
        #[cfg(all(exact_app_http, feature = "ibex-carrier"))]
        let Some(call) = self.send_app_http(call, activated) else {
            return false;
        };
        #[cfg(feature = "ibex-carrier")]
        let reply = if let Some(carrier) = self.ibex.as_mut() {
            if self.engine.plan().modules.is_empty() {
                carrier.answer(&call, call.capability.info().kind())
            } else {
                let script = carrier.start_local_answer(&call, call.capability.info().kind());
                let id = self.local_calls.next();
                let Some(reply) = self
                    .local_calls
                    .advance(id, &call.capability, script, activated)
                else {
                    return false;
                };
                reply
            }
        } else {
            unavailable()
        };
        #[cfg(not(feature = "ibex-carrier"))]
        let reply = {
            let _ = activated;
            unavailable()
        };
        if !self.engine.sync_auth_fence() {
            let _ = self.engine.deliver(&call.capability, reply);
        }
        true
    }

    /// In an app with `restore` states the answer to `exactAccount` starts with the subject as a
    /// text (`native_views/account.rs` in the Android tool), whatever fields the app declares.
    #[cfg(any(exact_restoration_state, not(exact_core_product)))]
    fn name_window_account<'a>(
        &mut self,
        kind: Kind,
        bytes: Result<Vec<u8>, Option<&'a str>>,
    ) -> Result<Vec<u8>, Option<&'a str>> {
        let restores = self.engine.plan().has_restoration_state();
        if !restores || kind != Kind::AccountRead {
            return bytes;
        }
        let answer = bytes.and_then(|bytes| subject_first(&bytes).ok_or(None));
        // Without an answer nobody is known to be signed in.
        let subject = answer.as_ref().map_or("", |(subject, _)| subject);
        self.engine.set_window_account(subject);
        answer.map(|(_, answer)| answer)
    }

    /// Whether the app still shows the account from before a sign-in or a sign-out.
    #[cfg(exact_event_streams)]
    pub(crate) fn reads_account(&self) -> bool {
        self.local_calls.active.values().any(|(cap, kind)| {
            *kind == Kind::AccountRead && self.engine.check_reply_admitted(cap).is_ok()
        })
    }

    /// The nearest mount around a press that its own turn left in place. That turn can
    /// replace the button with a spinner.
    #[cfg(feature = "app-modules")]
    fn surviving_mount(&self, at: exact_engine_api::ContentOwnerId) -> Option<(u32, u32)> {
        let around = |&(node, _): &(u32, u32)| {
            let parent = self.snapshot.parent(node)?;
            Some((parent, self.snapshot.item(parent)?.node.generation))
        };
        std::iter::successors(Some((at.node, at.generation)), around)
            .find(|&(node, generation)| self.engine.node_generation(node) == Some(generation))
    }

    /// A refused refresh signs out without an exactSignOut mutation to settle.
    pub fn account_signed_out(&mut self, now_ms: u64) {
        self.engine.enable_accounts();
        let _ = self.engine.refresh_terminal_sources(&["exactAccount"]);
        self.pump_loader(now_ms);
    }

    /// Pending local work, omitting calls whose owner retired before dispatch.
    pub fn take_local_calls(&mut self) -> Vec<u8> {
        self.engine.sync_auth_fence();
        let calls = &mut self.local_calls;
        let mut bytes = Vec::new();
        calls.active.retain(|&id, (cap, _)| {
            if self.engine.check_reply_admitted(cap).is_ok() {
                return true;
            }
            // Negative tickets revoke an already dispatched Kotlin context.
            bytes.extend_from_slice(&8u32.to_le_bytes());
            bytes.extend_from_slice(&(-(id as i64)).to_le_bytes());
            false
        });
        calls
            .sequences
            .retain(|id, _| calls.active.contains_key(id));
        #[cfg(feature = "ibex-carrier")]
        {
            calls
                .scripts
                .retain(|_, (cap, _)| self.engine.check_reply_admitted(cap).is_ok());
            calls
                .continuations
                .retain(|ticket, _| calls.active.contains_key(ticket));
        }
        for (id, frame) in calls.pending.drain(..) {
            if calls.active.contains_key(&id) {
                bytes.extend_from_slice(&(frame.len() as u32).to_le_bytes());
                bytes.extend_from_slice(&frame);
            }
        }
        // A second word says that the call lives but the screen that asked is gone.
        #[cfg(feature = "app-modules")]
        calls.mounts.retain(|id, &mut (node, generation)| {
            let live = self.engine.node_generation(node) == Some(generation);
            if !live && calls.active.contains_key(id) {
                bytes.extend_from_slice(&16u32.to_le_bytes());
                bytes.extend_from_slice(&(-(*id as i64)).to_le_bytes());
                bytes.extend_from_slice(&1u64.to_le_bytes());
            }
            live && calls.active.contains_key(id)
        });
        bytes
    }

    /// Return a verdict to drain only when the sample committed or a due timer ran.
    /// A refused sample leaves the expected sequence unchanged.
    #[cfg(feature = "app-modules")]
    pub fn publish_local_sample(
        &mut self,
        id: u64,
        sequence: u64,
        bytes: &[u8],
        now_ms: u64,
    ) -> Option<Verdict> {
        self.engine.sync_auth_fence();
        let (cap, _) = self.local_calls.active.get(&id)?;
        let previous = self.local_calls.sequences.get_mut(&id)?;
        if previous.checked_add(1)? != sequence {
            return None;
        }
        let value = exact_plan::Value::from_bytes(bytes).ok()?;
        let before = self.engine.next_turn_index();
        let verdict = self.engine.publish_module_value(cap, sequence, value);
        if verdict == Verdict::Accepted {
            *previous = sequence;
        } else if self.engine.next_turn_index() == before {
            return None;
        }
        self.pump_loader(now_ms);
        Some(verdict)
    }

    /// Consume the ticket before delivering, including cancellation and decoding failures.
    /// An empty reply clears the call without running a handler: its presenting screen is gone.
    pub fn complete_local_call(&mut self, id: u64, bytes: Option<Vec<u8>>, now_ms: u64) -> bool {
        self.answer_local_call(id, bytes.ok_or(None), now_ms)
    }

    /// The error is the code of the failure, if the call has one, and can have a reason after a space.
    pub fn answer_local_call(
        &mut self,
        id: u64,
        bytes: Result<Vec<u8>, Option<&str>>,
        now_ms: u64,
    ) -> bool {
        let Some((cap, kind)) = self.local_calls.active.remove(&id) else {
            return false;
        };
        self.local_calls.sequences.remove(&id);
        self.engine.sync_auth_fence();
        if self.engine.check_reply_admitted(&cap).is_err() {
            return false;
        }
        #[cfg(feature = "app-modules")]
        if bytes.as_ref().is_ok_and(Vec::is_empty) {
            let verdict = self.engine.retire_module_call(&cap);
            self.pump_loader(now_ms);
            return verdict == Verdict::Accepted;
        }
        #[cfg(any(exact_restoration_state, not(exact_core_product)))]
        let bytes = self.name_window_account(kind, bytes);
        let result = bytes.map_err(failed);
        #[cfg(all(exact_app_http, feature = "ibex-carrier"))]
        if self.complete_app_http(id, &result) {
            return true;
        }
        #[cfg(feature = "ibex-carrier")]
        let reply = if let Some((script, request)) = self.local_calls.continuations.remove(&id) {
            let Some((_, mut call)) = self.local_calls.scripts.remove(&script) else {
                return false;
            };
            if call.complete_reply(request, result).is_err() {
                unavailable()
            } else if let Some(reply) = self.local_calls.advance(script, &cap, call, 0) {
                reply
            } else {
                return true;
            }
        } else {
            Reply::Called(result)
        };
        #[cfg(not(feature = "ibex-carrier"))]
        let reply = Reply::Called(result);
        // Each reply can start a request in its own `then` action, even when
        // another sign-in or sign-out is already waiting.
        let changed = kind == Kind::AccountChange;
        if changed && self.engine.account_seal().is_some() {
            self.engine.enable_accounts();
        }
        let verdict = self.engine.deliver(&cap, reply);
        if changed {
            let _ = self.engine.refresh_terminal_sources(&["exactAccount"]);
            #[cfg(exact_app_library)]
            if matches!(verdict, Verdict::Queued | Verdict::Accepted) {
                self.sync_app_libraries_account(true);
            }
        }
        self.pump_loader(now_ms);
        matches!(verdict, Verdict::Queued | Verdict::Accepted)
    }
}
