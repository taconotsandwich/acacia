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
//! directly. Instead `acacia-node` installs two small read-only hooks at
//! runtime init. The lookup, `fn(&World, Entity) -> Option<u8>`, resolves an
//! entity's dimension to its wire code: `None` means the entity carries no
//! marker (a raw, non-node ECS entity), in which case every guard here
//! preserves the pre-feature behavior and allows the write. The edge rule,
//! `fn(u8, u8) -> bool`, is `acacia_node::validate_dimension_edge_kinds` over
//! wire codes, so the parent/child rule lives in that one function.

use core::sync::atomic::{AtomicUsize, Ordering};

use acacia_core::Entity;
use acacia_ecs::World;

/// Wire code for a general node (no transform of any kind). Mirrors
/// `acacia_node::NodeDimension::General as u8`.
pub const DIMENSION_GENERAL: u8 = 0;
/// Wire code for a 2D node. Mirrors `acacia_node::NodeDimension::D2 as u8`.
pub const DIMENSION_2D: u8 = 1;
/// Wire code for a 3D node. Mirrors `acacia_node::NodeDimension::D3 as u8`.
pub const DIMENSION_3D: u8 = 2;

/// Resolves an entity's node-dimension wire code, or `None` when the entity is
/// dead or carries no marker. Installed by `acacia-node` at runtime init.
pub type NodeDimensionLookupFn = fn(&World, Entity) -> Option<u8>;

/// Installed hook, stored as a raw `fn` pointer behind an atomic. `0` means no
/// hook is installed (unit-test contexts that never load `acacia-node`), and
/// every guard treats every entity as unmarked / allowed.
static DIMENSION_LOOKUP: AtomicUsize = AtomicUsize::new(0);

/// Decides whether a child of one dimension wire code may hang off a parent
/// of another. Installed by `acacia-node` at runtime init.
pub type DimensionEdgeRuleFn = fn(child: u8, parent: u8) -> bool;

/// Installed edge rule, stored like [`DIMENSION_LOOKUP`]. `0` means no rule is
/// installed, and every edge is allowed.
static DIMENSION_EDGE_RULE: AtomicUsize = AtomicUsize::new(0);

/// Install the dimension-lookup hook. Called once by `acacia-node` when its
/// runtime is set up. Idempotent: re-installing the same (or a new) hook just
/// overwrites the slot.
pub fn install_dimension_lookup(hook: NodeDimensionLookupFn) {
    DIMENSION_LOOKUP.store(hook as usize, Ordering::Release);
}

/// Install the parent/child edge rule. Called once by `acacia-node` when its
/// runtime is set up; re-installing overwrites the slot.
pub fn install_dimension_edge_rule(rule: DimensionEdgeRuleFn) {
    DIMENSION_EDGE_RULE.store(rule as usize, Ordering::Release);
}

/// Resolve an entity's dimension wire code through the installed hook. Returns
/// `None` when no hook is installed or the entity carries no marker.
pub fn entity_dimension(world: &World, entity: Entity) -> Option<u8> {
    let raw = DIMENSION_LOOKUP.load(Ordering::Acquire);
    if raw == 0 {
        return None;
    }
    // SAFETY: the slot only ever holds a `NodeDimensionLookupFn` written by
    // `install_dimension_lookup`, or 0 (handled above).
    let hook: NodeDimensionLookupFn =
        unsafe { core::mem::transmute::<usize, NodeDimensionLookupFn>(raw) };
    hook(world, entity)
}

/// Whether inserting a transform component of `transform_dim` (`DIMENSION_2D` or
/// `DIMENSION_3D`) onto `entity` is permitted under the marker rules.
///
/// - No marker (raw entity, or hook not installed): allowed -- preserves the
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
/// rule, evaluated through the markers by the installed
/// [`DimensionEdgeRuleFn`].
///
/// If either entity carries no marker (raw ECS entity / hook not installed), or
/// no rule is installed, the edge is allowed, preserving the pre-feature
/// behavior for non-node entities.
pub fn edge_allowed(world: &World, child: Entity, parent: Entity) -> bool {
    let (Some(child_d), Some(parent_d)) = (
        entity_dimension(world, child),
        entity_dimension(world, parent),
    ) else {
        return true;
    };
    let raw = DIMENSION_EDGE_RULE.load(Ordering::Acquire);
    if raw == 0 {
        return true;
    }
    // SAFETY: the slot only ever holds a `DimensionEdgeRuleFn` written by
    // `install_dimension_edge_rule`, or 0 (handled above).
    let rule: DimensionEdgeRuleFn =
        unsafe { core::mem::transmute::<usize, DimensionEdgeRuleFn>(raw) };
    rule(child_d, parent_d)
}

#[cfg(test)]
#[path = "tests/node_guard/mod.rs"]
pub(crate) mod tests;
