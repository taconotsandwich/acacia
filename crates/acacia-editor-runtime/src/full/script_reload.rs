use acacia_core::Entity;
use acacia_ecs::World;
use acacia_editor_play::{PlayError, ScriptReloadMode, ScriptReloadResult};
use acacia_node::{
    NodeFile, component_fields_without_metadata, component_table_enabled, save_world_node,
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

    // The reloaded scripts start over and ask for their cursor again, so
    // what the old ones asked of the game's window does not outlive them.
    #[cfg(feature = "editor-package-acacia-window")]
    super::cursor::reset(&mut session.app.world);
    let report = match session.app.reload_managed() {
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
    for entity in world.entities() {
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
            if acacia_node::is_native_script_name(script_name) {
                continue;
            }
            let (bytes, enabled) = match value.as_table() {
                Some(script_table) => {
                    let fields = component_fields_without_metadata(script_table);
                    let bytes =
                        acacia_binary::binary_value::encode_table(&fields).map_err(|error| {
                            PlayError::backend(format!(
                                "reload fields for script '{script_name}' cannot be encoded: {error}"
                            ))
                        })?;
                    (bytes, component_table_enabled(script_table))
                }
                None => {
                    return Err(PlayError::backend(format!(
                        "reload fields for script '{script_name}' are not a table"
                    )));
                }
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
                existing.insert_authored_fields_with_enabled(script_name, bytes, enabled);
            }
        } else {
            let mut pending = PendingScriptFields::default();
            for (script_name, bytes, enabled) in scripts {
                pending.insert_authored_fields_with_enabled(script_name, bytes, enabled);
            }
            world.add_component(entity, pending);
        }
    }
    Ok(staged)
}

#[cfg(test)]
#[path = "../tests/full/script_reload/mod.rs"]
mod tests;
