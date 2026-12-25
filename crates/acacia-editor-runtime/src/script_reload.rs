use acacia_core::Entity;
use acacia_ecs::World;
use acacia_editor_play::{PlayError, ScriptReloadResult};
use acacia_node::{NodeFile, save_world_node};
use acacia_script_fields::PendingScriptFields;
use acacia_scripting_core::ManagedScriptStore;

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
    let script_count = count_managed_scripts(&snapshot);
    if live_script_count > 0 && script_count == 0 {
        return Err(PlayError::backend(
            "script reload found live script instances but no audited script field snapshot",
        ));
    }

    // The reloaded scripts start over and ask for their cursor again, so
    // what the old ones asked of the game's window does not outlive them.
    super::session_extension::before_script_reload(session);
    // The runtime records each script it detaches for the attach that follows.
    // A record made here would outlive a refused reload, and the attach pass
    // fails on a record of a script that is live.
    let report = match session.app.reload_managed() {
        Ok(report) => report,
        Err(error) => {
            if !acacia_runtime::managed_play_is_loaded(&session.app.world) {
                session.scripting = None;
            }
            return Err(PlayError::backend(format!("script reload failed: {error}")));
        }
    };
    // A script whose type the assembly lacks waits on. One that a reloaded
    // script now requires is attached beside those the snapshot holds.
    let waiting = count_waiting_scripts(&session.app.world, &snapshot_entities);
    let expected = script_count.saturating_sub(waiting);
    if report.detached_scripts > 0 && report.reattached_scripts < expected {
        return Err(PlayError::backend(format!(
            "script reload reattached {}/{expected} staged scripts after detaching {} live scripts",
            report.reattached_scripts, report.detached_scripts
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
        mode: report.mode,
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
    store.iter().filter(|(_, _, entry)| entry.slot().gc_handle != 0).count()
}

/// How many managed scripts `snapshot` holds: live ones, and those that wait
/// to be attached.
fn count_managed_scripts(snapshot: &NodeFile) -> usize {
    snapshot
        .nodes
        .iter()
        .flat_map(|node| node.scripts.keys())
        .filter(|name| !acacia_node::is_native_script_name(name))
        .count()
}

/// How many managed scripts of `entities` wait to be attached.
fn count_waiting_scripts(world: &World, entities: &[Entity]) -> usize {
    entities
        .iter()
        .filter_map(|&entity| world.get_component::<PendingScriptFields>(entity))
        .map(|pending| {
            pending
                .scripts
                .keys()
                .filter(|name| !acacia_node::is_native_script_name(name))
                .count()
        })
        .sum()
}

#[cfg(test)]
#[path = "tests/script_reload/mod.rs"]
mod tests;
