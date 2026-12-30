// Explicit paths let each suite resolve sibling modules and #[path] helpers identically to standalone targets.
#[path = "actor_secrets.rs"]
mod actor_secrets;
#[path = "actor_sockets.rs"]
mod actor_sockets;
#[path = "actor_timers.rs"]
mod actor_timers;
#[path = "actor_turn.rs"]
mod actor_turn;
#[path = "bridge_hot_path_parity.rs"]
mod bridge_hot_path_parity;
#[path = "burst_and_pay_for_use.rs"]
mod burst_and_pay_for_use;
#[path = "capsec_phase_b.rs"]
mod capsec_phase_b;
#[path = "carrier_direct_bytes.rs"]
mod carrier_direct_bytes;
#[path = "carrier_http.rs"]
mod carrier_http;
#[path = "carrier_secrets.rs"]
mod carrier_secrets;
#[path = "convex_account.rs"]
mod convex_account;
#[path = "fault_locations.rs"]
mod fault_locations;
#[path = "ibc_fuzz.rs"]
mod ibc_fuzz;
#[path = "intl_datetime_parts.rs"]
mod intl_datetime_parts;
#[path = "intl_number_parts.rs"]
mod intl_number_parts;
#[path = "intl_rounding.rs"]
mod intl_rounding;
#[path = "ota_fuzz_and_profiles.rs"]
mod ota_fuzz_and_profiles;
#[path = "pair_c_and_containment.rs"]
mod pair_c_and_containment;
#[path = "sdk_matrix_15.rs"]
mod sdk_matrix_15;
#[path = "slab_wire.rs"]
mod slab_wire;
#[path = "web_events_and_bounds.rs"]
mod web_events_and_bounds;
