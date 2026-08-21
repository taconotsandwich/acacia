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
