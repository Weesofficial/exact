//! W1 seeded Format-7 OTA table-contract admission tests (`LLP 1248` D4):
//! A signed update requiring an unadmitted Format-7 optional table or a
//! mismatched optional-table digest is refused before activation while the
//! prior embedded release remains bootable.

#[allow(dead_code)]
mod common;

use common::*;
use exact_delivery::*;
use std::collections::BTreeMap;

fn base_contract() -> PlanFormatContract {
    PlanFormatContract {
        format_version: 7,
        core_digest: "cf44cdafa0fba0b1".into(),
        admitted_tables_mask: format!("{:032x}", (1u128 << 47) - 1),
        optional_table_digests: BTreeMap::from([("list_maxima".into(), "1111111111111111".into())]),
    }
}

#[test]
fn seeded_format7_unadmitted_table_and_digest_mismatch_refuse_before_activation() {
    let mut fixture = Fixture::new();
    fixture.envelope.plan_format = 7;
    fixture.envelope.plan_format_contract = Some(base_contract());

    let mut store = fixture.open();
    assert_eq!(store.select_launch().unwrap(), ActiveRelease::Embedded);

    // 1. Compatible Format-7 update (uses only admitted tables with matching optional digest) succeeds.
    let mut ok_manifest = fixture.manifest(&[("plan", b"format7-ok")]);
    ok_manifest.plan_requirements = Some(PlanTableRequirements {
        format_version: 7,
        core_digest: "cf44cdafa0fba0b1".into(),
        required_tables_mask: format!("{:032x}", (1u128 << 47) - 1),
        optional_table_digests: BTreeMap::from([("list_maxima".into(), "1111111111111111".into())]),
    });
    let signed_ok = fixture.signed(1, &ok_manifest);
    let ok_id = store.stage_update(signed_ok.input(), SCHEMA).unwrap();
    store
        .stage_blob(ok_id, blob(b"format7-ok").sha256, &b"format7-ok"[..])
        .unwrap();
    store.activate_at(ok_id, SCHEMA, || Some(NOW)).unwrap();
    assert_eq!(store.select_launch().unwrap(), ActiveRelease::Staged(ok_id));
    let before = fixture.record();

    // 2. Seed A: signed update requires an unadmitted optional table (bit 54 = component_def_frames).
    let mut bad_table = fixture.manifest(&[("plan", b"format7-frames")]);
    bad_table.plan_requirements = Some(PlanTableRequirements {
        format_version: 7,
        core_digest: "cf44cdafa0fba0b1".into(),
        required_tables_mask: format!("{:032x}", (1u128 << 54) | 1u128),
        optional_table_digests: BTreeMap::from([(
            "component_def_frames".into(),
            "2222222222222222".into(),
        )]),
    });
    let err = store
        .stage_update(fixture.signed(2, &bad_table).input(), SCHEMA)
        .unwrap_err();
    assert!(
        matches!(err, Error::Envelope(ref msg) if msg.contains("unadmitted Format-7 table id 54")),
        "expected unadmitted table refusal, got {err}"
    );
    assert_eq!(store.select_launch().unwrap(), ActiveRelease::Staged(ok_id));
    assert_only_targets_floor_changed(&before, &fixture.record(), 2);
    let after_seq2 = fixture.record();

    // 3. Seed B: signed update carries a mismatched optional table digest for list_maxima.
    let mut bad_digest = fixture.manifest(&[("plan", b"format7-bad-digest")]);
    bad_digest.plan_requirements = Some(PlanTableRequirements {
        format_version: 7,
        core_digest: "cf44cdafa0fba0b1".into(),
        required_tables_mask: format!("{:032x}", 1u128 << 46),
        optional_table_digests: BTreeMap::from([("list_maxima".into(), "deadbeefdeadbeef".into())]),
    });
    let err = store
        .stage_update(fixture.signed(3, &bad_digest).input(), SCHEMA)
        .unwrap_err();
    assert!(
        matches!(err, Error::Envelope(ref msg) if msg.contains("optional table list_maxima digest mismatch")),
        "expected optional table digest mismatch refusal, got {err}"
    );
    // Prior release stays active and bootable (only targets floor advanced).
    assert_eq!(store.select_launch().unwrap(), ActiveRelease::Staged(ok_id));
    assert_only_targets_floor_changed(&after_seq2, &fixture.record(), 3);
    let after_seq3 = fixture.record();

    // The same tables with a roster that lacks the day unit and weekday styles.
    let requirements = ok_manifest.plan_requirements.as_mut().unwrap();
    requirements.core_digest = "1623085673a6e018".into();
    let err = store
        .stage_update(fixture.signed(4, &ok_manifest).input(), SCHEMA)
        .unwrap_err();
    assert!(
        matches!(err, Error::Envelope(ref msg) if msg.contains("plan core digest")),
        "expected a core digest mismatch, got {err}"
    );
    assert_eq!(store.select_launch().unwrap(), ActiveRelease::Staged(ok_id));
    assert_only_targets_floor_changed(&after_seq3, &fixture.record(), 4);
    let _boot = boot(&mut store, ok_id);
}
