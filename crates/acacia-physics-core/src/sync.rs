//! Shared parent-chain traversal helpers for child-collider sync systems.

use acacia_core::Entity;
use hashbrown::HashMap;

/// Maximum ancestor depth inspected when resolving a child collider's owning body.
pub const MAX_PARENT_CHAIN_DEPTH: usize = 32;

/// Walk the `Parent` chain starting from `start` until `lookup` matches an
/// ancestor entity's body payload, capped at [`MAX_PARENT_CHAIN_DEPTH`].
pub fn resolve_owning_body_by<T: Copy>(
    start: Entity,
    parent_map: &HashMap<Entity, Entity>,
    lookup: impl Fn(Entity) -> Option<T>,
) -> Option<(Entity, T)> {
    let mut current = start;
    for _ in 0..MAX_PARENT_CHAIN_DEPTH {
        if let Some(value) = lookup(current) {
            return Some((current, value));
        }
        current = *parent_map.get(&current)?;
    }
    None
}
