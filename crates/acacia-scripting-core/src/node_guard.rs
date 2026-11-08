//! Marker-based dimension guard for the runtime write paths.
//!
//! The node-dimension marker (`acacia_node::NodeDimension`) is the authoritative
//! source of a node's kind. Several runtime
//! write paths that live in this crate -- the deferred command flush and the
//! immediate FFI transform/parent setters -- must consult that marker before
//! inserting a transform component or wiring a parent edge, or they would
//! silently violate the kind contract (e.g. add a `LocalTransform3D` to a
//! general node that, by construction, must carry no transform forever).
//!
//! `acacia-scripting-core` sits *below* `acacia-node` in the dependency graph
//! (`acacia-node` depends on this crate), so it cannot name `NodeDimension`
//! directly. Instead `acacia-node` inserts a [`NodeGuardHooks`] resource into
//! each world it sets up. The lookup, `fn(&World, Entity) -> Option<u8>`,
//! resolves an entity's dimension to its wire code: `None` means the entity
//! carries no marker (a raw, non-node ECS entity), in which case every guard
//! here preserves the pre-feature behavior and allows the write. The edge rule,
//! `fn(u8, u8) -> bool`, is `acacia_node::validate_dimension_edge_kinds` over
//! wire codes, so the parent/child rule lives in that one function. A world
//! without the resource treats every entity as unmarked.

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ecs::resource::Resource;

/// Wire code for a general node (no transform of any kind). Mirrors
/// `acacia_node::NodeDimension::General as u8`.
pub const DIMENSION_GENERAL: u8 = 0;
/// Wire code for a 2D node. Mirrors `acacia_node::NodeDimension::D2 as u8`.
pub const DIMENSION_2D: u8 = 1;
/// Wire code for a 3D node. Mirrors `acacia_node::NodeDimension::D3 as u8`.
pub const DIMENSION_3D: u8 = 2;

/// Resolves an entity's node-dimension wire code, or `None` when the entity is
/// dead or carries no marker.
pub type NodeDimensionLookupFn = fn(&World, Entity) -> Option<u8>;

/// Decides whether a child of one dimension wire code may hang off a parent
/// of another.
pub type DimensionEdgeRuleFn = fn(child: u8, parent: u8) -> bool;

/// The node kind rules of one world, inserted by `acacia-node` when it sets
/// the world up. Every guard here reads them from the world it checks.
#[derive(Clone, Copy)]
pub struct NodeGuardHooks {
    pub dimension_lookup: NodeDimensionLookupFn,
    pub edge_rule: DimensionEdgeRuleFn,
}

impl Resource for NodeGuardHooks {}

fn hooks(world: &World) -> Option<NodeGuardHooks> {
    world.get_resource::<NodeGuardHooks>().map(|hooks| *hooks)
}

/// Resolve an entity's dimension wire code through the world's hooks. Returns
/// `None` when the world has no hooks or the entity carries no marker.
pub fn entity_dimension(world: &World, entity: Entity) -> Option<u8> {
    (hooks(world)?.dimension_lookup)(world, entity)
}

/// Whether inserting a transform component of `transform_dim` (`DIMENSION_2D` or
/// `DIMENSION_3D`) onto `entity` is permitted under the marker rules.
///
/// - No marker (raw entity, or no hooks in the world): allowed -- preserves the
///   pre-feature behavior for non-node ECS entities.
/// - General-marked: rejected. A general node carries no transform, forever.
/// - Dimensional marker that matches `transform_dim`: allowed (a half-built
///   dimensional node may still be receiving its own transform).
/// - Dimensional marker that disagrees: rejected (2D transform onto a 3D node
///   or vice versa).
pub fn transform_insert_allowed(world: &World, entity: Entity, transform_dim: u8) -> bool {
    match entity_dimension(world, entity) {
        None => true,
        Some(DIMENSION_GENERAL) => false,
        Some(marker) => marker == transform_dim,
    }
}

/// Whether making `parent` the parent of `child` satisfies the dimension edge
/// rule, evaluated through the markers by the world's [`NodeGuardHooks`].
///
/// If either entity carries no marker (raw ECS entity), or the world has no
/// hooks, the edge is allowed, preserving the pre-feature behavior for
/// non-node entities.
pub fn edge_allowed(world: &World, child: Entity, parent: Entity) -> bool {
    let Some(hooks) = hooks(world) else {
        return true;
    };
    let (Some(child_d), Some(parent_d)) = (
        (hooks.dimension_lookup)(world, child),
        (hooks.dimension_lookup)(world, parent),
    ) else {
        return true;
    };
    (hooks.edge_rule)(child_d, parent_d)
}

#[cfg(test)]
#[path = "tests/node_guard/mod.rs"]
pub(crate) mod tests;
