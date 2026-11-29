//! A received share at the bridge (LLP 1133.024 D2–D4): claimed by the
//! running app, or before the boot, whose location and tokens it becomes.
use super::*;
use exact_runner::share_in::{Claims, Pending, ShareTarget};

impl<D: DataSource> Bridge<D> {
    /// `exact_share`: the JSON in the input buffer, `{"root", "target",
    /// "share", "inbox"?}` (`inbox`: the directory a `share.json` share's
    /// files wait in, moved from there). Running, a batch with the location
    /// delivered at `root`; before the boot, the launch location and the
    /// tokens are set for it and an empty batch answers.
    pub fn share(&mut self, len: usize, now_ms: f64) -> u32 {
        let request: serde_json::Value =
            serde_json::from_slice(&self.input[..len.min(self.input.len())]).unwrap_or_default();
        if request["op"].as_str() == Some("revoke") {
            let id = request["id"].as_str().unwrap_or("");
            let out = match self.host.as_mut() {
                Some(h) if !id.is_empty() => h.revoke_share(id, now_ms),
                _ => "{\"ops\":[],\"timers\":false,\"motion\":false}".to_string(),
            };
            return self.emit(out);
        }
        if request["op"].as_str() == Some("ack-admit") {
            let ticket = request["ticket"].as_u64().unwrap_or(0);
            let id = request["id"].as_str().unwrap_or("");
            let live = self
                .host
                .as_ref()
                .is_some_and(|h| exact_runner::share_ack::is_live_ticket(h.runner(), ticket, id));
            let out = if live {
                "{\"ops\":[],\"timers\":false,\"motion\":false}"
            } else {
                "{\"ops\":[],\"timers\":false,\"motion\":false,\"error\":\"share: canceled\"}"
            };
            return self.emit(out.to_string());
        }
        if request["op"].as_str() == Some("reconcile") {
            let id = request["id"]
                .as_str()
                .and_then(exact_runner::share_ack::canonical_uuid);
            let has_pending_land = request["hasPendingLand"].as_bool().unwrap_or(false);
            let rust_has_land = self.cold_share.is_some();
            let rust_has_active = id.as_deref().is_some_and(|u| {
                self.cold_share
                    .as_ref()
                    .and_then(|(c, _)| c.share_uuid.as_deref())
                    == Some(u)
                    || self
                        .host
                        .as_ref()
                        .is_some_and(|h| exact_runner::share_ack::has_live_uuid(h.runner(), u))
            });
            let drop_active = id.is_some() && !rust_has_active;
            let drop_land = has_pending_land && !rust_has_land;
            let out = match (drop_active, drop_land) {
                (true, true) => {
                    "{\"ops\":[],\"timers\":false,\"motion\":false,\"error\":\"share: released-all\"}"
                }
                (true, false) => {
                    "{\"ops\":[],\"timers\":false,\"motion\":false,\"error\":\"share: released-active\"}"
                }
                (false, true) => {
                    "{\"ops\":[],\"timers\":false,\"motion\":false,\"error\":\"share: released-land\"}"
                }
                (false, false) => "{\"ops\":[],\"timers\":false,\"motion\":false}",
            };
            return self.emit(out.to_string());
        }
        if request["op"].as_str() == Some("ack") {
            let ticket = request["ticket"].as_u64().unwrap_or(0);
            let status = request["status"].as_u64().unwrap_or(502) as u16;
            let message = request["message"].as_str().unwrap_or("");
            let id = request["id"].as_str();
            let revoke = request["revoke"].as_bool().unwrap_or(false);
            let out = match self.host.as_mut() {
                Some(h) => h.complete_share_ack(ticket, status, message, id, revoke, now_ms),
                None => "{\"ops\":[],\"timers\":false,\"motion\":false}".to_string(),
            };
            if let Some(x) = self.executor.as_deref() {
                x.notify();
            }
            return self.emit(out);
        }
        let inbox = request["inbox"].as_str().map(std::path::PathBuf::from);
        let out = match self.host.as_mut() {
            Some(h) => {
                if inbox.is_some() && self.cold_share.is_some() {
                    "{\"ops\":[],\"timers\":false,\"motion\":false,\"error\":\"share: a previous share is still waiting to land\"}"
                        .to_string()
                } else {
                    let (json, unlanded) = h.receive_share(&request, inbox.as_deref(), now_ms);
                    if let Some(pending) = unlanded {
                        self.cold_share = Some(pending);
                    }
                    json
                }
            }
            None => {
                let outcome: Result<(exact_runner::share_in::Claimed, bool), String> =
                    match ShareTarget::from_json(&request["target"])
                        .zip(Pending::from_json(&request["share"], inbox.as_deref()))
                    {
                        None => Err("share: invalid: unsupported or malformed share record".into()),
                        Some((target, mut share)) => {
                            if target.claim_acknowledged && inbox.is_some() {
                                match request["shareId"]
                                    .as_str()
                                    .and_then(exact_runner::share_ack::canonical_uuid)
                                {
                                    Some(uuid) => share.share_uuid = Some(uuid),
                                    None => {
                                        return self.emit(
                                            serde_json::json!({
                                                "ops": [],
                                                "timers": false,
                                                "motion": false,
                                                "error": "share: invalid: acknowledged share requires a canonical UUID",
                                            })
                                            .to_string(),
                                        );
                                    }
                                }
                            }
                            let seed = self.launch_facts.place.as_ref().map_or(0.0, |p| p.seed);
                            let mut claims = Claims::new(seed);
                            let claimed = if inbox.is_some() {
                                claims.claim_checked(&target, share)
                            } else {
                                Ok(claims.claim(&target, share))
                            };
                            claimed.map(|mut claimed| {
                                claimed.inbox = inbox.clone();
                                claimed.inbox_inode =
                                    crate::host::share_in::parse_inode(&request["inboxInode"]);
                                self.launch = Some(claimed.location.clone());
                                self.launch_facts.shared = claimed.tokens.clone();
                                self.launch_facts.share_id_tokens =
                                    claimed.share_id_token.clone().into_iter().collect();
                                self.launch_facts.share_ids.clear();
                                self.launch_facts.claims = Some(claims);
                                (claimed, inbox.is_some())
                            })
                        }
                    };
                match outcome {
                    Ok(claimed) => {
                        self.cold_share = Some(claimed);
                        "{\"ops\":[],\"timers\":false,\"motion\":false}".to_string()
                    }
                    Err(e) => {
                        self.cold_share = None;
                        serde_json::json!({
                            "ops": [],
                            "timers": false,
                            "motion": false,
                            "error": e,
                        })
                        .to_string()
                    }
                }
            }
        };
        self.emit(out)
    }

