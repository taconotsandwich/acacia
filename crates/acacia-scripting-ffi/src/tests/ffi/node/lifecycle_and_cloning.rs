use super::*;
use acacia_ecs::tags::Name;
use acacia_ecs::World;
use acacia_node::LoadedNodeOwner;
use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};
use acacia_scripting_core::script_commands;
use acacia_scripting_core::{FfiBool, FfiEntity, StatusCode};

fn setup_node_world() -> World {
    clear_world_ptr();
    let mut world = World::new();
    acacia_node::register_node_runtime_components(&mut world);
    world.insert_resource(acacia_node::LoadedNodeRegistry::new());
    world
}

#[derive(acacia_ecs::Component)]
struct UnclonableNodeComponent;

/// Create a 3D node through the FFI export under test, asserting it succeeds.
fn create_3d_node_ffi() -> FfiEntity {
    acacia_node_create_with_dimension(acacia_node::NodeDimension::D3.as_u8())
}

fn add_loaded_graph(world: &mut World) -> (FfiEntity, FfiEntity, uuid::Uuid) {
    let root = acacia_node::create_node(world, acacia_node::NodeDimension::D3);
    let child = acacia_node::create_node(world, acacia_node::NodeDimension::D3);
    world.set_parent(child, root);

    let node_id = uuid::Uuid::new_v4();
    world.register_clonable_component::<LoadedNodeOwner>("LoadedNodeOwner");
    world.add_component(root, LoadedNodeOwner(node_id));
    world.add_component(child, LoadedNodeOwner(node_id));
    world
        .resource_mut::<acacia_node::LoadedNodeRegistry>()
        .register_node(acacia_node::LoadedNode {
            node_id,
            name: "Loaded".to_string(),
            path: "loaded.acacia".to_string(),
            root_entities: vec![root],
        });

    (FfiEntity::from(root), FfiEntity::from(child), node_id)
}

#[test]
fn node_create_without_world_returns_null_entity() {
    clear_world_ptr();
    let entity = create_3d_node_ffi();
    assert_eq!(entity, FfiEntity(0));
}

#[test]
fn node_create_marks_entity_as_node() {
    let mut world = setup_node_world();
    assert!(set_world_ptr(&mut world as *mut World));

    let entity = create_3d_node_ffi();

    assert_ne!(entity, FfiEntity(0));
    assert_eq!(acacia_node_is_node(entity), FfiBool::TRUE);
    clear_world_ptr();
}

#[test]
fn node_create_with_dimension_rejects_invalid_code() {
    let mut world = setup_node_world();
    assert!(set_world_ptr(&mut world as *mut World));

    let entity = acacia_node_create_with_dimension(99);

    assert_eq!(entity, FfiEntity(0));
    clear_world_ptr();
}

#[test]
fn node_is_node_rejects_raw_live_entity() {
    let mut world = setup_node_world();
    let raw = world.spawn();
    assert!(set_world_ptr(&mut world as *mut World));

    assert_eq!(acacia_node_is_node(FfiEntity::from(raw)), FfiBool::FALSE);
    clear_world_ptr();
}

#[test]
fn node_get_loaded_root_id_only_accepts_loaded_root() {
    let mut world = setup_node_world();
    let (root, child, node_id) = add_loaded_graph(&mut world);
    assert!(set_world_ptr(&mut world as *mut World));

    let mut out = [0u8; 16];
    let root_status = unsafe { acacia_node_get_loaded_root_id(root, out.as_mut_ptr()) };
    let child_status = unsafe { acacia_node_get_loaded_root_id(child, out.as_mut_ptr()) };

    assert_eq!(root_status, StatusCode::Ok);
    assert_eq!(&out, node_id.as_bytes());
    assert_eq!(child_status, StatusCode::ComponentNotFound);
    assert_eq!(acacia_node_is_loaded_root(root), FfiBool::TRUE);
    assert_eq!(acacia_node_is_loaded_root(child), FfiBool::FALSE);
    clear_world_ptr();
}

