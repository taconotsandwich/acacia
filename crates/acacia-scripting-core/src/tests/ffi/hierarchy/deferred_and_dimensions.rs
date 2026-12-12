#[test]
fn deferred_parent_reads_pending_set_and_remove() {
    use crate::script_commands::{
        begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred, take_commands,
    };

    let mut world = setup();
    enter_world(&mut world, |scope| {
        let parent = acacia_entity_create();
        let child = acacia_entity_create();

        enter_deferred();
        begin_script_overlay();

        assert_eq!(acacia_entity_set_parent(child, parent), StatusCode::Ok);
        assert_eq!(acacia_entity_get_parent(child), parent);
        scope.with_mut(|world| {
            assert!(
                world
                    .get_component::<acacia_ecs::hierarchy::Parent>(acacia_core::Entity::from(
                        child
                    ))
                    .is_none()
            );
        });

        assert_eq!(acacia_entity_remove_parent(child), StatusCode::Ok);
        assert_eq!(acacia_entity_get_parent(child), FfiEntity(0));

        end_script_overlay();
        exit_deferred();
        let _ = take_commands();
    })
    .expect("no world is bound");
}

// A test-local marker mirroring NodeDimension's wire codes, read back by an
// installed dimension-lookup hook (avoids a dependency cycle on acacia-node).
#[derive(Clone, Copy)]
struct TestDim(u8);
impl acacia_ecs::Component for TestDim {
    const CLONE: acacia_ecs::ComponentClone<Self> = acacia_ecs::ComponentClone::copy();

    fn name() -> &'static str {
        "TestDimHierarchy"
    }
}

fn setup_marked() -> World {
    let mut world = setup();
    world.register_component::<TestDim>("TestDimHierarchy");
    world.insert_resource(crate::node_guard_tests::test_hooks(|world, entity| {
        if !world.is_alive(entity) {
            return None;
        }
        world.get_component::<TestDim>(entity).map(|d| d.0)
    }));
    world
}

fn spawn_dim(world: &mut World, dim: u8) -> FfiEntity {
    let e = world.spawn();
    world.add_component(e, TestDim(dim));
    FfiEntity::from(e)
}

fn parent_of(world: &World, child: FfiEntity) -> Option<acacia_core::Entity> {
    world
        .get_component::<acacia_ecs::hierarchy::Parent>(acacia_core::Entity::from(child))
        .map(|p| p.0)
}

/// Immediate set_parent: a 3D child under a 2D parent is rejected with
/// DimensionMismatch and no edge is wired.
#[test]
fn immediate_set_parent_mismatched_dimensions_rejected() {
    let mut world = setup_marked();
    let child = enter_world(&mut world, |scope| {
        let parent = scope.with_mut(|world| spawn_dim(world, acacia_script_fields::node_guard::DIMENSION_2D));
        let child = scope.with_mut(|world| spawn_dim(world, acacia_script_fields::node_guard::DIMENSION_3D));

        assert_eq!(
            acacia_entity_set_parent(child, parent),
            StatusCode::DimensionMismatch
        );
        child
    })
    .expect("no world is bound");
    assert!(parent_of(&world, child).is_none(), "no edge must be wired");
}

/// Immediate set_parent: a dimensional child under a general parent is
/// wired; it becomes a transform root.
#[test]
fn immediate_set_parent_dimensional_under_general_allowed() {
    let mut world = setup_marked();
    let (child, parent) = enter_world(&mut world, |scope| {
        let parent = scope.with_mut(|world| spawn_dim(world, acacia_script_fields::node_guard::DIMENSION_GENERAL));
        let child = scope.with_mut(|world| spawn_dim(world, acacia_script_fields::node_guard::DIMENSION_3D));

        assert_eq!(acacia_entity_set_parent(child, parent), StatusCode::Ok);
        (child, parent)
    })
    .expect("no world is bound");
    assert_eq!(
        parent_of(&world, child),
        Some(acacia_core::Entity::from(parent))
    );
}

/// Immediate set_parent happy paths: same-dimension, and general-under-3D.
#[test]
fn immediate_set_parent_valid_edges_allowed() {
    let mut world = setup_marked();
    let (d3_child, d3_parent, general_child) = enter_world(&mut world, |scope| {
        let d3_parent = scope.with_mut(|world| spawn_dim(world, acacia_script_fields::node_guard::DIMENSION_3D));
        let d3_child = scope.with_mut(|world| spawn_dim(world, acacia_script_fields::node_guard::DIMENSION_3D));
        assert_eq!(
            acacia_entity_set_parent(d3_child, d3_parent),
            StatusCode::Ok
        );

        let general_child =
            scope.with_mut(|world| spawn_dim(world, acacia_script_fields::node_guard::DIMENSION_GENERAL));
        assert_eq!(
            acacia_entity_set_parent(general_child, d3_parent),
            StatusCode::Ok
        );

        (d3_child, d3_parent, general_child)
    })
    .expect("no world is bound");
    assert_eq!(
        parent_of(&world, d3_child),
        Some(acacia_core::Entity::from(d3_parent))
    );
    assert_eq!(
        parent_of(&world, general_child),
        Some(acacia_core::Entity::from(d3_parent))
    );
}

/// Deferred set_parent rejects a mismatched edge up front and enqueues nothing.
#[test]
fn deferred_set_parent_mismatched_dimensions_rejected() {
    use crate::script_commands::{
        begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred, take_commands,
    };

    let mut world = setup_marked();
    enter_world(&mut world, |scope| {
        let parent = scope.with_mut(|world| spawn_dim(world, acacia_script_fields::node_guard::DIMENSION_2D));
        let child = scope.with_mut(|world| spawn_dim(world, acacia_script_fields::node_guard::DIMENSION_3D));

        enter_deferred();
        begin_script_overlay();

        assert_eq!(
            acacia_entity_set_parent(child, parent),
            StatusCode::DimensionMismatch
        );
        assert_eq!(
            acacia_entity_get_parent(child),
            FfiEntity(0),
            "no overlay parent recorded for a rejected edge"
        );

        end_script_overlay();
        exit_deferred();
        assert!(
            take_commands().is_empty(),
            "a rejected deferred set_parent must not enqueue"
        );
    })
    .expect("no world is bound");
}
