use acacia_binary::Table;
use acacia_core::Entity;
use acacia_ecs::World;
use acacia_script_fields::field_map::{
    FieldBlobEntry, FieldMapResource, blob_to_value_table, dynamic_binary_to_value,
};
use acacia_script_fields::managed_script_fields::{
    ManagedScriptFieldReaders, ScriptFieldSnapshotError,
};
use {
    acacia_script_fields::DynamicScriptFields,
    acacia_scripting_core::{ManagedScriptStore, ScriptTypeMap},
};

pub fn install(world: &mut World) {
    world.insert_resource(ManagedScriptFieldReaders {
        collect,
        collect_dynamic,
    });
}

fn collect(world: &World, entity: Entity) -> Result<Table, ScriptFieldSnapshotError> {
    let mut scripts = Table::new();
    if let Some(store) = world.get_resource::<ManagedScriptStore>() {
        for (script_type_id, script) in store.scripts_for_entity(entity) {
            let script_label = format!("{:#018x}", script_type_id.0);
            let stm =
                world
                    .get_resource::<ScriptTypeMap>()
                    .ok_or_else(|| ScriptFieldSnapshotError {
                        script: script_label.clone(),
                        message: "the managed script type registry is absent".to_string(),
                    })?;
            let script_name =
                stm.type_name(script_type_id)
                    .ok_or_else(|| ScriptFieldSnapshotError {
                        script: script_label.clone(),
                        message: "the live store entry is not registered".to_string(),
                    })?;
            let field_map = world.get_resource::<FieldMapResource>().ok_or_else(|| {
                ScriptFieldSnapshotError {
                    script: script_name.to_string(),
                    message: "the authoritative field map is absent".to_string(),
                }
            })?;
            let entry =
                field_map
                    .get_by_id(script_type_id.0)
                    .ok_or_else(|| ScriptFieldSnapshotError {
                        script: script_name.to_string(),
                        message: "the authoritative field-map layout is absent".to_string(),
                    })?;
            let info = stm
                .get(script_type_id)
                .expect("registered script type has metadata");
            let packet_layout = field_map
                .script_packet_layout_id(script_type_id.0)
                .map_err(|message| ScriptFieldSnapshotError {
                    script: script_name.to_string(),
                    message: format!("the authoritative packet metadata is invalid: {message}"),
                })?;
            let field_map_name_matches = field_map
                .get_by_name(script_name)
                .is_some_and(|named| named.type_id == script_type_id.0);
            let layout_matches = packet_layout == info.layout_fingerprint
                && info.layout_fingerprint == entry.layout_fingerprint
                && info.user_field_size == entry.blob_size as usize
                && info.field_blob_alignment == entry.blob_alignment as usize
                && info.field_blob_size == script.fixed_fields().len()
                && field_map_name_matches;
            if !layout_matches {
                return Err(ScriptFieldSnapshotError {
                    script: script_name.to_string(),
                    message: "the live fixed-field storage does not match the registered field-map layout"
                        .to_string(),
                });
            }

            let mut fields = blob_to_value_table(script.fixed_fields(), &entry.fields);
            let omitted_fixed = entry
                .fields
                .iter()
                .find(|field| !fields.contains_key(&field.name));
            if let Some(field) = omitted_fixed {
                return Err(ScriptFieldSnapshotError {
                    script: script_name.to_string(),
                    message: format!(
                        "fixed field {:?} could not be encoded from live storage",
                        field.name
                    ),
                });
            }
            if fields.len() != entry.fields.len() {
                return Err(ScriptFieldSnapshotError {
                    script: script_name.to_string(),
                    message: "the authoritative fixed-field layout contains duplicate field names"
                        .to_string(),
                });
            }
            let dynamic = store
                .dynamic_fields(entity)
                .expect("managed script entity owns dynamic field storage");
            encode_dynamic(dynamic, script_type_id.0, entry, &mut fields).map_err(|message| {
                ScriptFieldSnapshotError {
                    script: script_name.to_string(),
                    message,
                }
            })?;
            acacia_node::set_component_table_enabled(
                &mut fields,
                acacia_scripting_core::managed_component::is_enabled(world, entity, script_type_id),
            );
            if scripts
                .insert(script_name.to_string(), acacia_binary::Value::Table(fields))
                .is_some()
            {
                return Err(ScriptFieldSnapshotError {
                    script: script_name.to_string(),
                    message:
                        "multiple live store entries resolve to the same canonical script name"
                            .to_string(),
                });
            }
        }
    }

    Ok(scripts)
}

fn collect_dynamic(
    world: &World,
    entity: Entity,
    entry: &FieldBlobEntry,
    fields: &mut Table,
) -> Result<(), String> {
    if let Some(store) = world.get_resource::<ManagedScriptStore>()
        && let Some(dynamic) = store.dynamic_fields(entity)
    {
        encode_dynamic(dynamic, entry.type_id, entry, fields)?;
    }
    Ok(())
}

fn encode_dynamic(
    dynamic: &DynamicScriptFields,
    type_id: u64,
    entry: &FieldBlobEntry,
    fields: &mut Table,
) -> Result<(), String> {
    if let Some((unknown, _)) = dynamic
        .iter_script(type_id)
        .find(|(name, _)| !entry.dynamic_fields.iter().any(|field| field.name == *name))
    {
        return Err(format!(
            "stored dynamic field {unknown:?} has no authoritative field-map layout"
        ));
    }

    for field in &entry.dynamic_fields {
        let Some(value) = dynamic.get(type_id, &field.name) else {
            continue;
        };
        let toml_value = dynamic_binary_to_value(&value.bytes, field).ok_or_else(|| {
            format!(
                "stored dynamic field {:?} does not match its authoritative layout",
                field.name
            )
        })?;
        fields.insert(field.name.clone(), toml_value);
    }
    Ok(())
}

#[cfg(all(test, feature = "dimension-3d"))]
#[path = "tests/node_persistence/mod.rs"]
mod tests;