#[test]
fn node_unload_rejects_duplicate_request() {
    let mut world = setup_node_world();
    let (_root, _child, node_id) = add_loaded_graph(&mut world);
    assert!(set_world_ptr(&mut world as *mut World));

    let first = unsafe { acacia_node_unload(node_id.as_bytes().as_ptr()) };
    let second = unsafe { acacia_node_unload(node_id.as_bytes().as_ptr()) };

    assert_eq!(first, StatusCode::Ok);
    assert_eq!(second, StatusCode::InvalidArgument);
    clear_world_ptr();
}

#[test]
fn node_destroy_recursive_destroys_children() {
    let mut world = setup_node_world();
    let root = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    let child = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    world.set_parent(child, root);
    assert!(set_world_ptr(&mut world as *mut World));

    let status = acacia_node_destroy(FfiEntity::from(root));
    clear_world_ptr();

    assert_eq!(status, StatusCode::Ok);
    assert!(!world.is_alive(root));
    assert!(!world.is_alive(child));
}

#[test]
fn node_destroy_defers_recursive_despawn_during_script_dispatch() {
    let mut world = setup_node_world();
    let root = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    let child = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    world.set_parent(child, root);
    assert!(set_world_ptr(&mut world as *mut World));

    script_commands::enter_deferred();
    let status = acacia_node_destroy(FfiEntity::from(root));

    assert_eq!(status, StatusCode::Ok);
    assert!(world.is_alive(root));
    assert!(world.is_alive(child));

    script_commands::exit_deferred();
    clear_world_ptr();
    script_commands::flush_core_commands(&mut world);

    assert!(!world.is_alive(root));
    assert!(!world.is_alive(child));
}

#[test]
fn node_destroy_rejects_raw_entity() {
    let mut world = setup_node_world();
    let raw = world.spawn();
    assert!(set_world_ptr(&mut world as *mut World));

    let status = acacia_node_destroy(FfiEntity::from(raw));
    clear_world_ptr();

    assert_eq!(status, StatusCode::InvalidArgument);
    assert!(world.is_alive(raw));
}

#[test]
fn node_destroy_rejects_loaded_root() {
    let mut world = setup_node_world();
    let (root, _child, _node_id) = add_loaded_graph(&mut world);
    assert!(set_world_ptr(&mut world as *mut World));

    let status = acacia_node_destroy(root);
    clear_world_ptr();

    assert_eq!(status, StatusCode::InvalidArgument);
    assert!(world.is_alive(acacia_core::Entity::from(root)));
}

#[test]
fn node_destroy_batch_recursively_destroys_nodes() {
    let mut world = setup_node_world();
    let first = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    let first_child = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    let second = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    world.set_parent(first_child, first);
    assert!(set_world_ptr(&mut world as *mut World));

    let entities = [FfiEntity::from(first), FfiEntity::from(second)];
    let mut statuses = [StatusCode::InternalError; 2];
    let status = unsafe { acacia_node_destroy_batch(entities.as_ptr(), statuses.as_mut_ptr(), 2) };
    clear_world_ptr();

    assert_eq!(status, StatusCode::Ok);
    assert_eq!(statuses, [StatusCode::Ok, StatusCode::Ok]);
    assert!(!world.is_alive(first));
    assert!(!world.is_alive(first_child));
    assert!(!world.is_alive(second));
}

#[test]
fn node_destroy_batch_defers_recursive_despawns_during_script_dispatch() {
    let mut world = setup_node_world();
    let first = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    let first_child = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    let second = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    let second_child = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    world.set_parent(first_child, first);
    world.set_parent(second_child, second);
    assert!(set_world_ptr(&mut world as *mut World));

    let entities = [FfiEntity::from(first), FfiEntity::from(second)];
    let mut statuses = [StatusCode::InternalError; 2];
    script_commands::enter_deferred();
    let status = unsafe {
        acacia_node_destroy_batch(entities.as_ptr(), statuses.as_mut_ptr(), entities.len())
    };

    assert_eq!(status, StatusCode::Ok);
    assert_eq!(statuses, [StatusCode::Ok, StatusCode::Ok]);
    assert!(world.is_alive(first));
    assert!(world.is_alive(first_child));
    assert!(world.is_alive(second));
    assert!(world.is_alive(second_child));

    script_commands::exit_deferred();
    clear_world_ptr();
    script_commands::flush_core_commands(&mut world);

    assert!(!world.is_alive(first));
    assert!(!world.is_alive(first_child));
    assert!(!world.is_alive(second));
    assert!(!world.is_alive(second_child));
}

