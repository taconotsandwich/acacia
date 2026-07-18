//! Marker-based dimension guard for the runtime write paths.
//!
//! The node-dimension marker (`acacia_node::NodeDimension`) is the authoritative
//! source of a node's kind (see `V1 node-dimensionality invariant`). Several runtime
//! write paths that live in this crate -- the deferred command flush and the
//! immediate FFI transform/parent setters -- must consult that marker before
//! inserting a transform component or wiring a parent edge, or they would
//! silently violate the kind contract (e.g. add a `LocalTransform3D` to a
//! general node that, by construction, must carry no transform forever).
//!
//! `acacia-scripting-core` sits *below* `acacia-node` in the dependency graph
//! (`acacia-node` depends on this crate), so it cannot name `NodeDimension`
//! directly. Instead `acacia-node` installs a small read-only hook at runtime
//! init that resolves an entity's dimension to its wire code. The hook is
//! `fn(&World, Entity) -> Option<u8>`: `None` means the entity carries no marker
//! (a raw, non-node ECS entity), in which case every guard here preserves the
//! pre-feature behavior and allows the write. The rule logic itself lives here,
//! once, next to the write paths it protects.

use std::sync::atomic::{AtomicUsize, Ordering};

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

/// Install the dimension-lookup hook. Called once by `acacia-node` when its
/// runtime is set up. Idempotent: re-installing the same (or a new) hook just
/// overwrites the slot.
pub fn install_dimension_lookup(hook: NodeDimensionLookupFn) {
    DIMENSION_LOOKUP.store(hook as usize, Ordering::Release);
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
        unsafe { std::mem::transmute::<usize, NodeDimensionLookupFn>(raw) };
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

/// Whether making `parent` the parent of `child` satisfies the strict v1
/// direct-edge dimension rules, evaluated through the markers.
///
/// Mirrors `acacia_node::validate_dimension_edge`:
/// - a general parent accepts only general children;
/// - a general child may hang off any parent;
/// - two dimensional nodes must share the same dimension.
///
/// If either entity carries no marker (raw ECS entity / hook not installed) the
/// edge is allowed, preserving the pre-feature behavior for non-node entities.
pub fn edge_allowed(world: &World, child: Entity, parent: Entity) -> bool {
    let (Some(child_d), Some(parent_d)) = (
        entity_dimension(world, child),
        entity_dimension(world, parent),
    ) else {
        return true;
    };
    match (parent_d, child_d) {
        (DIMENSION_GENERAL, c) => c == DIMENSION_GENERAL,
        (_, DIMENSION_GENERAL) => true,
        (p, c) => p == c,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_ecs::World;

    // A test-local marker mirroring NodeDimension's repr(u8) so these unit tests
    // can exercise the rule logic without depending on acacia-node (which would
    // be a dependency cycle). The installed hook reads it back as a wire code.
    #[derive(Clone, Copy)]
    struct TestDim(u8);
    impl acacia_ecs::Component for TestDim {
        fn name() -> &'static str {
            "TestDim"
        }
    }

    fn test_lookup(world: &World, entity: Entity) -> Option<u8> {
        if !world.is_alive(entity) {
            return None;
        }
        world.get_component::<TestDim>(entity).map(|d| d.0)
    }

    fn fresh_world() -> World {
        install_dimension_lookup(test_lookup);
        let mut world = World::new();
        world.register_component::<TestDim>("TestDim");
        world
    }

    fn spawn_dim(world: &mut World, dim: u8) -> Entity {
        let e = world.spawn();
        world.add_component(e, TestDim(dim));
        e
    }

    #[test]
    fn unmarked_entity_allows_everything() {
        let mut world = fresh_world();
        let raw = world.spawn();
        let parent = spawn_dim(&mut world, DIMENSION_3D);
        assert!(transform_insert_allowed(&world, raw, DIMENSION_3D));
        assert!(transform_insert_allowed(&world, raw, DIMENSION_2D));
        // An unmarked child or parent leaves the edge unconstrained.
        assert!(edge_allowed(&world, raw, parent));
        assert!(edge_allowed(&world, parent, raw));
    }

    #[test]
    fn general_node_refuses_any_transform_insert() {
        let mut world = fresh_world();
        let general = spawn_dim(&mut world, DIMENSION_GENERAL);
        assert!(!transform_insert_allowed(&world, general, DIMENSION_3D));
        assert!(!transform_insert_allowed(&world, general, DIMENSION_2D));
    }

    #[test]
    fn dimensional_node_only_accepts_matching_transform() {
        let mut world = fresh_world();
        let d3 = spawn_dim(&mut world, DIMENSION_3D);
        let d2 = spawn_dim(&mut world, DIMENSION_2D);
        assert!(transform_insert_allowed(&world, d3, DIMENSION_3D));
        assert!(!transform_insert_allowed(&world, d3, DIMENSION_2D));
        assert!(transform_insert_allowed(&world, d2, DIMENSION_2D));
        assert!(!transform_insert_allowed(&world, d2, DIMENSION_3D));
    }

    #[test]
    fn edge_rules_match_strict_v1() {
        let mut world = fresh_world();
        let general = spawn_dim(&mut world, DIMENSION_GENERAL);
        let general2 = spawn_dim(&mut world, DIMENSION_GENERAL);
        let d3 = spawn_dim(&mut world, DIMENSION_3D);
        let d3b = spawn_dim(&mut world, DIMENSION_3D);
        let d2 = spawn_dim(&mut world, DIMENSION_2D);

        // general parent accepts only general children
        assert!(edge_allowed(&world, general2, general));
        assert!(!edge_allowed(&world, d3, general));
        assert!(!edge_allowed(&world, d2, general));
        // general child hangs off anything
        assert!(edge_allowed(&world, general, d3));
        assert!(edge_allowed(&world, general, d2));
        // dimensional nodes must match
        assert!(edge_allowed(&world, d3, d3b));
        assert!(!edge_allowed(&world, d3, d2));
        assert!(!edge_allowed(&world, d2, d3));
    }
}
