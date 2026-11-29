//! The running world as the editor reads it: every node in it, the ones the
//! session entered with and the ones the game made since.

use std::collections::HashSet;

use acacia_core::Entity;
use acacia_editor_play::{PlayError, PlayWorldDiff, PlayWorldQuery};
use acacia_node::{NodeFile, is_node_entity, node_dimension, save_world_node};

use super::{PlaySession, play_ui};

/// Every node in the session's world: the entered ones in their order, then
/// the ones the game created.
fn node_entities(session: &PlaySession) -> Vec<Entity> {
    let world = &session.app.world;
    let entered: HashSet<Entity> = session.entities.iter().copied().collect();
    let mut entities = session.entities.clone();
    entities.extend(world.entities().filter(|&entity| {
        !entered.contains(&entity)
            && is_node_entity(world, entity)
            && world.get_entity_id(entity).is_some()
            && node_dimension(world, entity).is_some()
    }));
    entities
}

/// The running world as a node file.
pub(super) fn snapshot(session: &PlaySession) -> Result<NodeFile, PlayError> {
    save_world_node(
        &session.app.world,
        session.node_id,
        &session.node_name,
        &node_entities(session),
    )
    .map_err(|err| PlayError::backend(format!("world snapshot failed: {err}")))
}

/// What changed in the running world since the editor's revision.
pub(super) fn diff(
    session: &mut PlaySession,
    query: PlayWorldQuery,
) -> Result<PlayWorldDiff, PlayError> {
    let nodes = snapshot(session)?.nodes;
    let ui_canvases = if query.view.ui_canvases {
        Some(play_ui::canvas_snapshots(session.world())?)
    } else {
        None
    };
    Ok(session.sent_world.diff(query, nodes, ui_canvases))
}
