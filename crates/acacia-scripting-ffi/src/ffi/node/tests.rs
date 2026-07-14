use super::*;
use acacia_ecs::tags::{GameTag, Name};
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

/// Create a 3D node through the FFI export under test, asserting it succeeds.
fn create_3d_node_ffi() -> FfiEntity {
    acacia_node_create_with_dimension(acacia_node::NodeDimension::D3.as_u8())
}

fn add_loaded_graph(world: &mut World) -> (FfiEntity, FfiEntity, uuid::Uuid) {
    let root = acacia_node::create_node(world, acacia_node::NodeDimension::D3);
    let child = acacia_node::create_node(world, acacia_node::NodeDimension::D3);
    world.set_parent(child, root);

    let node_id = uuid::Uuid::new_v4();
    world.register_component::<LoadedNodeOwner>("LoadedNodeOwner");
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

/// Cloning a 3D node under a general parent is rejected (general parents
/// accept only general children).
#[test]
fn node_clone_dimensional_under_general_rejected() {
    let mut world = setup_node_world();
    let source = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    let parent = acacia_node::create_node(&mut world, acacia_node::NodeDimension::General);
    let before = world.alive_count();
    assert!(set_world_ptr(&mut world as *mut World));

    let (status, _out) = clone_under(FfiEntity::from(source), FfiEntity::from(parent));
    clear_world_ptr();

    assert_eq!(status, StatusCode::DimensionMismatch);
    assert_eq!(world.alive_count(), before);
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
        .copied()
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

#[test]
fn node_find_by_name_skips_raw_entities() {
    let mut world = setup_node_world();
    let raw = world.spawn();
    world.add_component(raw, Name::new("Target"));
    assert!(set_world_ptr(&mut world as *mut World));
    let node = create_3d_node_ffi();
    let node_entity = acacia_core::Entity::from(node);
    world.add_component(node_entity, Name::new("Target"));

    let found = unsafe { acacia_node_find_by_name(b"Target".as_ptr(), 6) };

    assert_eq!(found, node);
    clear_world_ptr();
}

#[test]
fn node_find_by_name_rejects_invalid_search_text() {
    assert_eq!(
        unsafe { acacia_node_find_by_name(std::ptr::null(), 0) },
        FfiEntity(0)
    );
    assert_eq!(
        unsafe { acacia_node_find_by_name(b" ".as_ptr(), 1) },
        FfiEntity(0)
    );
}

#[test]
fn node_find_by_tag_skips_raw_entities() {
    let mut world = setup_node_world();
    let raw = world.spawn();
    world.add_component(raw, GameTag::new("Enemy"));
    assert!(set_world_ptr(&mut world as *mut World));
    let node = create_3d_node_ffi();
    let node_entity = acacia_core::Entity::from(node);
    world.add_component(node_entity, GameTag::new("Enemy"));

    let mut out = [FfiEntity(0); 1];
    let count = unsafe { acacia_node_find_by_tag(b"Enemy".as_ptr(), 5, out.as_mut_ptr(), 1) };

    assert_eq!(count, 1);
    assert_eq!(out[0], node);
    clear_world_ptr();
}

#[test]
fn node_find_by_tag_rejects_invalid_search_text_and_buffer_shape() {
    let mut out = [FfiEntity(0); 1];
    assert_eq!(
        unsafe { acacia_node_find_by_tag(std::ptr::null(), 0, out.as_mut_ptr(), 1) },
        0
    );
    assert_eq!(
        unsafe { acacia_node_find_by_tag(b" ".as_ptr(), 1, out.as_mut_ptr(), 1) },
        0
    );
    assert_eq!(
        unsafe { acacia_node_find_by_tag(b"Enemy".as_ptr(), 5, out.as_mut_ptr(), -1) },
        0
    );
}

#[test]
fn node_groups_reject_blank_group_names() {
    let mut world = setup_node_world();
    let node = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    assert!(set_world_ptr(&mut world as *mut World));

    assert_eq!(
        unsafe { acacia_node_group_add(FfiEntity::from(node), b" ".as_ptr(), 1) },
        StatusCode::InvalidArgument
    );
    assert_eq!(
        unsafe { acacia_node_group_remove(FfiEntity::from(node), b" ".as_ptr(), 1) },
        StatusCode::InvalidArgument
    );
    assert_eq!(
        unsafe { acacia_node_group_contains(FfiEntity::from(node), b" ".as_ptr(), 1) },
        FfiBool::FALSE
    );
    assert_eq!(
        unsafe { acacia_node_find_by_group(b" ".as_ptr(), 1, std::ptr::null_mut(), 0) },
        0
    );

    clear_world_ptr();
}

#[test]
fn node_find_by_group_batch_counts_and_writes_fixed_stride() {
    let mut world = setup_node_world();
    let enemy_a = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    let enemy_b = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    let ally = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    let raw = world.spawn();
    assert!(set_world_ptr(&mut world as *mut World));

    assert_eq!(
        unsafe { acacia_node_group_add(FfiEntity::from(enemy_a), b"Enemy".as_ptr(), 5) },
        StatusCode::Ok
    );
    assert_eq!(
        unsafe { acacia_node_group_add(FfiEntity::from(enemy_b), b"Enemy".as_ptr(), 5) },
        StatusCode::Ok
    );
    assert_eq!(
        unsafe { acacia_node_group_add(FfiEntity::from(ally), b"Ally".as_ptr(), 4) },
        StatusCode::Ok
    );
    world.add_component(raw, NodeGroups(vec!["Enemy".to_string()]));

    let group_bytes = b"EnemyAllyEnemy";
    let offsets = [0, 5, 9];
    let lengths = [5, 4, 5];
    let mut out = [FfiEntity(0); 6];
    let mut counts = [0; 3];

    let status = unsafe {
        acacia_node_find_by_group_batch(
            group_bytes.as_ptr(),
            group_bytes.len() as i32,
            offsets.as_ptr(),
            lengths.as_ptr(),
            out.as_mut_ptr(),
            counts.as_mut_ptr(),
            2,
            3,
        )
    };

    assert_eq!(status, StatusCode::Ok);
    assert_eq!(counts, [2, 1, 2]);
    assert_eq!(
        &out[0..2],
        &[FfiEntity::from(enemy_a), FfiEntity::from(enemy_b)]
    );
    assert_eq!(out[2], FfiEntity::from(ally));
    assert_eq!(
        &out[4..6],
        &[FfiEntity::from(enemy_a), FfiEntity::from(enemy_b)]
    );
    clear_world_ptr();
}

#[test]
fn node_find_by_group_batch_supports_count_only() {
    let mut world = setup_node_world();
    let enemy_a = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    let enemy_b = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    assert!(set_world_ptr(&mut world as *mut World));

    assert_eq!(
        unsafe { acacia_node_group_add(FfiEntity::from(enemy_a), b"Enemy".as_ptr(), 5) },
        StatusCode::Ok
    );
    assert_eq!(
        unsafe { acacia_node_group_add(FfiEntity::from(enemy_b), b"Enemy".as_ptr(), 5) },
        StatusCode::Ok
    );

    let group_bytes = b"EnemyGhost";
    let offsets = [0, 5];
    let lengths = [5, 5];
    let mut counts = [0; 2];
    let status = unsafe {
        acacia_node_find_by_group_batch(
            group_bytes.as_ptr(),
            group_bytes.len() as i32,
            offsets.as_ptr(),
            lengths.as_ptr(),
            std::ptr::null_mut(),
            counts.as_mut_ptr(),
            0,
            2,
        )
    };

    assert_eq!(status, StatusCode::Ok);
    assert_eq!(counts, [2, 0]);
    clear_world_ptr();
}

#[test]
fn node_find_by_group_batch_reports_total_count_when_truncated() {
    let mut world = setup_node_world();
    let enemy_a = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    let enemy_b = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    assert!(set_world_ptr(&mut world as *mut World));

    assert_eq!(
        unsafe { acacia_node_group_add(FfiEntity::from(enemy_a), b"Enemy".as_ptr(), 5) },
        StatusCode::Ok
    );
    assert_eq!(
        unsafe { acacia_node_group_add(FfiEntity::from(enemy_b), b"Enemy".as_ptr(), 5) },
        StatusCode::Ok
    );

    let mut out = [FfiEntity(0); 1];
    let mut counts = [0; 1];
    let status = unsafe {
        acacia_node_find_by_group_batch(
            b"Enemy".as_ptr(),
            5,
            [0].as_ptr(),
            [5].as_ptr(),
            out.as_mut_ptr(),
            counts.as_mut_ptr(),
            1,
            1,
        )
    };

    assert_eq!(status, StatusCode::Ok);
    assert_eq!(counts, [2]);
    assert_eq!(out[0], FfiEntity::from(enemy_a));
    clear_world_ptr();
}

#[test]
fn node_find_by_group_batch_rejects_invalid_inputs() {
    let mut world = setup_node_world();
    assert!(set_world_ptr(&mut world as *mut World));

    let offsets = [0];
    let lengths = [5];
    let mut counts = [0; 1];
    let mut out = [FfiEntity(0); 1];

    assert_eq!(
        unsafe {
            acacia_node_find_by_group_batch(
                std::ptr::null(),
                5,
                offsets.as_ptr(),
                lengths.as_ptr(),
                out.as_mut_ptr(),
                counts.as_mut_ptr(),
                1,
                1,
            )
        },
        StatusCode::InvalidArgument
    );
    assert_eq!(
        unsafe {
            acacia_node_find_by_group_batch(
                b"Enemy".as_ptr(),
                5,
                offsets.as_ptr(),
                lengths.as_ptr(),
                out.as_mut_ptr(),
                std::ptr::null_mut(),
                1,
                1,
            )
        },
        StatusCode::InvalidArgument
    );
    assert_eq!(
        unsafe {
            acacia_node_find_by_group_batch(
                b"Enemy".as_ptr(),
                5,
                offsets.as_ptr(),
                lengths.as_ptr(),
                std::ptr::null_mut(),
                counts.as_mut_ptr(),
                1,
                1,
            )
        },
        StatusCode::InvalidArgument
    );
    assert_eq!(
        unsafe {
            acacia_node_find_by_group_batch(
                b"Enemy".as_ptr(),
                5,
                offsets.as_ptr(),
                lengths.as_ptr(),
                out.as_mut_ptr(),
                counts.as_mut_ptr(),
                -1,
                1,
            )
        },
        StatusCode::InvalidArgument
    );
    assert_eq!(
        unsafe {
            acacia_node_find_by_group_batch(
                b" ".as_ptr(),
                1,
                [0].as_ptr(),
                [1].as_ptr(),
                out.as_mut_ptr(),
                counts.as_mut_ptr(),
                1,
                1,
            )
        },
        StatusCode::InvalidArgument
    );

    clear_world_ptr();
}

#[test]
fn node_find_by_id_rejects_empty_id_before_world_access() {
    clear_world_ptr();
    let mut out = FfiEntity(0);
    let empty = uuid::Uuid::nil();

    let status = unsafe { acacia_node_find_by_id(empty.as_bytes().as_ptr(), &mut out) };

    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn node_load_null_ptr_returns_invalid_argument() {
    let mut root = FfiEntity(0);
    let mut out = [0u8; 16];
    let status = unsafe { acacia_node_load(std::ptr::null(), 0, &mut root, out.as_mut_ptr()) };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn node_load_negative_len_returns_invalid_argument() {
    let path = "test";
    let mut root = FfiEntity(0);
    let mut out = [0u8; 16];
    let status = unsafe { acacia_node_load(path.as_ptr(), -1, &mut root, out.as_mut_ptr()) };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn node_load_blank_path_returns_invalid_argument() {
    let path = " ";
    let mut root = FfiEntity(0);
    let mut out = [0u8; 16];
    let status = unsafe {
        acacia_node_load(
            path.as_ptr(),
            path.len() as i32,
            &mut root,
            out.as_mut_ptr(),
        )
    };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn node_load_null_out_returns_invalid_argument() {
    let path = "test.acacia";
    let status = unsafe {
        acacia_node_load(
            path.as_ptr(),
            path.len() as i32,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn node_load_valid_returns_error_without_world() {
    let path = "Nodes/Main.acacia";
    let mut root = FfiEntity(0);
    let mut out = [0u8; 16];
    let status = unsafe {
        acacia_node_load(
            path.as_ptr(),
            path.len() as i32,
            &mut root,
            out.as_mut_ptr(),
        )
    };
    assert_eq!(status, StatusCode::InternalError);
}

#[test]
fn node_load_async_null_returns_zero() {
    let handle = unsafe { acacia_node_load_async(std::ptr::null(), 0) };
    assert_eq!(handle, 0);
}

#[test]
fn node_load_async_negative_len_returns_zero() {
    let path = "test";
    let handle = unsafe { acacia_node_load_async(path.as_ptr(), -1) };
    assert_eq!(handle, 0);
}

#[test]
fn node_load_async_blank_path_returns_zero() {
    let path = " ";
    let handle = unsafe { acacia_node_load_async(path.as_ptr(), path.len() as i32) };
    assert_eq!(handle, 0);
}

#[test]
fn node_load_async_valid_returns_zero_without_world() {
    let path = "Nodes/Main.acacia";
    let handle = unsafe { acacia_node_load_async(path.as_ptr(), path.len() as i32) };
    assert_eq!(handle, 0);
}

#[test]
fn node_unload_null_returns_invalid_argument() {
    let status = unsafe { acacia_node_unload(std::ptr::null()) };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn node_unload_empty_id_returns_invalid_argument() {
    let id = uuid::Uuid::nil();
    let status = unsafe { acacia_node_unload(id.as_bytes().as_ptr()) };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn node_unload_without_world_returns_error() {
    let id = uuid::Uuid::new_v4();
    let status = unsafe { acacia_node_unload(id.as_bytes().as_ptr()) };
    assert_eq!(status, StatusCode::InternalError);
}

#[test]
fn node_get_loaded_count_without_world() {
    let count = acacia_node_get_loaded_count();
    assert_eq!(count, 0);
}

#[test]
fn node_get_loaded_ids_null_returns_negative() {
    let count = unsafe { acacia_node_get_loaded_ids(std::ptr::null_mut(), 16) };
    assert_eq!(count, -1);
}

#[test]
fn node_load_get_node_id_invalid_handle() {
    let mut out = [0u8; 16];
    let status = unsafe { acacia_node_load_get_node_id(99999, out.as_mut_ptr()) };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn node_load_get_node_id_null_out() {
    let status = unsafe { acacia_node_load_get_node_id(99999, std::ptr::null_mut()) };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn node_load_progress_invalid_handle() {
    let progress = acacia_node_load_progress(99999);
    assert_eq!(progress, 0.0);
}

#[test]
fn node_load_is_ready_invalid_handle() {
    let ready = acacia_node_load_is_ready(99999);
    assert_eq!(ready, 0);
}

#[test]
fn node_load_is_complete_invalid_handle() {
    let complete = acacia_node_load_is_complete(99999);
    assert_eq!(complete, 0);
}

#[test]
fn node_load_allow_activation_invalid_handle() {
    let status = acacia_node_load_allow_activation(99999);
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn node_load_cancel_invalid_handle() {
    let status = acacia_node_load_cancel(99999);
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn node_load_dispose_invalid_handle_returns_invalid_argument() {
    let status = acacia_node_load_dispose(99999);
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn node_clone_null_out_returns_invalid_argument() {
    use acacia_scripting_core::FfiEntity;
    let status = unsafe {
        acacia_node_clone(
            FfiEntity(1),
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
            std::ptr::null_mut(),
        )
    };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn node_clone_rejects_invalid_transform_before_world_access() {
    use acacia_scripting_core::FfiEntity;
    let mut out = FfiEntity(0);
    let status = unsafe {
        acacia_node_clone(
            FfiEntity(1),
            FfiEntity(0),
            0,
            f32::NAN,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            1.0,
            1,
            &mut out as *mut FfiEntity,
        )
    };
    assert_eq!(status, StatusCode::InvalidArgument);

    let status = unsafe {
        acacia_node_clone(
            FfiEntity(1),
            FfiEntity(0),
            0,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            1,
            &mut out as *mut FfiEntity,
        )
    };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn node_clone_without_world_returns_error() {
    use acacia_scripting_core::FfiEntity;
    let mut out = FfiEntity(0);
    let status = unsafe {
        acacia_node_clone(
            FfiEntity(1),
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
    assert_eq!(status, StatusCode::InternalError);
}
