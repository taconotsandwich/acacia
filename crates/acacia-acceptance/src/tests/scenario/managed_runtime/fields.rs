use acacia_scripting_core::{field_tlv::AuthoredValue, script_host::ScriptTypeId};

use super::{
    field_controls::run_negative_controls,
    runtime::{FIELD_SCRIPT_NAME, FIELD_SCRIPT_TYPE_ID, ManagedRuntimeHarness},
    worker::ManagedWorkerScenario,
};
use crate::scenario::reviewed_managed::{
    FieldIdentityArtifact, ManagedNegativeControlArtifact, ManagedWorkerArtifact,
    ManagedWorkerCase, ManagedWorkerResult, publish_worker_result, worker_paths,
};

pub(super) const AUTHORED_HEALTH: i32 = 137;
pub(super) const AUTHORED_LABEL: &str = "reviewed-field";
pub(super) const AUTHORED_SPEED: f32 = 2.5;
pub(super) const FIELD_LAYOUT_FINGERPRINT: u64 = 0xcd4a_516f_8e52_1c96;
pub(super) const SWAPPED_FIELD_FINGERPRINT: u64 = 0x6212_d74c_076f_ad9c;
pub(super) const WRONG_FIELD_FINGERPRINT: u64 = 0xcd4a_516f_8e52_1c97;

#[test]
fn real_managed_fields_match_native_storage_and_reject_invalid_boundaries() {
    let mut scenario = ManagedWorkerScenario::new();
    let outcome = scenario.run(ManagedWorkerCase::FieldBoundary);
    scenario.finish();
    let artifact = outcome.expect("real managed field-boundary child must succeed");

    assert_eq!(artifact.teardown.detached_scripts, 1);
    match artifact.result {
        ManagedWorkerResult::FieldBoundary {
            script_type_name,
            script_type_id,
            layout_fingerprint,
            blob_size,
            blob_alignment,
            fixed_fields,
            dynamic_fields,
            managed_health,
            managed_speed_bits,
            managed_label,
            native_health,
            native_speed_bits,
            native_label,
            negative_controls,
        } => {
            assert_eq!(script_type_name, FIELD_SCRIPT_NAME);
            assert_eq!(script_type_id, FIELD_SCRIPT_TYPE_ID);
            assert_eq!(layout_fingerprint, FIELD_LAYOUT_FINGERPRINT);
            assert_eq!(blob_size, 8);
            assert_eq!(blob_alignment, 4);
            assert_eq!(
                fixed_fields,
                [fixed_field("Health", 1, 0), fixed_field("Speed", 0, 4),]
            );
            assert_eq!(
                dynamic_fields,
                [FieldIdentityArtifact {
                    name: "Label".to_owned(),
                    type_tag: 13,
                    offset: None,
                    dynamic_kind: Some(0),
                    element_tag: Some(0),
                    key_tag: Some(0),
                }]
            );
            assert_eq!(managed_health, AUTHORED_HEALTH);
            assert_eq!(native_health, AUTHORED_HEALTH);
            assert_eq!(managed_speed_bits, AUTHORED_SPEED.to_bits());
            assert_eq!(native_speed_bits, AUTHORED_SPEED.to_bits());
            assert_eq!(managed_label, AUTHORED_LABEL);
            assert_eq!(native_label, AUTHORED_LABEL);
            assert_negative_controls(negative_controls);
        }
        other => panic!("field worker returned the wrong result: {other:?}"),
    }
}

fn fixed_field(name: &str, type_tag: u8, offset: u32) -> FieldIdentityArtifact {
    FieldIdentityArtifact {
        name: name.to_owned(),
        type_tag,
        offset: Some(offset),
        dynamic_kind: None,
        element_tag: None,
        key_tag: None,
    }
}

fn assert_negative_controls(controls: Vec<ManagedNegativeControlArtifact>) {
    assert_eq!(
        controls
            .iter()
            .map(|control| control.control_id.as_str())
            .collect::<Vec<_>>(),
        [
            "wrong-layout-fingerprint",
            "swapped-field-identities",
            "missing-required-export",
        ]
    );
    for control in &controls {
        assert_eq!(
            control.state_before, control.state_after,
            "{} changed managed native state it had to preserve",
            control.control_id
        );
        assert!(!control.error_message.is_empty());
    }
    assert_eq!(controls[0].error_class, "registration-commit-quarantined");
    assert!(controls[0].error_message.contains(FIELD_SCRIPT_NAME));
    assert!(
        controls[0]
            .error_message
            .contains("uses layout fingerprint")
    );
    assert!(controls[0].error_message.contains("0xcd4a516f8e521c97"));
    assert!(controls[0].error_message.contains("0xcd4a516f8e521c96"));
    assert_eq!(controls[1].error_class, "registration-commit-quarantined");
    assert!(controls[1].error_message.contains(FIELD_SCRIPT_NAME));
    assert!(controls[1].error_message.contains("0x6212d74c076fad9c"));
    assert!(controls[1].error_message.contains("0xcd4a516f8e521c96"));
    assert_eq!(controls[2].error_class, "function-not-found");
    assert!(
        controls[2]
            .error_message
            .contains("Acacia.Engine.GeneratedRuntimeBootstrap")
    );
    assert!(
        controls[2]
            .error_message
            .contains("InitializeForAcaciaHost")
    );
}

