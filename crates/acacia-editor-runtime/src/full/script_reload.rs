use acacia_core::Entity;
use acacia_ecs::World;
use acacia_editor_play::{PlayError, ScriptReloadMode, ScriptReloadResult};
use acacia_node::{
    save_world_node, script_fields_without_metadata, script_table_enabled, NodeFile,
};
use acacia_scripting_core::{ManagedScriptStore, PendingScriptFields};

use super::session::PlaySession;

pub(super) fn reload_scripts(session: &mut PlaySession) -> Result<ScriptReloadResult, PlayError> {
    if session.scripting.is_none() {
        return Err(PlayError::backend(
            "no managed scripts are running in this play session",
        ));
    }

    let snapshot_entities = reload_snapshot_entities(&session.app.world, &session.entities);
    let live_script_count = count_live_managed_script_slots(&session.app.world);
    let snapshot = save_world_node(
        &session.app.world,
        session.node_id,
        &session.node_name,
        &snapshot_entities,
    )
    .map_err(|err| PlayError::backend(format!("script reload snapshot failed: {err}")))?;
    let staged = stage_reload_pending_script_fields(&mut session.app.world, &snapshot)?;
    if live_script_count > 0 && staged == 0 {
        return Err(PlayError::backend(
            "script reload found live script instances but no audited script field snapshot",
        ));
    }

    let report = match acacia_runtime::reload_managed_play(&mut session.app) {
        Ok(report) => report,
        Err(error) => {
            if !acacia_runtime::managed_play_is_loaded(&session.app.world) {
                session.scripting = None;
            }
            return Err(PlayError::backend(format!("script reload failed: {error}")));
        }
    };
    if report.detached_scripts > 0 && report.reattached_scripts != staged {
        return Err(PlayError::backend(format!(
            "script reload reattached {}/{} staged scripts after detaching {} live scripts",
            report.reattached_scripts, staged, report.detached_scripts
        )));
    }
    session.entities = snapshot_entities;

    let message = if report.patch_requested_without_deltas {
        format!(
            "Patch reload was requested, but Build Scripts produced no metadata/IL deltas; ran an explicit full reload and reattached {} script(s).",
            report.reattached_scripts
        )
    } else {
        format!(
            "Full script reload completed; reattached {} script(s).",
            report.reattached_scripts
        )
    };

    Ok(ScriptReloadResult {
        mode: match report.mode {
            acacia_runtime::ManagedPlayScriptReloadMode::Patch => ScriptReloadMode::Patch,
            acacia_runtime::ManagedPlayScriptReloadMode::Full => ScriptReloadMode::Full,
        },
        message,
    })
}

fn reload_snapshot_entities(world: &World, session_entities: &[Entity]) -> Vec<Entity> {
    let mut entities = session_entities.to_vec();
    for entity in world.all_entities() {
        if world.get_entity_id(entity).is_some() && !entities.contains(&entity) {
            entities.push(entity);
        }
    }
    entities
}

fn count_live_managed_script_slots(world: &World) -> usize {
    let Some(store) = world.get_resource::<ManagedScriptStore>() else {
        return 0;
    };
    store
        .iter()
        .filter(|(_, _, entry)| entry.slot().gc_handle != 0)
        .count()
}

fn stage_reload_pending_script_fields(
    world: &mut World,
    snapshot: &NodeFile,
) -> Result<usize, PlayError> {
    let mut staged = 0usize;
    for node in &snapshot.nodes {
        if node.scripts.is_empty() {
            continue;
        }
        let Some(entity) = world.lookup_by_id(node.id) else {
            continue;
        };

        let mut scripts = Vec::with_capacity(node.scripts.len());
        for (script_name, value) in &node.scripts {
            let (bytes, enabled) = match value.as_table() {
                Some(script_table) => {
                    let fields = script_fields_without_metadata(script_table);
                    let bytes = if acacia_node::is_native_script_name(script_name) {
                        // Native (Rust) fields reload as compact TLV, matching the
                        // packer and loader; attach never parses TOML for them.
                        acacia_scripting_core::field_tlv::encode_toml_table(&fields)
                    } else {
                        toml::to_string(&fields)
                            .map_err(|err| {
                                PlayError::backend(format!(
                                    "failed to serialize reload fields for script '{script_name}': {err}"
                                ))
                            })?
                            .into_bytes()
                    };
                    (bytes, script_table_enabled(script_table))
                }
                None => (
                    toml::to_string(value)
                        .map_err(|err| {
                            PlayError::backend(format!(
                                "failed to serialize reload value for script '{script_name}': {err}"
                            ))
                        })?
                        .into_bytes(),
                    true,
                ),
            };
            scripts.push((script_name.clone(), bytes, enabled));
            staged += 1;
        }

        if scripts.is_empty() {
            continue;
        }
        PendingScriptFields::register(world);
        if let Some(existing) = world.get_component_mut::<PendingScriptFields>(entity) {
            for (script_name, bytes, enabled) in scripts {
                existing.insert_authored_with_enabled(script_name, bytes, enabled);
            }
        } else {
            let mut pending = PendingScriptFields::default();
            for (script_name, bytes, enabled) in scripts {
                pending.insert_authored_with_enabled(script_name, bytes, enabled);
            }
            world.add_component(entity, pending);
        }
    }
    Ok(staged)
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_node::{
        set_script_table_enabled, NodeData, NodeHeader, NodeSettings, SerializedReferenceTable,
    };
    use uuid::Uuid;

    #[test]
    fn reload_stages_disabled_scripts_and_preserves_their_enabled_state() {
        let mut world = World::new();
        let entity = world.spawn();
        let node_id = world.assign_id(entity);
        PendingScriptFields::register(&mut world);
        let mut existing = PendingScriptFields::default();
        existing.insert_authored("Game.Existing".to_string(), b"Value = 1\n".to_vec());
        world.add_component(entity, existing);

        let mut fields = toml::Table::from_iter([("Value".to_string(), toml::Value::Integer(7))]);
        set_script_table_enabled(&mut fields, false);
        let snapshot = NodeFile {
            header: NodeHeader {
                id: Uuid::new_v4(),
                name: "Reload".to_string(),
                format_version: acacia_node::NODE_FILE_FORMAT_V1,
                settings: NodeSettings::default(),
            },
            nodes: vec![NodeData {
                id: node_id,
                name: "Entity".to_string(),
                order: 0,
                parent: None,
                dimension: None,
                transform_3d: None,
                transform_2d: None,
                components: toml::Table::new(),
                scripts: toml::Table::from_iter([(
                    "Game.Disabled".to_string(),
                    toml::Value::Table(fields),
                )]),
                refs: SerializedReferenceTable::new(),
                instance: None,
                overrides: None,
            }],
        };

        assert_eq!(
            stage_reload_pending_script_fields(&mut world, &snapshot).unwrap(),
            1
        );
        let pending = world.get_component::<PendingScriptFields>(entity).unwrap();
        assert_eq!(pending.is_enabled("Game.Disabled"), Some(false));
        assert!(pending.scripts.contains_key("Game.Existing"));
        let staged_fields = std::str::from_utf8(&pending.scripts["Game.Disabled"])
            .unwrap()
            .parse::<toml::Table>()
            .unwrap();
        assert_eq!(
            staged_fields.get("Value").and_then(toml::Value::as_integer),
            Some(7)
        );
        assert!(!staged_fields.contains_key(acacia_node::SCRIPT_METADATA_TABLE));
    }
}
