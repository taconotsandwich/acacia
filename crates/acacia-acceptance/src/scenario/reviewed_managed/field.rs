use super::artifact::{
    FieldIdentityArtifact, ManagedNegativeControlArtifact, ManagedWorkerArtifact, ManagedWorkerResult,
};

const FIELD_SCRIPT_NAME: &str = "AcaciaAcceptance.ManagedRuntime.FieldBoundaryProbe";
const EXPECTED_SCRIPT_TYPE_ID: u64 = 0xff9c_537a_cb73_adec;
const EXPECTED_LAYOUT_FINGERPRINT: u64 = 0xcd4a_516f_8e52_1c96;
const EXPECTED_BLOB_SIZE: u32 = 8;
const EXPECTED_BLOB_ALIGNMENT: u32 = 4;
const EXPECTED_FIXED_FIELDS: &str = "Health(type-tag=1, offset=0), Speed(type-tag=0, offset=4)";
const EXPECTED_DYNAMIC_FIELDS: &str = "Label(type-tag=13, dynamic-kind=0, element-tag=0, key-tag=0)";
const EXPECTED_HEALTH: i32 = 137;
const EXPECTED_SPEED_BITS: u32 = 0x4020_0000;
const EXPECTED_LABEL: &str = "reviewed-field";

pub(in crate::scenario) struct ManagedFieldObservation {
    script_type_name: String,
    script_type_id: u64,
    layout_fingerprint: u64,
    blob_size: u32,
    blob_alignment: u32,
    fixed_fields: Vec<FieldIdentityArtifact>,
    dynamic_fields: Vec<FieldIdentityArtifact>,
    managed_health: i32,
    managed_speed_bits: u32,
    managed_label: String,
    native_health: i32,
    native_speed_bits: u32,
    native_label: String,
    negative_controls: Vec<ManagedNegativeControlArtifact>,
}

pub(in crate::scenario) fn observe(artifact: &ManagedWorkerArtifact) -> Result<ManagedFieldObservation, String> {
    let ManagedWorkerResult::FieldBoundary {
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
    } = &artifact.result
    else {
        return Err("managed field worker returned another result kind".to_owned());
    };
    Ok(ManagedFieldObservation {
        script_type_name: script_type_name.clone(),
        script_type_id: *script_type_id,
        layout_fingerprint: *layout_fingerprint,
        blob_size: *blob_size,
        blob_alignment: *blob_alignment,
        fixed_fields: fixed_fields.clone(),
        dynamic_fields: dynamic_fields.clone(),
        managed_health: *managed_health,
        managed_speed_bits: *managed_speed_bits,
        managed_label: managed_label.clone(),
        native_health: *native_health,
        native_speed_bits: *native_speed_bits,
        native_label: native_label.clone(),
        negative_controls: negative_controls.clone(),
    })
}

