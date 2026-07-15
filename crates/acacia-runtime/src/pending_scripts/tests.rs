use super::*;
use acacia_scripting_core::field_map::{
    seal_script_layout_fingerprint, FieldBlobEntry, FieldMapResource,
};
use acacia_scripting_core::script_host::{CallbackMask, ScriptTypeId};
use acacia_scripting_core::{PendingScriptFields, ScriptTypeMap};

use super::response::{
    validate_managed_play_response_records, validate_managed_play_response_shape,
    PendingScriptAttachKey, MANAGED_PLAY_RESPONSE_RECORD_SIZE,
};

mod batch;
mod ordering;

#[test]
fn managed_play_response_shape_rejects_noncanonical_lengths() {
    let error = validate_managed_play_response_shape(1, 31, 1)
        .expect_err("partial records must be rejected");
    assert!(error.contains("noncanonical response length 31"));

    let error = validate_managed_play_response_shape(1, 33, 1)
        .expect_err("trailing response bytes must be rejected");
    assert!(error.contains("noncanonical response length 33"));
}

#[test]
fn managed_play_response_shape_rejects_count_mismatches() {
    let error = validate_managed_play_response_shape(2, 32, 2)
        .expect_err("created count must equal record count");
    assert!(error.contains("does not match response record count 1"));

    let error = validate_managed_play_response_shape(2, 64, 1)
        .expect_err("responses cannot exceed requests");
    assert!(error.contains("returned 2 instances for 1 requests"));
}

#[test]
fn managed_play_response_records_reject_mask_and_reserved_byte_changes() {
    let script_name = "Game.Script";
    let type_id = script_type_id_from_name(script_name);
    let entity_bits: u64 = 0x1000_0002a;
    let callback_mask = CallbackMask(CallbackMask::CB_AWAKE | CallbackMask::CB_UPDATE);
    let mut script_types = ScriptTypeMap::new();
    script_types.register(
        ScriptTypeId(type_id),
        script_name.to_string(),
        0x889b_f4eb_3dbf_c7f3,
        callback_mask,
    );
    let requested = [PendingScriptAttachKey {
        entity_bits,
        type_id,
        script_name: script_name.to_string(),
    }];
    let mut response = [0u8; MANAGED_PLAY_RESPONSE_RECORD_SIZE];
    response[0..8].copy_from_slice(&entity_bits.to_le_bytes());
    response[8..16].copy_from_slice(&type_id.to_le_bytes());
    response[16..24].copy_from_slice(&41u64.to_le_bytes());
    response[24] = callback_mask.0;

    validate_managed_play_response_records(&response, &requested, &script_types)
        .expect("canonical response record");

    response[24] ^= CallbackMask::CB_START;
    let error = validate_managed_play_response_records(&response, &requested, &script_types)
        .expect_err("callback mask changes must reject the full response");
    assert!(error.contains("returned callback mask"));

    response[24] = callback_mask.0;
    response[31] = 1;
    let error = validate_managed_play_response_records(&response, &requested, &script_types)
        .expect_err("reserved bytes must remain zero");
    assert!(error.contains("nonzero reserved bytes"));
}

#[test]
fn managed_play_response_records_reject_zero_and_duplicate_handles() {
    let script_name = "Game.Script";
    let type_id = script_type_id_from_name(script_name);
    let first_entity = 0x1000_0002a;
    let second_entity = 0x1000_0002b;
    let mut script_types = ScriptTypeMap::new();
    script_types.register(
        ScriptTypeId(type_id),
        script_name.to_string(),
        0x889b_f4eb_3dbf_c7f3,
        CallbackMask::NONE,
    );
    let requested = [
        PendingScriptAttachKey {
            entity_bits: first_entity,
            type_id,
            script_name: script_name.to_string(),
        },
        PendingScriptAttachKey {
            entity_bits: second_entity,
            type_id,
            script_name: script_name.to_string(),
        },
    ];
    let mut response = [0u8; MANAGED_PLAY_RESPONSE_RECORD_SIZE * 2];
    for (chunk, entity_bits) in response
        .chunks_exact_mut(MANAGED_PLAY_RESPONSE_RECORD_SIZE)
        .zip([first_entity, second_entity])
    {
        chunk[0..8].copy_from_slice(&entity_bits.to_le_bytes());
        chunk[8..16].copy_from_slice(&type_id.to_le_bytes());
    }

    let error = validate_managed_play_response_records(&response, &requested, &script_types)
        .expect_err("zero handles must reject the full response");
    assert!(error.contains("zero GC handle"));

    for chunk in response.chunks_exact_mut(MANAGED_PLAY_RESPONSE_RECORD_SIZE) {
        chunk[16..24].copy_from_slice(&41u64.to_le_bytes());
    }
    let error = validate_managed_play_response_records(&response, &requested, &script_types)
        .expect_err("duplicate handles must reject the full response");
    assert!(error.contains("duplicate GC handle 0x29"));
}

#[test]
fn pending_name_canonicalization_preserves_disabled_state() {
    let type_id = script_type_id_from_name("Game.DisabledScript");
    let entry = seal_script_layout_fingerprint(FieldBlobEntry {
        network_schema_id: 0,
        type_id,
        layout_fingerprint: 0,
        type_aliases: vec![],
        blob_size: 0,
        blob_alignment: 1,
        fields: vec![],
        dynamic_fields: vec![],
        default_blob: vec![],
        dynamic_defaults: vec![],
    })
    .unwrap();
    let mut field_map = FieldMapResource::from_entries(vec![entry]);
    field_map.register_name("Game.DisabledScript".to_string(), type_id);
    let mut pending = PendingScriptFields::default();
    pending.insert_authored_with_enabled(
        "Game.DisabledScript".to_string(),
        b"Speed = 1.0\n".to_vec(),
        false,
    );

    let (normalized, collisions) = canonicalize_pending_script_component(&pending, &field_map, 41);

    assert!(collisions.is_empty());
    assert_eq!(normalized.is_enabled("Game.DisabledScript"), Some(false));
}
