use acacia_core::Entity;
use acacia_ecs::World;
use acacia_editor_play::{PlayError, ScriptReloadResult};
use acacia_node::NodeWatch;
use acacia_script_fields::PendingScriptFields;
use acacia_scripting_core::ManagedScriptStore;

use super::session::PlaySession;

pub(super) fn reload_scripts(session: &mut PlaySession) -> Result<ScriptReloadResult, PlayError> {
    if session.scripting.is_none() {
        return Err(PlayError::backend(
            "no managed scripts are running in this play session",
        ));
    }

    let entities = identified_entities(&session.app.world, &session.entities);
    let script_count = count_managed_scripts(&session.app.world);

    // The runtime runs `before_script_reload` once the old scripts have exited
    // and before the rebuilt ones attach, so a refused reload keeps the live
    // game's cursor while a reload that proceeds resets it before startup.
    // The runtime records each script it detaches for the attach that follows.
    // A record made here would outlive a refused reload, and the attach pass
    // fails on a record of a script that is live.
    let had_managed_runtime = acacia_runtime::managed_play_is_loaded(&session.app.world);
    let report = match session
        .app
        .reload_managed(&mut super::session_extension::before_script_reload)
    {
        Ok(report) => report,
        Err(error) => {
            if had_managed_runtime && !acacia_runtime::managed_play_is_loaded(&session.app.world) {
                session.scripting = None;
            }
            return Err(PlayError::backend(format!("script reload failed: {error}")));
        }
    };
    // A script whose type the assembly lacks waits on. One that a reloaded
    // script now requires is attached beside those the game had.
    let waiting = count_waiting_scripts(&session.app.world);
    let expected = script_count.saturating_sub(waiting);
    if report.detached_scripts > 0 && report.reattached_scripts < expected {
        return Err(PlayError::backend(format!(
            "script reload reattached {}/{expected} staged scripts after detaching {} live scripts",
            report.reattached_scripts, report.detached_scripts
        )));
    }
    session.entities = entities;
    session.node_watch = NodeWatch::default();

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

/// `session_entities`, and those the game gave an id since.
fn identified_entities(world: &World, session_entities: &[Entity]) -> Vec<Entity> {
    let mut entities = session_entities.to_vec();
    for entity in world.entities() {
        if world.get_entity_id(entity).is_some() && !entities.contains(&entity) {
            entities.push(entity);
        }
    }
    entities
}

/// How many managed scripts the game holds: live ones, and those that wait to
/// be attached.
fn count_managed_scripts(world: &World) -> usize {
    let live = world.get_resource::<ManagedScriptStore>().map_or(0, |store| {
        store.iter().filter(|(_, _, entry)| entry.slot().gc_handle != 0).count()
    });
    live + count_waiting_scripts(world)
}

/// How many managed scripts of the game wait to be attached.
fn count_waiting_scripts(world: &World) -> usize {
    world
        .entities()
        .filter_map(|entity| world.get_component::<PendingScriptFields>(entity))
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
