use super::*;
use acacia_scripting_core::ScriptTypeMap;
use acacia_scripting_core::script_host::{CallbackMask, ScriptTypeId};

use super::response::{
    MANAGED_PLAY_RESPONSE_RECORD_SIZE, PendingScriptAttachKey, PendingScriptOmission, classify_pending_script_omission,
    validate_managed_play_response_records, validate_managed_play_response_shape,
};

mod batch;
mod omissions;
mod ordering;

#[test]
fn managed_play_response_shape_rejects_noncanonical_lengths() {
    let error = validate_managed_play_response_shape(1, 31, 1).expect_err("partial records must be rejected");
    assert!(error.contains("noncanonical response length 31"));

    let error = validate_managed_play_response_shape(1, 33, 1).expect_err("trailing response bytes must be rejected");
    assert!(error.contains("noncanonical response length 33"));
}

#[test]
fn managed_play_response_shape_accepts_a_structurally_empty_batch() {
    assert_eq!(
        validate_managed_play_response_shape(0, 0, 3).expect("an empty response is structurally canonical"),
        0
    );

    let error =
        validate_managed_play_response_shape(0, 32, 1).expect_err("records without a created count must be rejected");
    assert!(error.contains("does not match response record count 1"));

    let error =
        validate_managed_play_response_shape(1, 0, 1).expect_err("a created count without records must be rejected");
    assert!(error.contains("does not match response record count 0"));

    let error = validate_managed_play_response_shape(-1, 0, 1).expect_err("a negative created count must be rejected");
    assert!(error.contains("negative created count -1"));

    let error =
        validate_managed_play_response_shape(0, -32, 1).expect_err("a negative response length must be rejected");
    assert!(error.contains("negative response length -32"));
}

#[test]
fn managed_play_response_shape_rejects_count_mismatches() {
    let error = validate_managed_play_response_shape(2, 32, 2).expect_err("created count must equal record count");
    assert!(error.contains("does not match response record count 1"));

    let error = validate_managed_play_response_shape(2, 64, 1).expect_err("responses cannot exceed requests");
    assert!(error.contains("returned 2 instances for 1 requests"));
}

#[test]
fn response_omissions_are_classified_against_exact_registry_identity() {
    let registered_name = "Game.Registered";
    let registered_type_id = script_type_id_from_name(registered_name);
    let missing = PendingScriptAttachKey {
        entity_bits: 0x1000_0002a,
        type_id: script_type_id_from_name("Game.Missing"),
        script_name: "Game.Missing".to_owned(),
    };
    let registered = PendingScriptAttachKey {
        entity_bits: 0x1000_0002b,
        type_id: registered_type_id,
        script_name: registered_name.to_owned(),
    };
    let collision = PendingScriptAttachKey {
        entity_bits: 0x1000_0002c,
        type_id: registered_type_id,
        script_name: "Game.HashCollision".to_owned(),
    };
    let mut script_types = ScriptTypeMap::new();
    script_types.register(
        ScriptTypeId::from_raw_unchecked(registered_type_id),
        registered_name.to_owned(),
        0x889b_f4eb_3dbf_c7f3,
        CallbackMask::NONE,
    );

    assert_eq!(
        classify_pending_script_omission(&missing, &script_types),
        PendingScriptOmission::MissingFactory
    );
    assert_eq!(
        classify_pending_script_omission(&registered, &script_types),
        PendingScriptOmission::RegisteredFactory
    );
    assert_eq!(
        classify_pending_script_omission(&collision, &script_types),
        PendingScriptOmission::RegistryIdentityMismatch {
            registered_name: registered_name.to_owned(),
        }
    );
}

#[test]
fn managed_play_response_records_reject_mask_and_reserved_byte_changes() {
    let script_name = "Game.Script";
    let type_id = script_type_id_from_name(script_name);
    let entity_bits: u64 = 0x1000_0002a;
    let callback_mask = CallbackMask(CallbackMask::CB_AWAKE | CallbackMask::CB_UPDATE);
    let mut script_types = ScriptTypeMap::new();
    script_types.register(
        ScriptTypeId::from_raw_unchecked(type_id),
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
    response[24..28].copy_from_slice(&callback_mask.0.to_le_bytes());

    validate_managed_play_response_records(&response, &requested, &script_types).expect("canonical response record");

    response[24..28].copy_from_slice(&(callback_mask.0 ^ CallbackMask::CB_START).to_le_bytes());
    let error = validate_managed_play_response_records(&response, &requested, &script_types)
        .expect_err("callback mask changes must reject the full response");
    assert!(error.contains("returned callback mask"));

    response[24..28].copy_from_slice(&(callback_mask.0 | 1 << 31).to_le_bytes());
    let error = validate_managed_play_response_records(&response, &requested, &script_types)
        .expect_err("a high mask bit is part of the mask");
    assert!(error.contains("returned callback mask"));

    response[24..28].copy_from_slice(&callback_mask.0.to_le_bytes());
    response[31] = 1;
    let error = validate_managed_play_response_records(&response, &requested, &script_types)
        .expect_err("reserved bytes must remain zero");
    assert!(error.contains("nonzero reserved bytes"));

    let mismatched_request = [PendingScriptAttachKey {
        entity_bits,
        type_id,
        script_name: "Game.HashCollision".to_owned(),
    }];
    response[31] = 0;
    let error = validate_managed_play_response_records(&response, &mismatched_request, &script_types)
        .expect_err("a type-id match must not hide a different registered name");
    assert!(error.contains("registry maps type"));
    assert!(error.contains("not Game.HashCollision"));
}

#[test]
fn managed_play_response_records_reject_zero_and_duplicate_handles() {
    let script_name = "Game.Script";
    let type_id = script_type_id_from_name(script_name);
    let first_entity = 0x1000_0002a;
    let second_entity = 0x1000_0002b;
    let mut script_types = ScriptTypeMap::new();
    script_types.register(
        ScriptTypeId::from_raw_unchecked(type_id),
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
        .as_chunks_mut::<MANAGED_PLAY_RESPONSE_RECORD_SIZE>()
        .0
        .iter_mut()
        .zip([first_entity, second_entity])
    {
        chunk[0..8].copy_from_slice(&entity_bits.to_le_bytes());
        chunk[8..16].copy_from_slice(&type_id.to_le_bytes());
    }

    let error = validate_managed_play_response_records(&response, &requested, &script_types)
        .expect_err("zero handles must reject the full response");
    assert!(error.contains("zero GC handle"));

    for chunk in response.as_chunks_mut::<MANAGED_PLAY_RESPONSE_RECORD_SIZE>().0 {
        chunk[16..24].copy_from_slice(&41u64.to_le_bytes());
    }
    let error = validate_managed_play_response_records(&response, &requested, &script_types)
        .expect_err("duplicate handles must reject the full response");
    assert!(error.contains("duplicate GC handle 0x29"));
}
