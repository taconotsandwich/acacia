use super::*;
use acacia_ecs::World;
use acacia_ecs::node_guard::NodeDimensionLookupFn;

// A test-local marker mirroring NodeDimension's repr(u8) so these unit tests
// can exercise the rule logic without depending on acacia-node (which would
// be a dependency cycle). The installed hook reads it back as a wire code.
#[derive(Clone, Copy)]
struct TestDim(u8);
impl acacia_ecs::Component for TestDim {
    const CLONE: acacia_ecs::ComponentClone<Self> = acacia_ecs::ComponentClone::copy();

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

/// Stand-in for `acacia_node::validate_dimension_edge_kinds`, which this crate
/// cannot name, for the tests that insert test hooks: a 2D and a 3D node never
/// parent each other.
pub(crate) fn stand_in_edge_rule(child: u8, parent: u8) -> bool {
    !matches!(
        (child, parent),
        (DIMENSION_2D, DIMENSION_3D) | (DIMENSION_3D, DIMENSION_2D)
    )
}

/// Hooks that read dimensions through `lookup` and decide edges with
/// [`stand_in_edge_rule`].
pub(crate) fn test_hooks(lookup: NodeDimensionLookupFn) -> NodeGuardHooks {
    NodeGuardHooks {
        dimension_lookup: lookup,
        edge_rule: stand_in_edge_rule,
        pending_dimension_lookup: None,
        on_set_parent: |_, _| {},
    }
}

fn fresh_world() -> World {
    let mut world = World::new();
    world.insert_resource(test_hooks(test_lookup));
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

/// The guard answers with the installed rule over the two markers, child
/// first: a general node parents and hangs off any kind, and a 2D and a 3D
/// node never parent each other.
#[test]
fn edge_allowed_asks_the_installed_rule() {
    let mut world = fresh_world();
    let general = spawn_dim(&mut world, DIMENSION_GENERAL);
    let general2 = spawn_dim(&mut world, DIMENSION_GENERAL);
    let d3 = spawn_dim(&mut world, DIMENSION_3D);
    let d3b = spawn_dim(&mut world, DIMENSION_3D);
    let d2 = spawn_dim(&mut world, DIMENSION_2D);

    assert!(edge_allowed(&world, general2, general));
    assert!(edge_allowed(&world, d3, general));
    assert!(edge_allowed(&world, d2, general));
    assert!(edge_allowed(&world, general, d3));
    assert!(edge_allowed(&world, general, d2));
    assert!(edge_allowed(&world, d3, d3b));
    assert!(!edge_allowed(&world, d3, d2));
    assert!(!edge_allowed(&world, d2, d3));
}

/// Each world answers with its own hooks: a world without them allows every
/// write while another world in the process holds hooks, and a world with a
/// different rule does not change what the first world answers.
#[test]
fn hooks_belong_to_the_world_that_holds_them() {
    fn refuse_every_edge(_child: u8, _parent: u8) -> bool {
        false
    }

    let mut guarded = fresh_world();
    let general = spawn_dim(&mut guarded, DIMENSION_GENERAL);
    let d3 = spawn_dim(&mut guarded, DIMENSION_3D);
    let d2 = spawn_dim(&mut guarded, DIMENSION_2D);
    assert!(!transform_insert_allowed(&guarded, general, DIMENSION_3D));
    assert!(!edge_allowed(&guarded, d3, d2));
    assert!(edge_allowed(&guarded, d3, general));

    let mut bare = World::new();
    bare.register_component::<TestDim>("TestDim");
    let bare_general = spawn_dim(&mut bare, DIMENSION_GENERAL);
    let bare_d3 = spawn_dim(&mut bare, DIMENSION_3D);
    let bare_d2 = spawn_dim(&mut bare, DIMENSION_2D);
    assert_eq!(entity_dimension(&bare, bare_d3), None);
    assert!(transform_insert_allowed(&bare, bare_general, DIMENSION_3D));
    assert!(edge_allowed(&bare, bare_d3, bare_d2));

    let mut strict = World::new();
    strict.insert_resource(NodeGuardHooks {
        dimension_lookup: test_lookup,
        edge_rule: refuse_every_edge,
        pending_dimension_lookup: None,
        on_set_parent: |_, _| {},
    });
    strict.register_component::<TestDim>("TestDim");
    let strict_d3 = spawn_dim(&mut strict, DIMENSION_3D);
    let strict_general = spawn_dim(&mut strict, DIMENSION_GENERAL);
    assert!(!edge_allowed(&strict, strict_d3, strict_general));
    assert!(edge_allowed(&guarded, d3, general));
}
