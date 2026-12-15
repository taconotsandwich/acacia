pub(super) fn apply_runtime_ui_snapshots(
    world: &mut acacia_ecs::World,
    entity_to_node: &std::collections::HashMap<acacia_core::Entity, String>,
    skipped_runtime_nodes: &mut std::collections::HashSet<uuid::Uuid>,
    snapshots: &[acacia_editor::play::PlayUICanvasSnapshot],
) -> Result<(), acacia_editor_host::world_view::WorldViewError> {
    {
        if snapshots.is_empty() {
            return Ok(());
        }

        let mut errors = Vec::new();
        let mut resolved = Vec::with_capacity(snapshots.len());
        for snapshot in snapshots {
            let node_id = snapshot.node_id.to_string();
            let entity = entity_to_node
                .iter()
                .find_map(|(entity, mapped)| (mapped == &node_id).then_some(*entity));
            if let Some(entity) = entity {
                resolved.push((entity, snapshot));
            } else if skipped_runtime_nodes.insert(snapshot.node_id) {
                errors.push(format!(
                    "runtime UiCanvas node {} is not present in the Game View renderer",
                    snapshot.node_id
                ));
            }
        }

        acacia_ui_mount::systems::canvas_sync::ui_canvas_sync_system(world);
        let store = world
            .get_resource_mut::<acacia_ui_mount::UIDocumentStore>()
            .ok_or(acacia_editor_host::world_view::WorldViewError::MissingUiDocumentStore)?;
        for (entity, snapshot) in resolved {
            let restored = match store.get_mut(entity) {
                Some(state) => acacia_ui_mount::snapshot::restore(state, &snapshot.presentation).map_err(|error| {
                    format!(
                        "runtime UiCanvas node {} has an invalid document snapshot: {error}",
                        snapshot.node_id
                    )
                }),
                None => Err(format!(
                    "runtime UiCanvas node {} is not mounted in the Game View renderer",
                    snapshot.node_id
                )),
            };
            if let Err(error) = restored
                && skipped_runtime_nodes.insert(snapshot.node_id)
            {
                errors.push(error);
            }
        }
        reported(errors)
    }
}

fn reported(issues: Vec<String>) -> Result<(), acacia_editor_host::world_view::WorldViewError> {
    if issues.is_empty() {
        Ok(())
    } else {
        Err(acacia_editor_host::world_view::WorldViewError::UiSnapshotRestore { issues })
    }
}