    /// `exact_share_land`: a share claimed before the boot lands once
    /// storage is configured, a batch (an error when no cold share was claimed).
    /// Keeps `cold_share` intact when landing fails so a retry lands against
    /// the original cold delivery without re-navigating.
    pub fn share_land(&mut self) -> u32 {
        let out = match (self.host.as_mut(), self.cold_share.as_mut()) {
            (Some(h), Some((claimed, from_inbox))) => {
                let (json, ok) = h.land_share(claimed, *from_inbox);
                if ok || json.contains("share: deferred: share visit was not retained") {
                    self.cold_share = None;
                    self.launch_facts.shared.clear();
                    self.launch_facts.share_id_tokens.clear();
                    self.launch_facts.share_ids.clear();
                    self.launch_facts.claims = None;
                }
                json
            }
            (None, _) => {
                "{\"ops\":[],\"timers\":false,\"motion\":false,\"error\":\"share: host not booted\"}"
                    .to_string()
            }
            (Some(_), None) => {
                "{\"ops\":[],\"timers\":false,\"motion\":false,\"error\":\"share: no cold share claimed\"}"
                    .to_string()
            }
        };
        self.emit(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use exact_runner::{DataError, DataSource, Value};

    struct NoData;
    impl DataSource for NoData {
        fn query(&mut self, source: &str, _: &[Value]) -> Result<Value, DataError> {
            Err(DataError::UnknownSource(source.into()))
        }
    }

    const APP: &str = r#"routes nav
  home "/"
  share "/share"

component App
  state navCount = 0
  derive cur = top(nav)
  derive shared = sharedFiles(cur, "files")
  action go(loc: string)
    navCount = navCount + 1
    nav = go(nav, loc)
  action back
    nav = back(nav)
  view
    main navigationKey=`${cur.id}` navigationBack="back" navigate=go testId="root"
      text `${cur.name}:${navCount}:${shared.files.length}:${shared.pending}:${searchParam(cur, "text")}` testId="status"
"#;

    const CHANGE_APP: &str = r#"routes nav
  home "/"
  share "/share"

component App
  state armed = false
  state seen = 0
  derive cur = top(nav)
  action arm
    armed = true
  action onArm
    seen = seen + 1
  action go(loc: string)
    nav = go(nav, loc)
  action back
    nav = back(nav)
  task watch when armed key=armed
    change(onArm)
  view
    main navigationKey=`${cur.id}` navigationBack="back" navigate=go testId="root"
      button "Arm" press=arm testId="arm"
      text `${cur.name}:${seen}` testId="status"
"#;

    fn call_share(
        bridge: &mut Bridge<NoData>,
        req: &serde_json::Value,
        now_ms: f64,
    ) -> serde_json::Value {
        let bytes = serde_json::to_vec(req).unwrap();
        let len = bridge.input_write(&bytes);
        let out = bridge.share(len, now_ms);
        serde_json::from_slice(bridge.output_bytes(out as usize)).unwrap()
    }

    fn call_land(bridge: &mut Bridge<NoData>) -> serde_json::Value {
        let out = bridge.share_land();
        serde_json::from_slice(bridge.output_bytes(out as usize)).unwrap()
    }

    #[test]
    fn cold_share_rejects_unsupported_version_and_empty_land_errors() {
        let plan = contract::compile(APP).unwrap().encode();
        let mut bridge = Bridge::<NoData>::new();
        let target = serde_json::json!({ "action": "/share", "params": { "text": "text" } });

        let bad = call_share(
            &mut bridge,
            &serde_json::json!({
                "target": target,
                "share": { "v": 2, "text": "future" },
                "inbox": "/tmp/fake-inbox"
            }),
            0.0,
        );
        assert!(bad["error"].is_string(), "expected error batch: {bad}");

        let boot_len = bridge.boot(&plan, NoData, Hooks::none(), 390.0, 844.0);
        let boot: serde_json::Value =
            serde_json::from_slice(bridge.output_bytes(boot_len as usize)).unwrap();
        assert!(boot["error"].is_null(), "{boot}");

        let land = call_land(&mut bridge);
        assert!(land["error"].is_string(), "expected error batch: {land}");
    }

    fn run_in_child(test_name: &str, env_var: &str) -> bool {
        if std::env::var(env_var).as_deref() == Ok("1") {
            return false;
        }
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", test_name, "--test-threads=1"])
            .env(env_var, "1")
            .output()
            .unwrap();
        let out = String::from_utf8_lossy(&result.stdout);
        assert!(
            result.status.success() && out.contains("1 passed"),
            "{out}{}",
            String::from_utf8_lossy(&result.stderr)
        );
        true
    }

    fn status_text(bridge: &Bridge<NoData>) -> String {
        let k = bridge.host.as_ref().unwrap().runner().kernel();
        let key = k.find_by_test_id("status")[0];
        k.node_by_key(key)
            .unwrap()
            .props
            .str(exact_kernel::PropId::Text)
            .unwrap_or_default()
            .to_string()
    }

    #[test]
    fn inbox_attachments_are_kept_on_stat_and_landing_failures() {
        // Isolate process-global `picker::ROOTS` in a child process (as `answers_tests.rs` does).
        if run_in_child(
            "abi::share::tests::inbox_attachments_are_kept_on_stat_and_landing_failures",
            "EXACT_SHARE_RETAIN_CHILD",
        ) {
            return;
        }
        let plan = contract::compile(APP).unwrap().encode();
        let dir =
            std::env::temp_dir().join(format!("exact-apple-share-retain-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let inbox = dir.join("inbox");
        std::fs::create_dir_all(&inbox).unwrap();
        let attachment = inbox.join("1.txt");
        std::fs::write(&attachment, b"precious").unwrap();
        let blocked_tmp = dir.join("blocked-tmp");
        std::fs::write(&blocked_tmp, b"file").unwrap();
        crate::picker::set_roots(dir.join("data"), dir.join("cache"), blocked_tmp.clone());

        let target = serde_json::json!({
            "action": "/share",
            "params": {
                "text": "text",
                "files": [{ "name": "files", "accept": ["text/plain"] }]
            }
        });
        let share = serde_json::json!({
            "v": 1,
            "text": "hello",
            "files": [{ "file": "1.txt", "name": "note.txt", "type": "text/plain", "member": "files" }],
            "dropped": {}
        });

        // Missing/unstatable inbox attachment must return an error on cold claim
        // instead of dropping the file and returning success.
        let missing_share = serde_json::json!({
            "v": 1,
            "files": [{ "file": "missing.txt", "name": "note.txt", "type": "text/plain", "member": "files" }],
            "dropped": {}
        });
        let mut bad_cold = Bridge::<NoData>::new();
        let stat_err = call_share(
            &mut bad_cold,
            &serde_json::json!({ "target": target, "share": missing_share, "inbox": inbox.to_string_lossy() }),
            0.0,
        );
        assert!(
            stat_err["error"].is_string(),
            "expected stat error: {stat_err}"
        );

        // Cold claim -> boot (sees pending=1, files=0) -> land fails -> error batch,
        // inbox attachment stays intact -> retry after storage is writable lands the
        // live token (files=1, pending=0) without re-navigating.
        let mut bridge = Bridge::<NoData>::new();
        let cold = call_share(
            &mut bridge,
            &serde_json::json!({ "target": target, "share": share, "inbox": inbox.to_string_lossy() }),
            0.0,
        );
        assert!(cold["error"].is_null(), "{cold}");
        let boot_len = bridge.boot(&plan, NoData, Hooks::none(), 390.0, 844.0);
        let boot: serde_json::Value =
            serde_json::from_slice(bridge.output_bytes(boot_len as usize)).unwrap();
        assert!(boot["error"].is_null(), "{boot}");
        assert_eq!(status_text(&bridge), "share:0:0:1:hello");

        let land = call_land(&mut bridge);
        assert!(land["error"].is_string(), "expected land error: {land}");
        assert!(
            attachment.exists(),
            "cold land failure must not remove inbox file"
        );
        assert_eq!(status_text(&bridge), "share:0:0:1:hello");

        // While a cold share is waiting to land, warm inbox shares are deferred instead of clobbering it.
        let root_id = {
            let k = bridge.host.as_ref().unwrap().runner().kernel();
            k.node_by_key(k.find_by_test_id("root")[0]).unwrap().id
        };
        let blocked_warm = call_share(
            &mut bridge,
            &serde_json::json!({
                "root": root_id,
                "target": target,
                "share": share,
                "inbox": inbox.to_string_lossy()
            }),
            5.0,
        );
        assert!(blocked_warm["error"].is_string(), "{blocked_warm}");

        // Cold landing retry after storage becomes writable lands the original cold share
        // and updates `sharedFiles` to 1 file, 0 pending.
        crate::picker::set_roots(dir.join("data"), dir.join("cache"), dir.join("good-tmp"));
        let retried_land = call_land(&mut bridge);
        assert!(
            retried_land["error"].is_null(),
            "cold land retry should succeed: {retried_land}"
        );
        assert_eq!(status_text(&bridge), "share:0:1:0:hello");
        assert!(attachment.exists());

        // Warm claim on invalid root fails before mutating tokens or copying files.
        crate::picker::set_roots(dir.join("data"), dir.join("cache"), blocked_tmp);
        let bad_root = call_share(
            &mut bridge,
            &serde_json::json!({
                "root": 999_999,
                "target": target,
                "share": share,
                "inbox": inbox.to_string_lossy()
            }),
            8.0,
        );
        assert!(bad_root["error"].is_string(), "{bad_root}");
        assert_eq!(status_text(&bridge), "share:0:1:0:hello");

        // Warm claim -> missing/unstatable attachment errors without navigating.
        let warm_stat = call_share(
            &mut bridge,
            &serde_json::json!({
                "root": root_id,
                "target": target,
                "share": missing_share,
                "inbox": inbox.to_string_lossy()
            }),
            9.0,
        );
        assert!(
            warm_stat["error"].is_string(),
            "expected warm stat error: {warm_stat}"
        );
        assert_eq!(status_text(&bridge), "share:0:1:0:hello");

        // Warm claim follows LLP 1133.024 D3 two-step delivery: `call_share` delivers
        // route & text immediately with `pending=1` without blocking on attachment copies,
        // `call_land` fails while storage is blocked (keeping inbox file intact), and a
        // retry after storage is writable lands the live token (`files=1`, `pending=0`)
        // without incrementing `navCount` again!
        let warm = call_share(
            &mut bridge,
            &serde_json::json!({
                "root": root_id,
                "target": target,
                "share": share,
                "inbox": inbox.to_string_lossy()
            }),
            10.0,
        );
        assert!(
            warm["error"].is_null(),
            "warm navigate should succeed immediately: {warm}"
        );
        assert!(
            attachment.exists(),
            "warm navigate must not remove inbox file"
        );
        assert_eq!(status_text(&bridge), "share:1:0:1:hello");

        let warm_land_fail = call_land(&mut bridge);
        assert!(
            warm_land_fail["error"].is_string(),
            "expected warm land error while storage blocked: {warm_land_fail}"
        );
        assert!(
            attachment.exists(),
            "warm land failure must not remove inbox file"
        );
        assert_eq!(status_text(&bridge), "share:1:0:1:hello");

        crate::picker::set_roots(dir.join("data"), dir.join("cache"), dir.join("good-tmp-2"));
        let warm_retry = call_land(&mut bridge);
        assert!(
            warm_retry["error"].is_null(),
            "warm land retry should succeed: {warm_retry}"
        );
        assert_eq!(status_text(&bridge), "share:1:1:0:hello");
        assert!(attachment.exists());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn warm_share_defers_when_change_action_yields_needs_apply_then_succeeds() {
        if run_in_child(
            "abi::share::tests::warm_share_defers_when_change_action_yields_needs_apply_then_succeeds",
            "EXACT_SHARE_DEFER_CHILD",
        ) {
            return;
        }
        let plan = contract::compile(CHANGE_APP).unwrap().encode();
        let dir =
            std::env::temp_dir().join(format!("exact-apple-share-defer-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let inbox = dir.join("inbox");
        std::fs::create_dir_all(&inbox).unwrap();
        std::fs::write(inbox.join("1.txt"), b"hello").unwrap();
        crate::picker::set_roots(dir.join("data"), dir.join("cache"), dir.join("tmp"));

        let mut bridge = Bridge::<NoData>::new();
        let boot_len = bridge.boot(&plan, NoData, Hooks::none(), 390.0, 844.0);
        let boot: serde_json::Value =
            serde_json::from_slice(bridge.output_bytes(boot_len as usize)).unwrap();
        assert!(boot["error"].is_null(), "{boot}");

        let (root_id, arm_id) = {
            let k = bridge.host.as_ref().unwrap().runner().kernel();
            (
                k.node_by_key(k.find_by_test_id("root")[0]).unwrap().id,
                k.node_by_key(k.find_by_test_id("arm")[0]).unwrap().id,
            )
        };
        // Press "Arm" so `change(armed, onArm)` becomes due and yields `needs_apply`.
        let press_len = bridge.dispatch(arm_id, 0, 0, 10.0);
        let press: serde_json::Value =
            serde_json::from_slice(bridge.output_bytes(press_len as usize)).unwrap();
        assert!(press["error"].is_null(), "{press}");

        let target = serde_json::json!({
            "action": "/share",
            "params": { "files": [{ "name": "files", "accept": ["text/plain"] }] }
        });
        let req = serde_json::json!({
            "root": root_id,
            "target": target,
            "share": {
                "v": 1,
                "files": [{ "file": "1.txt", "name": "note.txt", "type": "text/plain", "member": "files" }],
                "dropped": {}
            },
            "inbox": inbox.to_string_lossy()
        });

        // First claim sees `needs_apply`, commits the change receipt, and defers without losing the share.
        let first = call_share(&mut bridge, &req, 20.0);
        assert_eq!(
            first["error"].as_str(),
            Some("share: deferred until pending work is applied"),
            "{first}"
        );
        assert!(inbox.join("1.txt").exists());

        // Retrying after the deferred receipt is applied navigates cleanly and lands attachments.
        let second = call_share(&mut bridge, &req, 20.0);
        assert!(second["error"].is_null(), "{second}");
        let landed = call_land(&mut bridge);
        assert!(landed["error"].is_null(), "{landed}");
        assert!(inbox.join("1.txt").exists());

        // Directory attachments fail as `share: invalid: ` so they are retired instead of
        // retrying forever at the head of the warm queue.
        let subdir = inbox.join("not-a-file");
        std::fs::create_dir_all(&subdir).unwrap();
        let bad_req = serde_json::json!({
            "root": root_id,
            "target": target,
            "share": {
                "v": 1,
                "files": [{ "file": "not-a-file", "name": "dir", "type": "text/plain", "member": "files" }],
                "dropped": {}
            },
            "inbox": inbox.to_string_lossy()
        });
        let bad = call_share(&mut bridge, &bad_req, 21.0);
        assert!(
            bad["error"]
                .as_str()
                .is_some_and(|e| e.starts_with("share: invalid: ")),
            "expected permanent invalid error for directory attachment: {bad}"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn carried_reload_keeps_landed_cold_share_instead_of_reverting_to_pending() {
        if run_in_child(
            "abi::share::tests::carried_reload_keeps_landed_cold_share_instead_of_reverting_to_pending",
            "EXACT_SHARE_CARRIED_CHILD",
        ) {
            return;
        }
        let plan = contract::compile(APP).unwrap().encode();
        let dir =
            std::env::temp_dir().join(format!("exact-apple-share-carried-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let inbox = dir.join("inbox");
        std::fs::create_dir_all(&inbox).unwrap();
        std::fs::write(inbox.join("1.txt"), b"hello").unwrap();
        crate::picker::set_roots(dir.join("data"), dir.join("cache"), dir.join("tmp"));

        let mut bridge = Bridge::<NoData>::new();
        let target = serde_json::json!({
            "action": "/share",
            "params": { "text": "text", "files": [{ "name": "files", "accept": ["text/plain"] }] }
        });
        let req = serde_json::json!({
            "target": target,
            "share": {
                "v": 1,
                "text": "hello",
                "files": [{ "file": "1.txt", "name": "note.txt", "type": "text/plain", "member": "files" }],
                "dropped": {}
            },
            "inbox": inbox.to_string_lossy()
        });
        let cold = call_share(&mut bridge, &req, 0.0);
        assert!(cold["error"].is_null(), "{cold}");
        let boot_len = bridge.boot(&plan, NoData, Hooks::none(), 390.0, 844.0);
        let boot: serde_json::Value =
            serde_json::from_slice(bridge.output_bytes(boot_len as usize)).unwrap();
        assert!(boot["error"].is_null(), "{boot}");
        let land = call_land(&mut bridge);
        assert!(land["error"].is_null(), "{land}");
        assert_eq!(status_text(&bridge), "share:0:1:0:hello");
        assert!(bridge.launch_facts.shared.is_empty());

        // A state-preserving reload must keep the landed share (`files=1, pending=0`),
        // not re-seed pending tokens from stale `launch_facts.shared`.
        let carried = bridge.host.as_ref().unwrap().carry();
        let _ = bridge.input(plan.len());
        bridge.input[..plan.len()].copy_from_slice(&plan);
        let prep_len = bridge.prepare_plan_carried(
            plan.len(),
            NoData,
            Hooks::none(),
            390.0,
            844.0,
            None,
            Some(carried),
            None,
            crate::abi::boot::TreeBase::Live,
        );
        assert!(prep_len > 0);
        let commit_len = bridge.commit_plan();
        let committed: serde_json::Value =
            serde_json::from_slice(bridge.output_bytes(commit_len as usize)).unwrap();
        assert!(committed["error"].is_null(), "{committed}");
        assert_eq!(status_text(&bridge), "share:0:1:0:hello");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn acknowledged_share_binds_id_on_land_and_revokes_on_ack() {
        if run_in_child(
            "abi::share::tests::acknowledged_share_binds_id_on_land_and_revokes_on_ack",
            "EXACT_SHARE_ACK_CHILD",
        ) {
            return;
        }
        const ACK_APP: &str = r#"routes nav
  home "/"
  share "/share"

component App
  derive cur = top(nav)
  derive shared = sharedFiles(cur, "files")
  derive sid = shareId(cur)
  action go(loc: string)
    nav = go(nav, loc)
  action back
    nav = back(nav)
  view
    main navigationKey=`${cur.id}` navigationBack="back" navigate=go testId="root"
      text `${cur.name}:${sid}:${shared.files.length}:${shared.pending}:${searchParam(cur, "text")}` testId="status"
"#;
        let plan = contract::compile(ACK_APP).unwrap().encode();
        let dir =
            std::env::temp_dir().join(format!("exact-apple-share-ack-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let uuid = "550e8400-e29b-41d4-a716-446655440000";
        let inbox = dir.join(uuid.to_uppercase());
        std::fs::create_dir_all(&inbox).unwrap();
        std::fs::write(inbox.join("1.txt"), b"keep").unwrap();
        crate::picker::set_roots(dir.join("data"), dir.join("cache"), dir.join("tmp"));

        let target = serde_json::json!({
            "action": "/share",
            "claim": "acknowledged",
            "params": {
                "text": "text",
                "files": [{ "name": "files", "accept": ["text/plain"] }]
            }
        });
        let share = serde_json::json!({
            "v": 1,
            "text": "hello",
            "files": [{ "file": "1.txt", "name": "note.txt", "type": "text/plain", "member": "files" }],
            "dropped": {}
        });

        let mut bridge = Bridge::<NoData>::new();
        // Missing or non-UUID shareId is rejected as `share: invalid:`.
        let bad = call_share(
            &mut bridge,
            &serde_json::json!({ "target": target, "share": share, "inbox": inbox.to_string_lossy(), "shareId": "not-a-uuid" }),
            0.0,
        );
        assert!(
            bad["error"]
                .as_str()
                .is_some_and(|e| e.starts_with("share: invalid: ")),
            "{bad}"
        );

        // Cold acknowledged claim with valid uppercase UUID.
        let cold = call_share(
            &mut bridge,
            &serde_json::json!({ "target": target, "share": share, "inbox": inbox.to_string_lossy(), "shareId": uuid.to_uppercase() }),
            0.0,
        );
        assert!(cold["error"].is_null(), "{cold}");
        let boot_len = bridge.boot(&plan, NoData, Hooks::none(), 390.0, 844.0);
        let boot: serde_json::Value =
            serde_json::from_slice(bridge.output_bytes(boot_len as usize)).unwrap();
        assert!(boot["error"].is_null(), "{boot}");
        // While pending=1, `shareId(cur)` is empty.
        assert_eq!(status_text(&bridge), "share::0:1:hello");

        // After `land_share`, `shareId(cur)` returns canonical lowercase UUID and files=1, pending=0.
        let landed = call_land(&mut bridge);
        assert!(landed["error"].is_null(), "{landed}");
        assert_eq!(status_text(&bridge), format!("share:{uuid}:1:0:hello"));

        // Completing ack with `revoke: true` clears both `shareId(cur)` and `sharedFiles`.
        let ack = call_share(
            &mut bridge,
            &serde_json::json!({
                "op": "ack",
                "ticket": 1,
                "status": 200,
                "message": "",
                "id": uuid,
                "revoke": true
            }),
            15.0,
        );
        assert!(ack["error"].is_null(), "{ack}");
        assert_eq!(status_text(&bridge), "share::0:0:hello");

        // Warm text-only acknowledged share binds `shareId(cur)` immediately on delivery.
        let root_id = {
            let k = bridge.host.as_ref().unwrap().runner().kernel();
            k.node_by_key(k.find_by_test_id("root")[0]).unwrap().id
        };
        let uuid2 = "660e8400-e29b-41d4-a716-446655440000";
        let warm = call_share(
            &mut bridge,
            &serde_json::json!({
                "root": root_id,
                "target": target,
                "share": { "v": 1, "text": "textonly", "files": [], "dropped": {} },
                "inbox": inbox.to_string_lossy(),
                "shareId": uuid2
            }),
            20.0,
        );
        assert!(warm["error"].is_null(), "{warm}");
        assert_eq!(status_text(&bridge), format!("share:{uuid2}:0:0:textonly"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn data_source_share_ack_round_trips_through_bridge_ops() {
        struct AckSource;
        impl DataSource for AckSource {
            fn query(&mut self, source: &str, _: &[Value]) -> Result<Value, DataError> {
                Err(DataError::UnknownSource(source.into()))
            }
            fn answer(
                &mut self,
                _: &mut exact_runner::Store,
                source: &str,
                args: &[Value],
            ) -> Result<exact_runner::Answer, DataError> {
                if source != "ackShare" {
                    return Err(DataError::UnknownSource(source.into()));
                }
                let id = args.first().and_then(Value::as_str).unwrap_or("");
                Ok(exact_runner::Answer::Later(exact_data::share::acknowledge(
                    id,
                )))
            }
            fn parse(
                &mut self,
                _: &mut exact_runner::Store,
                source: &str,
                _: &[Value],
                outcome: exact_runner::Outcome,
            ) -> Result<exact_runner::Answer, DataError> {
                if source != "ackShare" {
                    return Err(DataError::UnknownSource(source.into()));
                }
                let text = match exact_data::share::reply(&outcome) {
                    Ok(()) => "ok".to_string(),
                    Err((status, msg)) => format!("err:{status}:{msg}"),
                };
                Ok(exact_runner::Answer::Now(Value::str(&text)))
            }
        }

        const APP_WITH_ACK: &str = r#"routes nav
  home "/"
  share "/share"

component App
  derive cur = top(nav)
  derive sid = shareId(cur)
  mutation acked as shape string
  action go(loc: string)
    nav = go(nav, loc)
  action doAck
    send acked = ackShare(sid)
  view
    main navigationKey=`${cur.id}` navigate=go testId="root"
      text `${sid}:${match acked { case some(v) => v, case none => "" }}` testId="status"
      button "Ack" press=doAck testId="ack"
"#;

        let plan = contract::compile(APP_WITH_ACK).unwrap().encode();
        let mut bridge = Bridge::<AckSource>::new();
        let boot_len = bridge.boot(&plan, AckSource, Hooks::none(), 390.0, 844.0);
        let boot: serde_json::Value =
            serde_json::from_slice(bridge.output_bytes(boot_len as usize)).unwrap();
        assert!(boot["error"].is_null(), "{boot}");

        let root_id = {
            let k = bridge.host.as_ref().unwrap().runner().kernel();
            k.node_by_key(k.find_by_test_id("root")[0]).unwrap().id
        };
        let uuid = "550e8400-e29b-41d4-a716-446655440000";
        let target = serde_json::json!({
            "action": "/share",
            "claim": "acknowledged",
            "params": { "text": "text" }
        });
        let delivered = {
            let req = serde_json::json!({
                "root": root_id,
                "target": target,
                "share": { "v": 1, "text": "hi", "files": [], "dropped": {} },
                "inbox": "/tmp/fake-inbox",
                "shareId": uuid
            });
            let bytes = serde_json::to_vec(&req).unwrap();
            let len = bridge.input_write(&bytes);
            let out = bridge.share(len, 10.0);
            serde_json::from_slice::<serde_json::Value>(bridge.output_bytes(out as usize)).unwrap()
        };
        assert!(delivered["error"].is_null(), "{delivered}");

        let ack_btn_id = {
            let k = bridge.host.as_ref().unwrap().runner().kernel();
            k.node_by_key(k.find_by_test_id("ack")[0]).unwrap().id
        };
        let press_len = bridge.dispatch(ack_btn_id, 0, 0, 20.0);
        let press: serde_json::Value =
            serde_json::from_slice(bridge.output_bytes(press_len as usize)).unwrap();
        let share_ack_op = press["ops"]
            .as_array()
            .unwrap()
            .iter()
            .find(|op| op["op"] == "shareAck")
            .expect("expected shareAck op in batch");
        let ticket = share_ack_op["ticket"].as_u64().unwrap();
        assert_eq!(share_ack_op["shareId"], uuid);
        assert!(
            share_ack_op.get("id").is_none(),
            "shareAck must use `shareId` so Swift adapter decoder does not parse UUID as node id"
        );

        // A stale reply carrying a different UUID on the same ticket number (e.g. from an
        // earlier runner generation after reboot) must neither revoke nor settle this ticket.
        let wrong_uuid = "990e8400-e29b-41d4-a716-446655440000";
        let stale_reply = serde_json::json!({
            "op": "ack",
            "ticket": ticket,
            "status": 200,
            "message": "",
            "id": wrong_uuid,
            "revoke": true
        });
        let sbytes = serde_json::to_vec(&stale_reply).unwrap();
        let slen = bridge.input_write(&sbytes);
        let sout = bridge.share(slen, 22.0);
        let stale_out: serde_json::Value =
            serde_json::from_slice(bridge.output_bytes(sout as usize)).unwrap();
        assert!(stale_out["error"].is_null(), "{stale_out}");
        {
            let k = bridge.host.as_ref().unwrap().runner().kernel();
            let status_key = k.find_by_test_id("status")[0];
            let cur_text = k
                .node_by_key(status_key)
                .unwrap()
                .props
                .str(exact_kernel::PropId::Text)
                .unwrap_or("");
            assert_eq!(
                cur_text,
                format!("{uuid}:"),
                "stale mismatched-UUID ack must leave live ticket and shareId untouched"
            );
        }

        // Complete the ticket with status 200 and revoke=true.
        let reply = serde_json::json!({
            "op": "ack",
            "ticket": ticket,
            "status": 200,
            "message": "",
            "id": uuid,
            "revoke": true
        });
        let bytes = serde_json::to_vec(&reply).unwrap();
        let len = bridge.input_write(&bytes);
        let out = bridge.share(len, 25.0);
        let completed: serde_json::Value =
            serde_json::from_slice(bridge.output_bytes(out as usize)).unwrap();
        assert!(completed["error"].is_null(), "{completed}");

        // The mutation settled to "ok" and `shareId(cur)` was revoked to "".
        let k = bridge.host.as_ref().unwrap().runner().kernel();
        let status_key = k.find_by_test_id("status")[0];
        let text = k
            .node_by_key(status_key)
            .unwrap()
            .props
            .str(exact_kernel::PropId::Text)
            .unwrap_or("");
        assert_eq!(text, ":ok");
    }

    #[test]
    fn non_claim_navigation_cannot_reuse_live_share_token_and_non_retaining_handler_defers() {
        const REDIRECTING_APP: &str = r#"routes nav
  home "/"
  login "/login"
  share "/share"

component App
  state signedIn = false
  derive cur = top(nav)
  derive sid = shareId(cur)
  action signIn
    signedIn = true
  action go(loc: string)
    if signedIn
      nav = go(nav, loc)
    else
      nav = go(nav, "/login")
  action pushRaw(loc: string)
    nav = push(nav, loc)
  view
    main navigationKey=`${cur.id}` navigate=go testId="root"
      button "SignIn" press=signIn testId="signin"
      text `${cur.name}:${sid}:${cur.url}` testId="status"
"#;

        let plan = contract::compile(REDIRECTING_APP).unwrap().encode();
        let mut bridge = Bridge::<NoData>::new();
        let boot_len = bridge.boot(&plan, NoData, Hooks::none(), 390.0, 844.0);
        let boot: serde_json::Value =
            serde_json::from_slice(bridge.output_bytes(boot_len as usize)).unwrap();
        assert!(boot["error"].is_null(), "{boot}");

        let status = |b: &Bridge<NoData>| -> String {
            let k = b.host.as_ref().unwrap().runner().kernel();
            let key = k.find_by_test_id("status")[0];
            k.node_by_key(key)
                .unwrap()
                .props
                .str(exact_kernel::PropId::Text)
                .unwrap_or("")
                .to_string()
        };
        let root_id = {
            let k = bridge.host.as_ref().unwrap().runner().kernel();
            k.node_by_key(k.find_by_test_id("root")[0]).unwrap().id
        };
        let target = serde_json::json!({
            "action": "/share",
            "claim": "acknowledged",
            "params": { "text": "text" }
        });
        let uuid = "550e8400-e29b-41d4-a716-446655440000";

        // While signed out, `navigate` redirects to `/login` and returns Ok; the claim must
        // defer instead of holding an unreachable active share.
        let redirected = call_share(
            &mut bridge,
            &serde_json::json!({
                "root": root_id,
                "target": target,
                "share": { "v": 1, "text": "gated", "files": [], "dropped": {} },
                "inbox": "/tmp/fake-inbox",
                "shareId": uuid
            }),
            5.0,
        );
        assert_eq!(
            redirected["error"].as_str(),
            Some("share: deferred: navigation handler did not retain share location"),
            "{redirected}"
        );
        assert_eq!(status(&bridge), "login::/login");

        // Sign in and claim again; now `/share` is retained and bound to `uuid`.
        let signin_id = {
            let k = bridge.host.as_ref().unwrap().runner().kernel();
            k.node_by_key(k.find_by_test_id("signin")[0]).unwrap().id
        };
        let _ = bridge.dispatch(signin_id, 0, 0, 10.0);
        let delivered = call_share(
            &mut bridge,
            &serde_json::json!({
                "root": root_id,
                "target": target,
                "share": { "v": 1, "text": "gated", "files": [], "dropped": {} },
                "inbox": "/tmp/fake-inbox",
                "shareId": uuid
            }),
            15.0,
        );
        assert!(delivered["error"].is_null(), "{delivered}");
        let live_status = status(&bridge);
        assert!(
            live_status.starts_with(&format!("share:{uuid}:/share?")),
            "{live_status}"
        );
        let live_url = live_status.splitn(3, ':').nth(2).unwrap().to_string();
        assert!(live_url.contains("_exact_share="), "{live_url}");

        // A non-claim navigation reusing the exact live `_exact_share` token (via `host_go`
        // or `host_root`) must strip `_exact_share` and expose empty `shareId`.
        let _ = bridge
            .host
            .as_mut()
            .unwrap()
            .runner_mut()
            .host_go(&live_url);
        let after_go = status(&bridge);
        assert!(
            after_go.starts_with("share::") && !after_go.contains("_exact_share"),
            "non-claim host_go must strip live _exact_share: {after_go}"
        );
        let _ = bridge
            .host
            .as_mut()
            .unwrap()
            .runner_mut()
            .host_root(&live_url);
        let after_root = status(&bridge);
        assert!(
            after_root.starts_with("share::") && !after_root.contains("_exact_share"),
            "non-claim host_root must strip live _exact_share: {after_root}"
        );
        // URL normalization removes literal `\t`/`\n`/`\r`; a smuggled `_exact_\tshare`
        // must be stripped BEFORE route matching so `go`/`replace` cannot restore the token.
        let smuggled = live_url.replace("_exact_share=", "_exact_\tshare=");
        let _ = bridge
            .host
            .as_mut()
            .unwrap()
            .runner_mut()
            .host_go(&smuggled);
        let after_tab = status(&bridge);
        assert!(
            after_tab.starts_with("share::") && !after_tab.contains("_exact_share"),
            "tab-smuggled _exact_share must be stripped before normalization: {after_tab}"
        );
    }

    #[test]
    fn reclaiming_same_uuid_revokes_all_prior_file_tokens() {
        let dir =
            std::env::temp_dir().join(format!("exact-share-multi-revoke-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let inbox = dir.join("inbox");
        std::fs::create_dir_all(&inbox).unwrap();
        std::fs::write(inbox.join("1.txt"), b"hello").unwrap();

        let plan = contract::compile(APP).unwrap().encode();
        let mut bridge = Bridge::<NoData>::new();
        let boot_len = bridge.boot(&plan, NoData, Hooks::none(), 390.0, 844.0);
        let boot: serde_json::Value =
            serde_json::from_slice(bridge.output_bytes(boot_len as usize)).unwrap();
        assert!(boot["error"].is_null(), "{boot}");

        let root_id = {
            let k = bridge.host.as_ref().unwrap().runner().kernel();
            k.node_by_key(k.find_by_test_id("root")[0]).unwrap().id
        };
        let target = serde_json::json!({
            "action": "/share",
            "claim": "acknowledged",
            "params": {
                "text": "text",
                "files": [{ "name": "files", "accept": ["text/plain"] }]
            }
        });
        let uuid = "770e8400-e29b-41d4-a716-446655440000";
        let req = serde_json::json!({
            "root": root_id,
            "target": target,
            "share": {
                "v": 1,
                "text": "first",
                "files": [{ "file": "1.txt", "name": "a.txt", "type": "text/plain", "member": "files" }],
                "dropped": {}
            },
            "inbox": inbox.to_string_lossy(),
            "shareId": uuid
        });

        // Claim and land once (producing first file token), then reclaim the same UUID
        // without revoking first (simulating a dropped batch across carried reload).
        assert!(call_share(&mut bridge, &req, 10.0)["error"].is_null());
        assert!(call_land(&mut bridge)["error"].is_null());
        assert!(call_share(&mut bridge, &req, 20.0)["error"].is_null());
        assert!(call_land(&mut bridge)["error"].is_null());

        let carried_before = bridge.host.as_ref().unwrap().carry();
        assert_eq!(
            carried_before.shared_tokens.len(),
            2,
            "two distinct file tokens live"
        );

        // A single revoke for `uuid` must revoke BOTH claims' file tokens.
        let revoked = call_share(
            &mut bridge,
            &serde_json::json!({ "op": "revoke", "id": uuid }),
            30.0,
        );
        assert!(revoked["error"].is_null(), "{revoked}");
        let carried_after = bridge.host.as_ref().unwrap().carry();
        assert!(
            carried_after.shared_tokens.is_empty(),
            "both claims' file tokens must be revoked: {:?}",
            carried_after.shared_tokens
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reconcile_keeps_carried_boot_and_drops_removed_share_route() {
        let bytes = contract::compile(APP).unwrap().encode();
        let dir = std::env::temp_dir().join(format!(
            "exact-apple-share-reconcile-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let inbox = dir.join("inbox");
        std::fs::create_dir_all(&inbox).unwrap();
        std::fs::write(inbox.join("1.txt"), b"hello").unwrap();

        let mut bridge = Bridge::<NoData>::new();
        let target = serde_json::json!({
            "action": "/share",
            "claim": "acknowledged",
            "params": {
                "text": "text",
                "files": [{ "name": "files", "accept": ["text/plain"] }]
            }
        });
        let uuid = "880e8400-e29b-41d4-a716-446655440000";
        let boot_len = bridge.boot(&bytes, NoData, Hooks::none(), 390.0, 844.0);
        assert!(serde_json::from_slice::<serde_json::Value>(
            bridge.output_bytes(boot_len as usize)
        )
        .unwrap()["error"]
            .is_null());

        let root_id = {
            let k = bridge.host.as_ref().unwrap().runner().kernel();
            k.node_by_key(k.find_by_test_id("root")[0]).unwrap().id
        };
        // Warm claim with files -> pending cold_share (unlanded).
        let req = serde_json::json!({
            "root": root_id,
            "target": target,
            "share": {
                "v": 1,
                "text": "hi",
                "files": [{ "file": "1.txt", "name": "a.txt", "type": "text/plain", "member": "files" }],
                "dropped": {}
            },
            "inbox": inbox.to_string_lossy(),
            "shareId": uuid
        });
        assert!(call_share(&mut bridge, &req, 10.0)["error"].is_null());
        assert!(bridge.cold_share.is_some());

        // Carried `boot_plan` keeps `cold_share`, so `reconcile` reports live (no error).
        bridge.input.resize(bytes.len(), 0);
        bridge.input[..bytes.len()].copy_from_slice(&bytes);
        let reboot_len = bridge.boot_plan(bytes.len(), NoData, Hooks::none(), 390.0, 844.0);
        assert!(serde_json::from_slice::<serde_json::Value>(
            bridge.output_bytes(reboot_len as usize)
        )
        .unwrap()["error"]
            .is_null());
        let rec = call_share(
            &mut bridge,
            &serde_json::json!({ "op": "reconcile", "id": uuid, "hasPendingLand": true }),
            20.0,
        );
        assert!(
            rec["error"].is_null(),
            "carried boot_plan must stay live: {rec}"
        );

        // Land it, then reload with an incompatible route table that STILL has `/share`
        // (adds a new tab) -> top share visit and UUID binding survive.
        assert!(call_land(&mut bridge)["error"].is_null());
        let with_extra_tab = contract::compile(
            r#"routes nav
  home "/"
  extra "/extra"
  share "/share"

component App
  derive cur = top(nav)
  action go(loc: string)
    nav = go(nav, loc)
  action back
    nav = back(nav)
  view
    main navigationKey=`${cur.id}` navigationBack="back" navigate=go testId="root"
      text `${shareId(cur)}` testId="sid"
"#,
        )
        .unwrap()
        .encode();
        bridge.input.resize(with_extra_tab.len(), 0);
        bridge.input[..with_extra_tab.len()].copy_from_slice(&with_extra_tab);
        let len = bridge.boot_plan(with_extra_tab.len(), NoData, Hooks::none(), 390.0, 844.0);
        assert!(
            serde_json::from_slice::<serde_json::Value>(bridge.output_bytes(len as usize)).unwrap()
                ["error"]
                .is_null()
        );
        let rec_kept = call_share(
            &mut bridge,
            &serde_json::json!({ "op": "reconcile", "id": uuid, "hasPendingLand": false }),
            30.0,
        );
        assert!(
            rec_kept["error"].is_null(),
            "incompatible table keeping /share must preserve active share: {rec_kept}"
        );

        // Reload with a route table that REMOVES `/share` -> orphaned share is pruned
        // and `reconcile` reports `share: released-active`.
        let without_share = contract::compile(
            r#"routes nav
  home "/"

component App
  derive cur = top(nav)
  action go(loc: string)
    nav = go(nav, loc)
  view
    main navigationKey=`${cur.id}` navigate=go testId="root"
      text `${shareId(cur)}` testId="sid"
"#,
        )
        .unwrap()
        .encode();
        bridge.input.resize(without_share.len(), 0);
        bridge.input[..without_share.len()].copy_from_slice(&without_share);
        let len = bridge.boot_plan(without_share.len(), NoData, Hooks::none(), 390.0, 844.0);
        assert!(
            serde_json::from_slice::<serde_json::Value>(bridge.output_bytes(len as usize)).unwrap()
                ["error"]
                .is_null()
        );
        let rec_dropped = call_share(
            &mut bridge,
            &serde_json::json!({ "op": "reconcile", "id": uuid, "hasPendingLand": false }),
            40.0,
        );
        assert_eq!(
            rec_dropped["error"].as_str(),
            Some("share: released-active"),
            "removing /share route must release orphaned share: {rec_dropped}"
        );

        // `ack-admit` rejects an unknown/canceled ticket so Swift never retires disk for it.
        let admit = call_share(
            &mut bridge,
            &serde_json::json!({ "op": "ack-admit", "ticket": 9999, "id": uuid }),
            50.0,
        );
        assert_eq!(admit["error"].as_str(), Some("share: canceled"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn warm_dropped_only_share_revokes_member_token() {
        let bytes = contract::compile(APP).unwrap().encode();
        let dir = std::env::temp_dir().join(format!(
            "exact-apple-share-dropped-only-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let inbox = dir.join("inbox");
        std::fs::create_dir_all(&inbox).unwrap();

        let mut bridge = Bridge::<NoData>::new();
        let boot_len = bridge.boot(&bytes, NoData, Hooks::none(), 390.0, 844.0);
        assert!(serde_json::from_slice::<serde_json::Value>(
            bridge.output_bytes(boot_len as usize)
        )
        .unwrap()["error"]
            .is_null());

        let root_id = {
            let k = bridge.host.as_ref().unwrap().runner().kernel();
            k.node_by_key(k.find_by_test_id("root")[0]).unwrap().id
        };
        let uuid = "990e8400-e29b-41d4-a716-446655440000";
        let req = serde_json::json!({
            "root": root_id,
            "target": {
                "action": "/share",
                "claim": "acknowledged",
                "params": {
                    "text": "text",
                    "files": [{ "name": "files", "accept": ["text/plain"] }]
                }
            },
            "share": { "v": 1, "text": "only-dropped", "files": [], "dropped": { "files": 2 } },
            "inbox": inbox.to_string_lossy(),
            "shareId": uuid
        });
        assert!(call_share(&mut bridge, &req, 10.0)["error"].is_null());
        assert_eq!(bridge.host.as_ref().unwrap().carry().shared_tokens.len(), 1);

        let revoked = call_share(
            &mut bridge,
            &serde_json::json!({ "op": "revoke", "id": uuid }),
            20.0,
        );
        assert!(revoked["error"].is_null(), "{revoked}");
        assert!(
            bridge
                .host
                .as_ref()
                .unwrap()
                .carry()
                .shared_tokens
                .is_empty(),
            "dropped-only member token must be revoked on acknowledge"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
