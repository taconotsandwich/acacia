use std::collections::{HashMap, HashSet};

use acacia_ecs::World;
use acacia_editor_play::PlayError;
use acacia_node::{script_fields_without_metadata, script_table_enabled, NodeData};
use acacia_script_cs::field_map::{
    dynamic_toml_to_binary, validate_dynamic_field_payload, FieldMapResource,
};
use acacia_scripting_core::field_map::{
    canonicalize_authored_script_table, try_apply_toml_to_blob,
};
use acacia_scripting_core::{ScriptTypeId, ScriptTypeMap};

use super::PreparedLiveScript;

pub(super) fn prepare_desired_scripts(
    world: &World,
    node: &NodeData,
    field_map: &FieldMapResource,
) -> Result<Vec<PreparedLiveScript>, PlayError> {
    if node.scripts.is_empty() {
        return Ok(Vec::new());
    }
    let script_types = world.get_resource::<ScriptTypeMap>().ok_or_else(|| {
        PlayError::backend("managed script live apply requires the script type registry")
    })?;
    let mut canonical_names = HashSet::new();
    let mut type_ids = HashSet::new();
    let mut desired = Vec::with_capacity(node.scripts.len());
    for (authored_name, value) in &node.scripts {
        let script_table = value.as_table().ok_or_else(|| {
            PlayError::backend(format!(
                "script '{authored_name}' must be represented by a TOML table"
            ))
        })?;
        let canonical_name = field_map
            .canonical_name_for_authored(authored_name)
            .ok_or_else(|| {
                PlayError::backend(format!(
                    "script '{authored_name}' has no authoritative field-map registration"
                ))
            })?
            .to_owned();
        if !canonical_names.insert(canonical_name.clone()) {
            return Err(PlayError::backend(format!(
                "script '{canonical_name}' appears more than once through canonical or historical names"
            )));
        }
        let entry = field_map.get_by_name(&canonical_name).ok_or_else(|| {
            PlayError::backend(format!(
                "script '{canonical_name}' has no authoritative field-map layout"
            ))
        })?;
        let type_id = ScriptTypeId(entry.type_id);
        if !type_ids.insert(type_id) {
            return Err(PlayError::backend(format!(
                "multiple script names resolve to type {:#018x}",
                type_id.0
            )));
        }
        let info = script_types.get(type_id).ok_or_else(|| {
            PlayError::backend(format!("script '{canonical_name}' is not registered"))
        })?;
        let packet_layout = field_map
            .script_packet_layout_id(type_id.0)
            .map_err(|error| {
                PlayError::backend(format!(
                    "script '{canonical_name}' has invalid packet metadata: {error}"
                ))
            })?;
        let layout_matches = info.name == canonical_name
            && packet_layout == info.layout_fingerprint
            && entry.layout_fingerprint == info.layout_fingerprint
            && entry.blob_size as usize == info.user_field_size
            && entry.blob_alignment as usize == info.field_blob_alignment
            && entry.default_blob.len() == info.field_blob_size;
        if !layout_matches {
            return Err(PlayError::backend(format!(
                "script '{canonical_name}' runtime storage does not match its authoritative field-map layout"
            )));
        }

        let canonical =
            canonicalize_authored_script_table(script_table, entry).map_err(|error| {
                PlayError::backend(format!(
                    "ambiguous script field aliases for '{canonical_name}': {error}"
                ))
            })?;
        let enabled = script_table_enabled(&canonical);
        let fields = script_fields_without_metadata(&canonical);
        let mut fixed_fields = entry.default_blob.clone();
        try_apply_toml_to_blob(&fields, &entry.fields, &mut fixed_fields).map_err(|error| {
            PlayError::backend(format!(
                "failed to encode fixed script fields for '{canonical_name}': {error}"
            ))
        })?;

        let mut defaults = HashMap::new();
        for default in &entry.dynamic_defaults {
            let dynamic = entry
                .dynamic_fields
                .iter()
                .find(|dynamic| dynamic.name == default.name)
                .ok_or_else(|| {
                    PlayError::backend(format!(
                        "script '{canonical_name}' has a dynamic default without a declared field: '{}'",
                        default.name
                    ))
                })?;
            if !validate_dynamic_field_payload(&default.bytes, dynamic) {
                return Err(PlayError::backend(format!(
                    "script '{canonical_name}' dynamic default '{}' violates its authoritative layout",
                    default.name
                )));
            }
            if defaults
                .insert(default.name.as_str(), default.bytes.as_slice())
                .is_some()
            {
                return Err(PlayError::backend(format!(
                    "script '{canonical_name}' declares dynamic default '{}' more than once",
                    default.name
                )));
            }
        }
        let mut dynamic_fields = Vec::new();
        for dynamic in &entry.dynamic_fields {
            let bytes = match fields.get(&dynamic.name) {
                Some(value) => dynamic_toml_to_binary(value, dynamic).ok_or_else(|| {
                    PlayError::backend(format!(
                        "failed to encode dynamic script field '{}.{}'",
                        canonical_name, dynamic.name
                    ))
                })?,
                None => match defaults.get(dynamic.name.as_str()) {
                    Some(bytes) => bytes.to_vec(),
                    None => continue,
                },
            };
            dynamic_fields.push((dynamic.name.clone(), bytes));
        }
        let authored_toml = toml::to_string(&fields)
            .map_err(|error| {
                PlayError::backend(format!(
                    "failed to serialize script fields for '{canonical_name}': {error}"
                ))
            })?
            .into_bytes();
        desired.push(PreparedLiveScript {
            canonical_name,
            type_id,
            fixed_fields,
            dynamic_fields,
            authored_toml,
            enabled,
        });
    }
    Ok(desired)
}
