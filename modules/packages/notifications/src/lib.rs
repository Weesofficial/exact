//! `@exact/notifications` (and sub-entry `@exact/notifications/push`): Unified local
//! and remote push notification core with cooperative delegate registration
//! (LLP 1172.008.000 §3.2, LLP 1172.016 E8, LLP 1172.017 E2/E10).
//!
//! Local (`local` slice, `unattended`) and push (`push` slice, `attended`) share one
//! permission, channel, action, and tap pipeline while remaining separate removable
//! link units (P9). Never replaces `UIApplication.delegate` and never drops remote
//! taps lacking a `navigate` field.
#![forbid(unsafe_code)]

pub mod native;
#[cfg(all(test, target_os = "macos"))]
mod swift_tests;
#[cfg(test)]
mod tests;

use exact_module_door::streams::LosslessStream;
use exact_module_doubles::{L1Reducer, ReducerEffect, ReducerInput, ReducerState, StepEnv};
use exact_module_schema::*;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value as Json};
use std::collections::BTreeMap;

pub use exact_module_schema::local::NOTIFICATIONS as PACKAGE_ID;

/// The `local` slice's Android library manifest, declaring the receiver that posts a
/// delayed reminder when its alarm fires. An app linking `local` merges it into its
/// application manifest (`exact_module_schema::android::assemble_android_manifest`).
pub const ANDROID_MANIFEST_PATH: &str = "android/AndroidManifest.xml";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ApnsEnvironment {
    Sandbox,
    Production,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChannelConfig {
    pub id: String,
    pub name: String,
    pub importance: u8,
    pub sound: Option<String>,
    /// Indicates custom native hatches applied AFTER platform defaults.
    pub custom_hatches_applied: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LocalTrigger {
    Immediate,
    AfterDelayMs { delay_ms: u64, repeats: bool },
    Calendar { hour: u8, minute: u8, repeats: bool },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalNotification {
    pub id: String,
    pub channel_id: String,
    pub title: String,
    pub body: String,
    pub trigger: LocalTrigger,
    pub attachment_uri: Option<String>,
    pub data: Json,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NotificationActionEvent {
    pub notification_id: String,
    pub action_id: String,
    pub foreground: bool,
    pub navigate: Option<String>,
    pub data: Json,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemotePushPayload {
    pub id: String,
    pub content_available: bool,
    pub title: Option<String>,
    pub navigate: Option<String>,
    pub data: Json,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PushSubscription {
    pub token: String,
    pub apns_environment: Option<ApnsEnvironment>,
    pub vapid_public_key: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotificationError {
    Destroyed,
    InvalidTrigger(String),
    InvalidChannel(String),
    PermissionDenied(String),
    InvalidTapUrl(String),
    InvalidVapidKey,
    NotSubscribed,
}

/// Cooperative delegate hook descriptor registered alongside embedder delegates
/// without replacing `UIApplication.delegate` or calling `class_addMethod` (LLP 1172.017 E2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CooperativeDelegateHook {
    pub hook_name: &'static str,
    pub cooperative_only: bool,
}

pub const COOPERATIVE_HOOKS: &[CooperativeDelegateHook] = &[
    CooperativeDelegateHook {
        hook_name: "userNotificationCenter:willPresentNotification",
        cooperative_only: true,
    },
    CooperativeDelegateHook {
        hook_name: "userNotificationCenter:didReceiveNotificationResponse",
        cooperative_only: true,
    },
    CooperativeDelegateHook {
        hook_name: "application:didReceiveRemoteNotification:fetchCompletionHandler",
        cooperative_only: true,
    },
];

/// Unified session-scoped local + remote push notification pipeline.
pub struct NotificationCenterCore {
    destroyed: bool,
    channels: BTreeMap<String, ChannelConfig>,
    delivered: BTreeMap<String, LocalNotification>,
    push_subscription: Option<PushSubscription>,
    action_stream: LosslessStream<Json>,
    silent_wake_stream: LosslessStream<Json>,
}

impl Default for NotificationCenterCore {
    fn default() -> Self {
        let mut channels = BTreeMap::new();
        channels.insert(
            "default".into(),
            ChannelConfig {
                id: "default".into(),
                name: "Default".into(),
                importance: 3,
                sound: None,
                custom_hatches_applied: false,
            },
        );
        Self {
            destroyed: false,
            channels,
            delivered: BTreeMap::new(),
            push_subscription: None,
            action_stream: LosslessStream::new(128),
            silent_wake_stream: LosslessStream::new(128),
        }
    }
}

impl NotificationCenterCore {
    /// Creates or updates a runtime notification channel, applying platform defaults
    /// BEFORE optional custom hatches (LLP 1172.008.000 §3.2).
    pub fn upsert_channel(
        &mut self,
        id: &str,
        name: &str,
        importance: u8,
        sound: Option<String>,
        apply_hatch: bool,
    ) -> Result<&ChannelConfig, NotificationError> {
        if self.destroyed {
            return Err(NotificationError::Destroyed);
        }
        if id.is_empty() || name.is_empty() || importance > 5 {
            return Err(NotificationError::InvalidChannel(
                "channel requires non-empty id/name and importance 0..=5".into(),
            ));
        }
        let cfg = ChannelConfig {
            id: id.into(),
            name: name.into(),
            importance,
            sound,
            custom_hatches_applied: apply_hatch,
        };
        self.channels.insert(id.into(), cfg);
        Ok(self.channels.get(id).unwrap())
    }

    pub fn schedule_local(&mut self, notif: LocalNotification) -> Result<(), NotificationError> {
        if self.destroyed {
            return Err(NotificationError::Destroyed);
        }
        if !self.channels.contains_key(&notif.channel_id) {
            return Err(NotificationError::InvalidChannel(format!(
                "unknown channel {}",
                notif.channel_id
            )));
        }
        match notif.trigger {
            LocalTrigger::AfterDelayMs {
                delay_ms,
                repeats: true,
            } if delay_ms < 60_000 => {
                return Err(NotificationError::InvalidTrigger(
                    "repeating delay trigger must be >= 60_000 ms".into(),
                ));
            }
            LocalTrigger::Calendar { hour, minute, .. } if hour > 23 || minute > 59 => {
                return Err(NotificationError::InvalidTrigger(
                    "calendar trigger hour/minute out of range".into(),
                ));
            }
            _ => {}
        }
        self.delivered.insert(notif.id.clone(), notif);
        Ok(())
    }

    pub fn delivered_ids(&self) -> Vec<String> {
        self.delivered.keys().cloned().collect()
    }

    pub fn clear_delivered(&mut self, id: &str) -> bool {
        self.delivered.remove(id).is_some()
    }

    /// Registers push subscription with explicit APNs environment or Web Push VAPID validation.
    pub fn subscribe_push(
        &mut self,
        token: &str,
        apns_environment: Option<ApnsEnvironment>,
        vapid_public_key: Option<String>,
    ) -> Result<PushSubscription, NotificationError> {
        if self.destroyed {
            return Err(NotificationError::Destroyed);
        }
        if let Some(ref vapid) = vapid_public_key {
            if !local::vapid_encoding(vapid) {
                return Err(NotificationError::InvalidVapidKey);
            }
        }
        let sub = PushSubscription {
            token: token.into(),
            apns_environment,
            vapid_public_key,
        };
        self.push_subscription = Some(sub.clone());
        Ok(sub)
    }

    pub fn unsubscribe_push(&mut self) -> Result<(), NotificationError> {
        if self.push_subscription.take().is_none() {
            return Err(NotificationError::NotSubscribed);
        }
        Ok(())
    }

    /// Dispatches a local or remote notification tap/action through the unified pipeline.
    /// NEVER drops a remote tap that omits `navigate` (LLP 1172.016 E8) and supports
    /// `foreground: false` background action execution without launching an Activity.
    pub fn handle_tap_or_action(
        &mut self,
        event: NotificationActionEvent,
    ) -> Result<(), NotificationError> {
        if self.destroyed {
            return Err(NotificationError::Destroyed);
        }
        let _ = self.action_stream.push(action_stream_item(&event));
        Ok(())
    }

    /// Routes a silent/data push (`content-available: 1`) directly into the wake stream
    /// without blocking the OS push delivery thread on a latch.
    pub fn receive_remote_push(
        &mut self,
        payload: RemotePushPayload,
    ) -> Result<bool, NotificationError> {
        if self.destroyed {
            return Err(NotificationError::Destroyed);
        }
        if payload.content_available {
            let _ = self
                .silent_wake_stream
                .push(serde_json::to_value(&payload).unwrap_or(Json::Null));
            return Ok(true);
        }
        self.delivered.insert(
            payload.id.clone(),
            LocalNotification {
                id: payload.id,
                channel_id: "default".into(),
                title: payload.title.unwrap_or_default(),
                body: String::new(),
                trigger: LocalTrigger::Immediate,
                attachment_uri: None,
                data: payload.data,
            },
        );
        Ok(false)
    }

    pub fn drain_actions(&mut self) -> Vec<Json> {
        let mut out = Vec::new();
        let _ = self.action_stream.drain_batch(128, |batch| {
            out.extend_from_slice(batch);
            Ok(())
        });
        out
    }

    pub fn drain_silent_wakes(&mut self) -> Vec<Json> {
        let mut out = Vec::new();
        let _ = self.silent_wake_stream.drain_batch(128, |batch| {
            out.extend_from_slice(batch);
            Ok(())
        });
        out
    }

    /// Deterministic teardown clearing session streams and listeners (LLP 1172.008 E9).
    pub fn destroy(&mut self) {
        self.destroyed = true;
        self.action_stream.end_clean();
        self.silent_wake_stream.end_clean();
        self.push_subscription = None;
    }
}

/// The one wire shape of an `actions` stream item on every target: a JSON string holding
/// `{"notificationId","actionId","foreground","navigate","data"}` in that key order.
/// The Web module builds the same bytes with `JSON.stringify` (`actionStreamItem`).
pub fn action_stream_item(event: &NotificationActionEvent) -> Json {
    Json::String(serde_json::to_string(event).expect("action event serializes"))
}

fn subscription() -> ShapeDecl {
    ShapeDecl {
        name: "PushSubscription".into(),
        fields: vec![
            FieldDecl {
                name: "token".into(),
                ty: TypeRef::String {
                    max_bytes: Some(4096),
                },
                optional: false,
                doc: "Push token or Web Push endpoint JSON.".into(),
            },
            FieldDecl {
                name: "apnsEnvironment".into(),
                ty: TypeRef::Option {
                    inner: Box::new(TypeRef::String {
                        max_bytes: Some(16),
                    }),
                },
                optional: true,
                doc: "Explicit APNs sandbox or production environment.".into(),
            },
        ],
        doc: "Remote push registration result.".into(),
    }
}

fn push_event() -> ShapeDecl {
    ShapeDecl {
        name: "PushEvent".into(),
        fields: ["kind", "title", "body", "tag", "action", "data", "navigate"]
            .map(|name| FieldDecl {
                name: name.into(),
                ty: TypeRef::String {
                    max_bytes: Some(4096),
                },
                optional: false,
                doc: String::new(),
            })
            .into(),
        doc: "A visible push or a notification click in an open page.".into(),
    }
}

pub fn schema() -> ModuleSchema {
    let limited = |target, binding: &str, allowed_values, reason: &str| TargetSupport {
        target,
        supported: true,
        min_os: None,
        refusal_reason: Some(reason.into()),
        binding: Some(binding.into()),
        predicates: vec![SupportPredicate {
            field: SLICE_PREDICATE.into(),
            allowed_values,
        }],
        receipt_class: ReceiptClass::Unattended,
    };
    let refused = |target, reason: &str| TargetSupport {
        target,
        supported: false,
        min_os: None,
        refusal_reason: Some(reason.into()),
        binding: None,
        predicates: vec![],
        receipt_class: ReceiptClass::Unattended,
    };
    let desktop = "This host has no provider for local notifications or remote push. Use subscribePush(), unsubscribePush() and pushEvents() on the web.";
    ModuleSchema {
        package_id: PACKAGE_ID.into(),
        kind: ModuleKind::FirstParty,
        version: "0.1.0".into(),
        doc: "Unified local notifications and optional remote push (@exact/notifications/push)."
            .into(),
        allowed_profiles: vec![],
        coordinators: vec![CoordinatorDecl {
            name: "user-notification-center".into(),
            policy: CoordinatorPolicy::Share,
        }],
        shapes: vec![subscription(), push_event()],
        enums: vec![],
        slices: vec![
            SliceDecl {
                name: "local".into(),
                link_unit: "exact_pkg_notifications_local".into(),
                shared_rust_core: Some("exact-pkg-notifications".into()),
                host_services: vec![],
                grants: vec![GrantSpec::Capability {
                    name: "notifications.deliver".into(),
                }],
                contributions: vec![
                    BundleContribution::AndroidPermission {
                        name: "android.permission.POST_NOTIFICATIONS".into(),
                    },
                    BundleContribution::AndroidManifestFragment {
                        path: ANDROID_MANIFEST_PATH.into(),
                        xml: include_str!("../android/AndroidManifest.xml").into(),
                    },
                    BundleContribution::CooperativeDelegate {
                        protocol: "UNUserNotificationCenterDelegate".into(),
                    },
                ],
                required_config_keys: vec![],
                doc: "Local notifications, channels, triggers, and background actions.".into(),
            },
            SliceDecl {
                name: "push".into(),
                link_unit: "exact_pkg_notifications_push".into(),
                shared_rust_core: Some("exact-pkg-notifications".into()),
                host_services: vec![],
                grants: vec![GrantSpec::Capability {
                    name: "notifications.push".into(),
                }],
                contributions: vec![
                    BundleContribution::Entitlement {
                        key: "aps-environment".into(),
                        value: "development".into(),
                        privileged: false,
                    },
                    BundleContribution::OsExtension {
                        extension_kind: "com.apple.usernotifications.service".into(),
                        target_name: "NotificationServiceExtension".into(),
                    },
                    BundleContribution::CooperativeDelegate {
                        protocol: "UIApplicationDelegate.remoteNotifications".into(),
                    },
                ],
                required_config_keys: vec![local::WEB_VAPID.into()],
                doc: "Remote APNs/FCM/Web Push transport and silent wakes.".into(),
            },
            SliceDecl {
                name: "events".into(),
                link_unit: "exact_pkg_notifications_events".into(),
                shared_rust_core: None,
                host_services: vec![],
                grants: vec![GrantSpec::Capability {
                    name: "notifications.push".into(),
                }],
                contributions: vec![],
                required_config_keys: vec![],
                doc: "Receipts and clicks while a web page is open.".into(),
            },
        ],
        providers: vec![ProviderDecl {
            name: "default".into(),
            default_for_targets: vec![Target::Ios, Target::Android, Target::Web, Target::Macos, Target::Linux],
            targets: vec![
                limited(
                    Target::Ios,
                    "UNUserNotificationCenter",
                    vec!["local".into(), "push".into()],
                    "Remove pushEvents() on iOS. Use it only on the web.",
                ),
                limited(
                    Target::Android,
                    "NotificationManagerFcm",
                    vec!["local".into()],
                    "Remote push delivery has no Android adapter. Remove subscribePush(), unsubscribePush() and pushEvents() or use the web.",
                ),
                TargetSupport {
                    target: Target::Web,
                    supported: true,
                    min_os: None,
                    refusal_reason: None,
                    binding: Some("createNotificationsSession".into()),
                    predicates: vec![],
                    receipt_class: ReceiptClass::Unattended,
                },
                limited(
                    Target::Macos,
                    "UNUserNotificationCenter",
                    vec!["local".into()],
                    "macOS supports scheduleLocal only. Remove subscribePush(), unsubscribePush() and pushEvents() or use the web.",
                ),
                limited(
                    Target::Linux,
                    "org.freedesktop.portal.Notification",
                    vec!["local".into()],
                    "Linux supports scheduleLocal only. Remove subscribePush(), unsubscribePush() and pushEvents() or use the web.",
                ),
                refused(Target::Windows, desktop),
                refused(Target::Tvos, "tvOS does not show interactive notification banners."),
            ],
            contributions: vec![],
            required_config_keys: vec![],
        }],
        operations: vec![
            OperationDecl {
                name: "scheduleLocal".into(),
                slice: "local".into(),
                affinity: ExecutionAffinity::Pool,
                sync_from_owner: false,
                args: vec![
                    FieldDecl {
                        name: "id".into(),
                        ty: TypeRef::String {
                            max_bytes: Some(128),
                        },
                        optional: false,
                        doc: "Notification identifier.".into(),
                    },
                    FieldDecl {
                        name: "title".into(),
                        ty: TypeRef::String {
                            max_bytes: Some(512),
                        },
                        optional: false,
                        doc: "Notification title.".into(),
                    },
                    FieldDecl {
                        name: "body".into(),
                        ty: TypeRef::String { max_bytes: Some(4096) },
                        optional: true,
                        doc: "Text below the title.".into(),
                    },
                    FieldDecl {
                        name: "requestPermission".into(),
                        ty: TypeRef::Bool,
                        optional: true,
                        doc: "Ask for permission from a foreground user action on web and Apple.".into(),
                    },
                ],
                result: TypeRef::Unit,
                errors: vec![
                    "InvalidTrigger".into(),
                    "InvalidChannel".into(),
                    "PermissionDenied".into(),
                    "Unavailable".into(),
                ],
                resources: vec![],
                coordinators: vec!["user-notification-center".into()],
                contention: ContentionPolicy::Queue,
                retain_lease_across_callbacks: false,
                callbacks: vec![],
                durable: None,
                grants: vec![GrantSpec::Capability {
                    name: "notifications.deliver".into(),
                }],
                requires_user_activation: false,
                requires_foreground: false,
                doc: "Schedule a local notification.".into(),
            },
            OperationDecl {
                name: "subscribePush".into(),
                slice: "push".into(),
                affinity: ExecutionAffinity::Pool,
                sync_from_owner: false,
                args: vec![],
                result: TypeRef::Named {
                    name: "PushSubscription".into(),
                },
                errors: vec!["InvalidVapidKey".into(), "PermissionDenied".into(), "Unavailable".into()],
                resources: vec![ResourceKey::new(PACKAGE_ID, "push-registration")],
                coordinators: vec!["user-notification-center".into()],
                contention: ContentionPolicy::Queue,
                retain_lease_across_callbacks: false,
                callbacks: vec![],
                durable: None,
                grants: vec![GrantSpec::Capability {
                    name: "notifications.push".into(),
                }],
                requires_user_activation: false,
                requires_foreground: false,
                doc: "Register for APNs, FCM, or Web Push delivery.".into(),
            },
            OperationDecl {
                name: "unsubscribePush".into(),
                slice: "push".into(),
                affinity: ExecutionAffinity::Pool,
                sync_from_owner: false,
                args: vec![],
                result: TypeRef::Unit,
                errors: vec!["NotSubscribed".into(), "Unavailable".into()],
                resources: vec![ResourceKey::new(PACKAGE_ID, "push-registration")],
                coordinators: vec!["user-notification-center".into()],
                contention: ContentionPolicy::Queue,
                retain_lease_across_callbacks: false,
                callbacks: vec![],
                durable: None,
                grants: vec![GrantSpec::Capability {
                    name: "notifications.push".into(),
                }],
                requires_user_activation: false,
                requires_foreground: false,
                doc: "Unregister from remote push delivery.".into(),
            },
        ],
        published_values: vec![],
        streams: vec![
            StreamDecl {
                name: local::PUSH_EVENTS.into(),
                slice: "events".into(),
                item: TypeRef::Named { name: "PushEvent".into() },
                contract: StreamContract::Lossless { capacity: 128 },
                grants: vec![GrantSpec::Capability { name: "notifications.push".into() }],
                doc: "Visible push receipts and clicks on the web.".into(),
            },
            StreamDecl {
                name: "actions".into(),
                slice: "local".into(),
                item: TypeRef::String {
                    max_bytes: Some(4096),
                },
                contract: StreamContract::Lossless { capacity: 128 },
                grants: vec![GrantSpec::Capability {
                    name: "notifications.deliver".into(),
                }],
                doc: "Unified tap and action stream for local and remote notifications.".into(),
            },
            StreamDecl {
                name: "silentPush".into(),
                slice: "push".into(),
                item: TypeRef::String {
                    max_bytes: Some(4096),
                },
                contract: StreamContract::Lossless { capacity: 128 },
                grants: vec![GrantSpec::Capability {
                    name: "notifications.push".into(),
                }],
                doc: "Headless silent/data remote push wake stream.".into(),
            },
        ],
        views: vec![],
        activation_roots: vec![],
    }
}

#[derive(Clone, Default)]
pub struct NotificationsReducer;

impl L1Reducer for NotificationsReducer {
    fn initial_state(&self) -> ReducerState {
        ReducerState {
            session: json!({ "subscribed": false }),
            durable: json!({ "scheduled": [] }),
        }
    }

    fn step(
        &self,
        state: &ReducerState,
        input: &ReducerInput,
        _env: &StepEnv,
    ) -> (ReducerState, Vec<ReducerEffect>) {
        let mut next = state.clone();
        match input {
            ReducerInput::Call {
                request_id,
                operation,
                args,
            } if operation == "scheduleLocal" => {
                if let Some(arr) = next.durable["scheduled"].as_array_mut() {
                    if let Some(id) = args.get("id") {
                        arr.push(id.clone());
                    }
                }
                (
                    next,
                    vec![ReducerEffect::Reply {
                        request_id: *request_id,
                        result: Ok(Json::Null),
                    }],
                )
            }
            ReducerInput::Call {
                request_id,
                operation,
                ..
            } if operation == "subscribePush" => {
                next.session["subscribed"] = json!(true);
                (
                    next,
                    vec![ReducerEffect::Reply {
                        request_id: *request_id,
                        result: Ok(json!({
                            "token": "double-push-token",
                            "apnsEnvironment": "sandbox",
                        })),
                    }],
                )
            }
            ReducerInput::Call {
                request_id,
                operation,
                ..
            } if operation == "unsubscribePush" => {
                next.session["subscribed"] = json!(false);
                (
                    next,
                    vec![ReducerEffect::Reply {
                        request_id: *request_id,
                        result: Ok(Json::Null),
                    }],
                )
            }
            // The stimulus carries a typed action event; the emitted item is derived through
            // the same `action_stream_item` encoding the native host uses.
            ReducerInput::Stimulus { kind, payload } if kind == "actions" => {
                match serde_json::from_value::<NotificationActionEvent>(payload.clone()) {
                    Ok(event) => (
                        next,
                        vec![ReducerEffect::EmitStream {
                            stream_name: "actions".into(),
                            item: action_stream_item(&event),
                        }],
                    ),
                    Err(_) => (next, vec![]),
                }
            }
            _ => (next, vec![]),
        }
    }
}