pub(in crate::scenario) fn verify_projection(observation: &ManagedFieldObservation) -> Result<(), String> {
    if observation.script_type_name != FIELD_SCRIPT_NAME {
        return Err(format!(
            "script type name `{}` is not `{FIELD_SCRIPT_NAME}`",
            observation.script_type_name
        ));
    }
    if observation.script_type_id != EXPECTED_SCRIPT_TYPE_ID {
        return Err(format!(
            "script type ID {:#018x} is not {EXPECTED_SCRIPT_TYPE_ID:#018x}",
            observation.script_type_id
        ));
    }
    if observation.layout_fingerprint != EXPECTED_LAYOUT_FINGERPRINT {
        return Err(format!(
            "layout fingerprint {:#018x} is not {EXPECTED_LAYOUT_FINGERPRINT:#018x}",
            observation.layout_fingerprint
        ));
    }
    if observation.blob_size != EXPECTED_BLOB_SIZE || observation.blob_alignment != EXPECTED_BLOB_ALIGNMENT {
        return Err(format!(
            "blob layout size={} align={} does not match size={EXPECTED_BLOB_SIZE} align={EXPECTED_BLOB_ALIGNMENT}",
            observation.blob_size, observation.blob_alignment
        ));
    }
    let fixed = fixed_field_text(&observation.fixed_fields);
    if fixed != EXPECTED_FIXED_FIELDS {
        return Err(format!("fixed fields `{fixed}` do not match `{EXPECTED_FIXED_FIELDS}`"));
    }
    let dynamic = dynamic_field_text(&observation.dynamic_fields);
    if dynamic != EXPECTED_DYNAMIC_FIELDS {
        return Err(format!(
            "dynamic fields `{dynamic}` do not match `{EXPECTED_DYNAMIC_FIELDS}`"
        ));
    }
    if observation.managed_health != EXPECTED_HEALTH || observation.native_health != EXPECTED_HEALTH {
        return Err(format!(
            "health values managed={} native={} do not match {EXPECTED_HEALTH}",
            observation.managed_health, observation.native_health
        ));
    }
    if observation.managed_speed_bits != EXPECTED_SPEED_BITS || observation.native_speed_bits != EXPECTED_SPEED_BITS {
        return Err(format!(
            "speed bit values managed={:#010x} native={:#010x} do not match {EXPECTED_SPEED_BITS:#010x}",
            observation.managed_speed_bits, observation.native_speed_bits
        ));
    }
    if observation.managed_label != EXPECTED_LABEL || observation.native_label != EXPECTED_LABEL {
        return Err(format!(
            "label values managed=`{}` native=`{}` do not match `{EXPECTED_LABEL}`",
            observation.managed_label, observation.native_label
        ));
    }
    Ok(())
}

pub(in crate::scenario) fn verify_rejection_controls(observation: &ManagedFieldObservation) -> Result<(), String> {
    if controls_match(&observation.negative_controls) {
        Ok(())
    } else {
        Err(format!(
            "managed field negative controls mismatch: {:?}",
            observation.negative_controls
        ))
    }
}

fn fixed_field_text(fields: &[FieldIdentityArtifact]) -> String {
    fields
        .iter()
        .map(|field| {
            format!(
                "{}(type-tag={}, offset={})",
                field.name,
                field.type_tag,
                optional_u32(field.offset)
            )
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn dynamic_field_text(fields: &[FieldIdentityArtifact]) -> String {
    fields
        .iter()
        .map(|field| {
            format!(
                "{}(type-tag={}, dynamic-kind={}, element-tag={}, key-tag={})",
                field.name,
                field.type_tag,
                optional_u8(field.dynamic_kind),
                optional_u8(field.element_tag),
                optional_u8(field.key_tag)
            )
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn optional_u32(value: Option<u32>) -> String {
    value.map_or_else(|| "none".to_owned(), |value| value.to_string())
}

fn optional_u8(value: Option<u8>) -> String {
    value.map_or_else(|| "none".to_owned(), |value| value.to_string())
}

fn controls_match(controls: &[ManagedNegativeControlArtifact]) -> bool {
    if controls.len() != 3
        || controls
            .iter()
            .any(|control| control.state_before != control.state_after)
    {
        return false;
    }
    let wrong_layout = &controls[0];
    let swapped = &controls[1];
    let missing = &controls[2];
    wrong_layout.control_id == "wrong-layout-fingerprint"
        && wrong_layout.error_class == "registration-commit-quarantined"
        && wrong_layout.error_message.contains(FIELD_SCRIPT_NAME)
        && wrong_layout.error_message.contains("uses layout fingerprint")
        && wrong_layout.error_message.contains("0xcd4a516f8e521c97")
        && wrong_layout.error_message.contains("0xcd4a516f8e521c96")
        && swapped.control_id == "swapped-field-identities"
        && swapped.error_class == "registration-commit-quarantined"
        && swapped.error_message.contains(FIELD_SCRIPT_NAME)
        && swapped.error_message.contains("0x6212d74c076fad9c")
        && swapped.error_message.contains("0xcd4a516f8e521c96")
        && missing.control_id == "missing-required-export"
        && missing.error_class == "function-not-found"
        && missing
            .error_message
            .contains("Acacia.Engine.GeneratedRuntimeBootstrap")
        && missing.error_message.contains("InitializeForAcaciaHost")
}
