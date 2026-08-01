use super::artifact::{
    FieldIdentityArtifact, ManagedNegativeControlArtifact, ManagedWorkerArtifact,
    ManagedWorkerResult,
};
use crate::{ObservationUnit, ObservationValue};

const FIELD_SCRIPT_NAME: &str = "AcaciaAcceptance.ManagedRuntime.FieldBoundaryProbe";
const REJECTION_TRACE: &str = "wrong-layout-fingerprint=>registration-commit-quarantined with the healthy subset registered; swapped-field-identities=>registration-commit-quarantined with the healthy subset registered; missing-required-export=>function-not-found before native mutation";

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

pub(in crate::scenario) fn observe(
    artifact: &ManagedWorkerArtifact,
) -> Result<ManagedFieldObservation, String> {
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

pub(in crate::scenario) fn observations(
    observation: &ManagedFieldObservation,
) -> Vec<(&'static str, ObservationUnit, ObservationValue)> {
    vec![
        text("script.type-name", observation.script_type_name.clone()),
        text(
            "script.type-id",
            format!("0x{:016x}", observation.script_type_id),
        ),
        text(
            "layout.fingerprint",
            format!("0x{:016x}", observation.layout_fingerprint),
        ),
        (
            "layout.blob-size",
            ObservationUnit::Bytes,
            ObservationValue::U64(u64::from(observation.blob_size)),
        ),
        (
            "layout.blob-alignment",
            ObservationUnit::Bytes,
            ObservationValue::U64(u64::from(observation.blob_alignment)),
        ),
        text(
            "layout.fixed-fields",
            fixed_field_text(&observation.fixed_fields),
        ),
        text(
            "layout.dynamic-fields",
            dynamic_field_text(&observation.dynamic_fields),
        ),
        (
            "values.managed-health",
            ObservationUnit::Unitless,
            ObservationValue::I64(i64::from(observation.managed_health)),
        ),
        (
            "values.native-health",
            ObservationUnit::Unitless,
            ObservationValue::I64(i64::from(observation.native_health)),
        ),
        text(
            "values.managed-speed-bits",
            format!("0x{:08x}", observation.managed_speed_bits),
        ),
        text(
            "values.native-speed-bits",
            format!("0x{:08x}", observation.native_speed_bits),
        ),
        text("values.managed-label", observation.managed_label.clone()),
        text("values.native-label", observation.native_label.clone()),
        text(
            "controls.rejection-trace",
            rejection_trace(&observation.negative_controls),
        ),
    ]
}

fn text(id: &'static str, value: String) -> (&'static str, ObservationUnit, ObservationValue) {
    (id, ObservationUnit::Unitless, ObservationValue::Text(value))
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

fn rejection_trace(controls: &[ManagedNegativeControlArtifact]) -> String {
    if controls_match(controls) {
        REJECTION_TRACE.to_owned()
    } else {
        format!("{controls:?}")
    }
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
        && wrong_layout
            .error_message
            .contains("uses layout fingerprint")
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