#[test]
fn node_destroy_batch_reports_partial_statuses() {
    let mut world = setup_node_world();
    let node = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    let raw = world.spawn();
    let dead = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    world.despawn(dead);
    let (loaded_root, _child, _node_id) = add_loaded_graph(&mut world);
    assert!(set_world_ptr(&mut world as *mut World));

    let entities = [
        FfiEntity::from(node),
        FfiEntity::from(raw),
        FfiEntity::from(dead),
        loaded_root,
    ];
    let mut statuses = [StatusCode::Ok; 4];
    let status = unsafe {
        acacia_node_destroy_batch(entities.as_ptr(), statuses.as_mut_ptr(), entities.len())
    };
    clear_world_ptr();

    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(
        statuses,
        [
            StatusCode::Ok,
            StatusCode::InvalidArgument,
            StatusCode::EntityDead,
            StatusCode::InvalidArgument,
        ]
    );
    assert!(!world.is_alive(node));
    assert!(world.is_alive(raw));
    assert!(world.is_alive(acacia_core::Entity::from(loaded_root)));
}

#[test]
fn node_destroy_batch_validates_pointer_and_world() {
    clear_world_ptr();
    assert_eq!(
        unsafe { acacia_node_destroy_batch(std::ptr::null(), std::ptr::null_mut(), 0) },
        StatusCode::Ok
    );
    let mut statuses = [StatusCode::Ok];
    assert_eq!(
        unsafe { acacia_node_destroy_batch(std::ptr::null(), statuses.as_mut_ptr(), 1) },
        StatusCode::InvalidArgument
    );
    let entities = [FfiEntity(1)];
    assert_eq!(
        unsafe { acacia_node_destroy_batch(entities.as_ptr(), statuses.as_mut_ptr(), 1) },
        StatusCode::InternalError
    );
    assert_eq!(statuses[0], StatusCode::InvalidArgument);
}

#[test]
fn node_destroy_deferred_schedules_current_subtree() {
    let mut world = setup_node_world();
    let root = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    let child = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    world.set_parent(child, root);
    assert!(set_world_ptr(&mut world as *mut World));

    let status = acacia_node_destroy_deferred(FfiEntity::from(root), 0.25);
    assert_eq!(status, StatusCode::Ok);
    assert!(world.is_alive(root));
    assert!(world.is_alive(child));

    world.tick_delayed_destroys(0.25);
    clear_world_ptr();

    assert!(!world.is_alive(root));
    assert!(!world.is_alive(child));
}

#[test]
fn zero_delay_node_destroy_defers_subtree_during_script_dispatch() {
    let mut world = setup_node_world();
    let root = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    let child = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    world.set_parent(child, root);
    assert!(set_world_ptr(&mut world as *mut World));

    script_commands::enter_deferred();
    let status = acacia_node_destroy_deferred(FfiEntity::from(root), 0.0);

    assert_eq!(status, StatusCode::Ok);
    assert!(world.is_alive(root));
    assert!(world.is_alive(child));

    script_commands::exit_deferred();
    clear_world_ptr();
    script_commands::flush_core_commands(&mut world);

    assert!(!world.is_alive(root));
    assert!(!world.is_alive(child));
}

#[test]
fn node_destroy_deferred_rejects_invalid_delay_before_world_access() {
    clear_world_ptr();

    assert_eq!(
        acacia_node_destroy_deferred(FfiEntity(1), f32::NAN),
        StatusCode::InvalidArgument
    );
    assert_eq!(
        acacia_node_destroy_deferred(FfiEntity(1), -0.01),
        StatusCode::InvalidArgument
    );
}