#[test]
#[ignore = "isolated managed field worker; invoke only through its parent scenario"]
fn managed_field_boundary_worker() {
    let (root, result_path, clock) = worker_paths();
    let mut harness = ManagedRuntimeHarness::open(&root, clock);
    let authored = [
        (
            "Health".to_owned(),
            AuthoredValue::Integer(i64::from(AUTHORED_HEALTH)),
        ),
        (
            "Speed".to_owned(),
            AuthoredValue::Float(f64::from(AUTHORED_SPEED)),
        ),
        (
            "Label".to_owned(),
            AuthoredValue::Str(AUTHORED_LABEL.to_owned()),
        ),
    ];
    let entity = harness.stage_script(FIELD_SCRIPT_NAME, &authored);
    harness.setup();
    let type_id = harness.type_id(FIELD_SCRIPT_NAME, FIELD_SCRIPT_TYPE_ID);
    assert!(
        harness
            .app
            .world
            .get_component::<acacia_scripting_core::PendingScriptFields>(entity)
            .is_none(),
        "production setup must consume pending authored fields"
    );

    let (managed_health, managed_speed_bits, managed_label) =
        decode_managed_field_observation(&harness.evidence_bytes());
    let (native_health, native_speed_bits, native_label) =
        native_field_projection(&harness, entity, type_id);
    let (layout_fingerprint, blob_size, blob_alignment, fixed_fields, dynamic_fields) =
        field_identity_projection(&harness, type_id);
    let negative_controls = run_negative_controls(&mut harness, entity, type_id);

    let producer = harness.producer();
    let result = ManagedWorkerResult::FieldBoundary {
        script_type_name: FIELD_SCRIPT_NAME.to_owned(),
        script_type_id: type_id.0,
        layout_fingerprint,
        blob_size,
        blob_alignment,
        fixed_fields,
        dynamic_fields,
        managed_health,
        managed_speed_bits,
        managed_label,
        native_health,
        native_speed_bits,
        native_label,
        negative_controls,
    };
    let teardown = harness.finish(1);
    let artifact = ManagedWorkerArtifact::new(
        ManagedWorkerCase::FieldBoundary,
        clock,
        producer,
        result,
        teardown,
    );
    publish_worker_result(&result_path, &artifact);
}

fn decode_managed_field_observation(bytes: &[u8]) -> (i32, u32, String) {
    assert!(bytes.len() >= 16, "managed field observation is truncated");
    assert_eq!(
        u32::from_le_bytes(bytes[0..4].try_into().expect("field evidence magic")),
        0x4143_4631
    );
    let health = i32::from_le_bytes(bytes[4..8].try_into().expect("managed Health bytes"));
    let speed_bits = u32::from_le_bytes(bytes[8..12].try_into().expect("managed Speed bytes"));
    let label_length = i32::from_le_bytes(bytes[12..16].try_into().expect("managed Label length"));
    assert!(label_length >= 0);
    let label_length = label_length as usize;
    assert_eq!(bytes.len(), 16 + label_length);
    let label =
        String::from_utf8(bytes[16..].to_vec()).expect("managed Label observation must be UTF-8");
    (health, speed_bits, label)
}

fn native_field_projection(
    harness: &ManagedRuntimeHarness,
    entity: acacia_core::Entity,
    type_id: ScriptTypeId,
) -> (i32, u32, String) {
    let store = harness
        .app
        .world
        .resource::<acacia_scripting_core::ManagedScriptStore>();
    let entry = store
        .get(entity, type_id)
        .expect("attached managed field storage");
    let fixed = entry.fixed_fields();
    assert_eq!(fixed.len(), 8);
    let health = i32::from_le_bytes(fixed[0..4].try_into().expect("native Health bytes"));
    let speed_bits = u32::from_le_bytes(fixed[4..8].try_into().expect("native Speed bytes"));
    let label = store
        .dynamic_fields(entity)
        .and_then(|fields| fields.get(type_id.0, "Label"))
        .map(|value| decode_dynamic_string(&value.bytes))
        .expect("native Label storage");
    (health, speed_bits, label)
}

fn decode_dynamic_string(bytes: &[u8]) -> String {
    assert!(bytes.len() >= 4);
    let length = i32::from_le_bytes(bytes[0..4].try_into().expect("Label length"));
    assert!(length >= 0);
    let length = length as usize;
    assert_eq!(bytes.len(), 4 + length);
    String::from_utf8(bytes[4..].to_vec()).expect("native Label must be UTF-8")
}

fn field_identity_projection(
    harness: &ManagedRuntimeHarness,
    type_id: ScriptTypeId,
) -> (
    u64,
    u32,
    u32,
    Vec<FieldIdentityArtifact>,
    Vec<FieldIdentityArtifact>,
) {
    let field_map = harness
        .app
        .world
        .resource::<acacia_scripting_core::field_map::FieldMapResource>();
    let entry = field_map
        .get_by_id(type_id.0)
        .expect("field boundary metadata");
    let fixed = entry
        .fields
        .iter()
        .map(|field| FieldIdentityArtifact {
            name: field.name.clone(),
            type_tag: field.type_tag,
            offset: Some(u32::from(field.ecs_offset)),
            dynamic_kind: None,
            element_tag: None,
            key_tag: None,
        })
        .collect();
    let dynamic = entry
        .dynamic_fields
        .iter()
        .map(|field| FieldIdentityArtifact {
            name: field.name.clone(),
            type_tag: field.value_tag,
            offset: None,
            dynamic_kind: Some(field.kind as u8),
            element_tag: Some(field.element_tag),
            key_tag: Some(field.key_tag),
        })
        .collect();
    (
        entry.layout_fingerprint,
        entry.blob_size,
        entry.blob_alignment,
        fixed,
        dynamic,
    )
}
