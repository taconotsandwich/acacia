use acacia_core::Entity;
use acacia_ecs::World;
use acacia_scripting_core::{PendingScriptFields, ScriptTypeMap};
use acacia_editor::play::{PlayError, ScriptReloadMode, ScriptReloadResult};
use acacia_node::{
    save_world_node, script_fields_without_metadata, script_table_enabled, NodeFile,
};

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

    let report = acacia_runtime::reload_managed_play(&mut session.app.world)
        .map_err(|err| PlayError::backend(format!("script reload failed: {err}")))?;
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
    let Some(script_types) = world.get_resource::<ScriptTypeMap>() else {
        return 0;
    };
    script_types
        .iter_script_components()
        .map(|(component_id, _)| world.iter_component_by_id(*component_id).count())
        .sum()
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

        let mut pending = PendingScriptFields::default();
        for (script_name, value) in &node.scripts {
            let bytes = if let Some(script_table) = value.as_table() {
                if !script_table_enabled(script_table) {
                    continue;
                }
                toml::to_string(&script_fields_without_metadata(script_table))
                    .map_err(|err| {
                        PlayError::backend(format!(
                            "failed to serialize reload fields for script '{script_name}': {err}"
                        ))
                    })?
                    .into_bytes()
            } else {
                toml::to_string(value)
                    .map_err(|err| {
                        PlayError::backend(format!(
                            "failed to serialize reload value for script '{script_name}': {err}"
                        ))
                    })?
                    .into_bytes()
            };
            pending.scripts.insert(script_name.clone(), bytes);
            staged += 1;
        }

        if pending.scripts.is_empty() {
            continue;
        }
        world.register_component::<PendingScriptFields>("PendingScriptFields");
        if let Some(existing) = world.get_component_mut::<PendingScriptFields>(entity) {
            for (script_name, bytes) in pending.scripts {
                existing.scripts.insert(script_name, bytes);
            }
        } else {
            world.add_component(entity, pending);
        }
    }
    Ok(staged)
}
