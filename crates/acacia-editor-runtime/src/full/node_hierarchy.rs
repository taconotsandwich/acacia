use acacia_core::Entity;
use acacia_ecs::{Children, Parent, World};
use acacia_editor_play::PlayError;
use uuid::Uuid;

pub(super) fn delete(world: &mut World, ids: &[Uuid]) -> Result<(), PlayError> {
    for root in selected_roots(world, ids)? {
        world.despawn_recursive(root);
    }
    Ok(())
}

pub(super) fn duplicate(world: &mut World, ids: &[Uuid]) -> Result<Vec<Uuid>, PlayError> {
    let roots = selected_roots(world, ids)?;
    for &root in &roots {
        if let Some(blocker) = world.recursive_clone_blocker(root) {
            return Err(PlayError::backend(format!(
                "cannot duplicate component '{}' without clone glue",
                blocker.component_name
            )));
        }
    }
    let mut copies = Vec::new();
    for root in roots {
        let parent = world.get_component::<Parent>(root).map(|parent| parent.0);
        let copy = world
            .clone_entity_recursive(root, parent)
            .filter(|&copy| world.is_alive(copy))
            .ok_or_else(|| PlayError::backend("the node disappeared while duplicating"))?;
        copies.push(identify_subtree(world, copy));
    }
    Ok(copies)
}

fn selected_roots(world: &World, ids: &[Uuid]) -> Result<Vec<Entity>, PlayError> {
    let mut selected = Vec::new();
    for id in ids {
        let entity = world
            .lookup_by_id(*id)
            .filter(|&entity| world.is_alive(entity))
            .ok_or_else(|| PlayError::backend(format!("node '{id}' is not loaded in play")))?;
        if !selected.contains(&entity) {
            selected.push(entity);
        }
    }
    Ok(selected
        .iter()
        .copied()
        .filter(|&entity| {
            let mut next = world.get_component::<Parent>(entity).map(|parent| parent.0);
            while let Some(parent) = next {
                if selected.contains(&parent) {
                    return false;
                }
                next = world.get_component::<Parent>(parent).map(|parent| parent.0);
            }
            true
        })
        .collect())
}

fn identify_subtree(world: &mut World, root: Entity) -> Uuid {
    let id = world
        .get_entity_id(root)
        .unwrap_or_else(|| world.assign_id(root));
    let mut pending = vec![root];
    while let Some(entity) = pending.pop() {
        if world.get_entity_id(entity).is_none() {
            world.assign_id(entity);
        }
        if let Some(children) = world.get_component::<Children>(entity) {
            pending.extend_from_slice(&children.0);
        }
    }
    id
}

#[cfg(test)]
#[path = "../tests/full/node_hierarchy.rs"]
mod tests;