#[test]
fn node_clone_strips_loaded_owner_from_clone() {
    let mut world = setup_node_world();
    let (root, _child, _node_id) = add_loaded_graph(&mut world);
    assert!(set_world_ptr(&mut world as *mut World));

    let mut out = FfiEntity(0);
    let status = unsafe {
        acacia_node_clone(
            root,
            FfiEntity(0),
            0,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            1.0,
            0,
            &mut out as *mut FfiEntity,
        )
    };
    clear_world_ptr();

    assert_eq!(status, StatusCode::Ok);
    let cloned = acacia_core::Entity::from(out);
    assert!(acacia_node::is_node_entity(&world, cloned));
    assert!(world.get_component::<LoadedNodeOwner>(cloned).is_none());
    assert!(acacia_node::loaded_node_id_for_root(&world, cloned).is_none());

    let cloned_child = world
        .get_component::<acacia_ecs::hierarchy::Children>(cloned)
        .and_then(|children| children.0.first().copied())
        .expect("clone should preserve child hierarchy");
    assert!(world
        .get_component::<LoadedNodeOwner>(cloned_child)
        .is_none());
}

#[test]
fn node_clone_rejects_unclonable_nested_component_without_mutating_world() {
    let mut world = setup_node_world();
    world.register_component::<UnclonableNodeComponent>("UnclonableNodeComponent");
    let source = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    let child = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    world.add_component(child, UnclonableNodeComponent);
    world.set_parent(child, source);
    let before_entities = world.entities().collect::<Vec<_>>();
    let before_epoch = world.structural_epoch();
    assert!(set_world_ptr(&mut world as *mut World));

    let mut out = FfiEntity(0);
    let status = unsafe {
        acacia_node_clone(
            FfiEntity::from(source),
            FfiEntity(0),
            0,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            1.0,
            0,
            &mut out as *mut FfiEntity,
        )
    };
    let error = acacia_scripting_core::error_buffer::peek_last_error();
    clear_world_ptr();

    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(out, FfiEntity(0));
    assert!(error.contains("UnclonableNodeComponent"));
    assert!(error.contains("World::register_clonable_component"));
    assert_eq!(
        world.entities().collect::<Vec<_>>(),
        before_entities
    );
    assert_eq!(world.structural_epoch(), before_epoch);
}

fn clone_under(source: FfiEntity, parent: FfiEntity) -> (StatusCode, FfiEntity) {
    let mut out = FfiEntity(0);
    let status = unsafe {
        acacia_node_clone(
            source,
            parent,
            1, // has_parent
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            1.0,
            0, // has_transform_3d
            &mut out as *mut FfiEntity,
        )
    };
    (status, out)
}

/// Cloning a 3D node under a 2D parent is rejected with DimensionMismatch
/// and leaves no orphaned clone behind.
#[test]
fn node_clone_under_mismatched_parent_rejected_no_orphan() {
    let mut world = setup_node_world();
    let source = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    let parent = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D2);
    let before = world.alive_count();
    assert!(set_world_ptr(&mut world as *mut World));

    let (status, out) = clone_under(FfiEntity::from(source), FfiEntity::from(parent));
    clear_world_ptr();

    assert_eq!(status, StatusCode::DimensionMismatch);
    assert_eq!(out, FfiEntity(0), "no clone entity returned");
    assert_eq!(
        world.alive_count(),
        before,
        "a rejected clone must not leave an orphan entity"
    );
}

/// Cloning a 3D node under a general parent attaches the clone there: a
/// general node parents nodes of any kind.
#[test]
fn node_clone_dimensional_under_general_allowed() {
    let mut world = setup_node_world();
    let source = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    let parent = acacia_node::create_node(&mut world, acacia_node::NodeDimension::General);
    assert!(set_world_ptr(&mut world as *mut World));

    let (status, out) = clone_under(FfiEntity::from(source), FfiEntity::from(parent));
    clear_world_ptr();

    assert_eq!(status, StatusCode::Ok);
    let clone = acacia_core::Entity::from(out);
    assert_eq!(
        acacia_node::node_dimension(&world, clone),
        Some(acacia_node::NodeDimension::D3)
    );
    assert_eq!(
        world
            .get_component::<acacia_ecs::hierarchy::Parent>(clone)
            .map(|p| p.0),
        Some(parent)
    );
}

