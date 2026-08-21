use acacia_core::__private::collections::HashMap;
use alloc::vec::Vec;

use acacia_core::{ComponentTypeId, Entity};

use crate::hierarchy::Parent;
use crate::world::World;

pub(crate) fn sort_entities_by_hierarchy_depth(
    world: &World,
    entities: &mut [Entity],
    parent_type: ComponentTypeId,
) {
    let mut depths: HashMap<Entity, usize> = HashMap::with_capacity(entities.len());
    let mut path: Vec<Entity> = Vec::new();
    let mut path_positions: HashMap<Entity, (u64, usize)> = HashMap::new();
    let mut traversal = 0u64;

    for &entity in entities.iter() {
        if depths.contains_key(&entity) {
            continue;
        }

        path.clear();
        traversal = traversal
            .checked_add(1)
            .expect("transform depth traversal counter exhausted");
        let mut current = entity;

        loop {
            if let Some(&known_depth) = depths.get(&current) {
                let mut depth = known_depth;
                for &node in path.iter().rev() {
                    depth = depth.saturating_add(1);
                    depths.insert(node, depth);
                }
                break;
            }

            if !world.is_alive(current) {
                let mut depth = 0usize;
                for &node in path.iter().rev() {
                    depth = depth.saturating_add(1);
                    depths.insert(node, depth);
                }
                break;
            }

            if let Some(&(_, cycle_start)) = path_positions
                .get(&current)
                .filter(|(seen_traversal, _)| *seen_traversal == traversal)
            {
                let cycle_depth = path.len() - cycle_start;
                for &node in &path[cycle_start..] {
                    depths.insert(node, cycle_depth);
                }
                let mut depth = cycle_depth;
                for &node in path[..cycle_start].iter().rev() {
                    depth = depth.saturating_add(1);
                    depths.insert(node, depth);
                }
                break;
            }

            let Some(parent) = world
                .get_component_by_id::<Parent>(current, parent_type)
                .map(|parent| parent.0)
            else {
                depths.insert(current, 0);
                let mut depth = 0usize;
                for &node in path.iter().rev() {
                    depth = depth.saturating_add(1);
                    depths.insert(node, depth);
                }
                break;
            };

            path_positions.insert(current, (traversal, path.len()));
            path.push(current);
            current = parent;
        }
    }

    entities.sort_unstable_by_key(|entity| depths.get(entity).copied().unwrap_or(0));
}