/// Cloning a 3D node under a 3D parent (same dimension) succeeds, and a
/// general node clones under any parent.
#[test]
fn node_clone_valid_edges_allowed() {
    let mut world = setup_node_world();
    let d3_source = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    let d3_parent = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    let general_source = acacia_node::create_node(&mut world, acacia_node::NodeDimension::General);
    assert!(set_world_ptr(&mut world as *mut World));

    let (d3_status, d3_out) = clone_under(FfiEntity::from(d3_source), FfiEntity::from(d3_parent));
    assert_eq!(d3_status, StatusCode::Ok);
    assert_ne!(d3_out, FfiEntity(0));

    // A general node clones under a 3D parent.
    let (general_status, general_out) =
        clone_under(FfiEntity::from(general_source), FfiEntity::from(d3_parent));
    assert_eq!(general_status, StatusCode::Ok);
    assert_ne!(general_out, FfiEntity(0));

    clear_world_ptr();
}

/// Cloning a 2D node (no 3D transform override) preserves the source's 2D
/// local transform on the clone. Pose plumbing is dimension-aware: the 3D
/// override path is never taken for a 2D root.
#[test]
fn node_clone_2d_preserves_2d_transform() {
    use acacia_ecs::transform2d::LocalTransform2D;
    use glam::Vec2;

    let mut world = setup_node_world();
    let source = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D2);
    let local = LocalTransform2D {
        position: Vec2::new(3.0, -7.0),
        rotation: 1.25,
        scale: Vec2::new(2.0, 0.5),
    };
    world.add_component(source, local);
    assert!(set_world_ptr(&mut world as *mut World));

    let mut out = FfiEntity(0);
    let status = unsafe {
        acacia_node_clone(
            FfiEntity::from(source),
            FfiEntity(0),
            0, // has_parent
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            1.0,
            0, // has_transform_3d: never set for a 2D clone
            &mut out as *mut FfiEntity,
        )
    };
    clear_world_ptr();

    assert_eq!(status, StatusCode::Ok);
    let cloned = acacia_core::Entity::from(out);
    assert_eq!(
        acacia_node::node_dimension(&world, cloned),
        Some(acacia_node::NodeDimension::D2)
    );
    let cloned_local = world
        .get_component::<LocalTransform2D>(cloned)
        .map(|transform| *transform)
        .expect("2D clone keeps its 2D local transform");
    assert_eq!(cloned_local, local);
    assert!(
        world
            .get_component::<acacia_ecs::transform3d::LocalTransform3D>(cloned)
            .is_none(),
        "a 2D clone carries no 3D transform"
    );
}

/// Cloning a general node yields a general clone with no transform component of
/// any kind -- there is no pose to clone or override.
#[test]
fn node_clone_general_has_no_transforms() {
    let mut world = setup_node_world();
    let source = acacia_node::create_node(&mut world, acacia_node::NodeDimension::General);
    assert!(set_world_ptr(&mut world as *mut World));

    let mut out = FfiEntity(0);
    let status = unsafe {
        acacia_node_clone(
            FfiEntity::from(source),
            FfiEntity(0),
            0,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            1.0,
            0,
            &mut out as *mut FfiEntity,
        )
    };
    clear_world_ptr();

    assert_eq!(status, StatusCode::Ok);
    let cloned = acacia_core::Entity::from(out);
    assert_eq!(
        acacia_node::node_dimension(&world, cloned),
        Some(acacia_node::NodeDimension::General)
    );
    assert!(
        world
            .get_component::<acacia_ecs::transform3d::LocalTransform3D>(cloned)
            .is_none(),
        "a general clone carries no 3D transform"
    );
    assert!(
        world
            .get_component::<acacia_ecs::transform2d::LocalTransform2D>(cloned)
            .is_none(),
        "a general clone carries no 2D transform"
    );
}
