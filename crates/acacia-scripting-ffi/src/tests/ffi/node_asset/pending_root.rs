use super::{acacia_node_asset_instantiate, identity_transform, load_handle, spawn_options};
use crate::ffi::node::{
    acacia_node_clone, acacia_node_destroy, acacia_node_destroy_batch,
    acacia_node_destroy_deferred, acacia_node_get_id, acacia_node_is_node, acacia_node_tags_change,
    acacia_node_tags_match,
};
use acacia_core::Entity;
use acacia_ecs::disable::Disabled;
use acacia_ecs::World;
use acacia_scripting_core::ffi::active::acacia_entity_set_active;
use acacia_scripting_core::ffi::world_ptr::clear_world_ptr;
use acacia_scripting_core::script_commands::{flush_core_commands, DeferredWorldScope};
use acacia_scripting_core::{FfiBool, FfiEntity, StatusCode};

const TAG: &str = "spawned";
const DISABLED_ROOT: &str = "[node.components.\"acacia.core.Disabled\"]\n";

/// Load an asset whose general root has one general child, with `root_extra`
/// authored on the root's table. The world pointer remains set on return.
fn load_root_with_child(world: &mut World, root_extra: &str) -> u64 {
    let root = uuid::Uuid::new_v4();
    let toml = format!(
        r#"[node_file]
id = "{asset}"
name = "Pending Root"
format_version = 1

[[node]]
id = "{root}"
name = "Root"
dimension = "general"
{root_extra}
[[node]]
id = "{child}"
name = "Child"
parent = "{root}"
dimension = "general"
"#,
        asset = uuid::Uuid::new_v4(),
        child = uuid::Uuid::new_v4(),
    );
    acacia_node::ensure_node_runtime(world);
    world.insert_resource(acacia_ecs::TagRegistry::new([TAG]).unwrap());
    load_handle(world, &toml)
}

fn spawn(handle: u64) -> FfiEntity {
    let root = acacia_node_asset_instantiate(handle, spawn_options(identity_transform(), 0));
    assert_ne!(root, FfiEntity(0));
    root
}

fn only_child(world: &World, root: Entity) -> Entity {
    let children = world.get_component::<acacia_ecs::Children>(root).unwrap();
    assert_eq!(children.0.len(), 1);
    children.0[0]
}

fn has_tag(entity: FfiEntity) -> bool {
    unsafe { acacia_node_tags_match(entity, TAG.as_ptr(), TAG.len() as i32, 0, 0) == 1 }
}

fn clone_node(source: FfiEntity, parent: Option<FfiEntity>) -> (StatusCode, FfiEntity) {
    let mut out = FfiEntity(0);
    let status = unsafe {
        acacia_node_clone(
            source,
            parent.unwrap_or(FfiEntity(0)),
            u8::from(parent.is_some()),
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            1.0,
            0,
            &mut out,
        )
    };
    (status, out)
}

#[test]
fn destroy_of_a_pending_root_removes_the_whole_asset_at_the_flush() {
    clear_world_ptr();
    let mut world = World::new();
    let handle = load_root_with_child(&mut world, "");
    let scope = DeferredWorldScope::enter(&mut world);
    let root = spawn(handle);
    assert_eq!(acacia_node_destroy(root), StatusCode::Ok);
    scope.commit();
    assert_eq!(flush_core_commands(&mut world), StatusCode::Ok);
    assert!(!world.is_alive(root.into()));
    assert_eq!(world.alive_count(), 0);
    clear_world_ptr();
}

#[test]
fn batch_destroy_of_a_pending_root_removes_the_whole_asset_at_the_flush() {
    clear_world_ptr();
    let mut world = World::new();
    let handle = load_root_with_child(&mut world, "");
    let scope = DeferredWorldScope::enter(&mut world);
    let root = spawn(handle);
    let mut status = StatusCode::InvalidArgument;
    assert_eq!(
        unsafe { acacia_node_destroy_batch(&root, &mut status, 1) },
        StatusCode::Ok
    );
    assert_eq!(status, StatusCode::Ok);
    scope.commit();
    assert_eq!(flush_core_commands(&mut world), StatusCode::Ok);
    assert!(!world.is_alive(root.into()));
    assert_eq!(world.alive_count(), 0);
    clear_world_ptr();
}

#[test]
fn delayed_destroy_of_a_pending_root_times_the_spawned_subtree() {
    clear_world_ptr();
    let mut world = World::new();
    let handle = load_root_with_child(&mut world, "");
    let scope = DeferredWorldScope::enter(&mut world);
    let root = spawn(handle);
    assert_eq!(acacia_node_destroy_deferred(root, 0.5), StatusCode::Ok);
    scope.commit();
    assert_eq!(flush_core_commands(&mut world), StatusCode::Ok);
    let root = Entity::from(root);
    let child = only_child(&world, root);
    assert!(world.is_alive(root) && world.is_alive(child));
    world.tick_delayed_destroys(0.5);
    assert!(!world.is_alive(root));
    assert!(!world.is_alive(child));
    clear_world_ptr();
}

#[test]
fn tag_add_on_a_pending_root_applies_at_the_flush() {
    clear_world_ptr();
    let mut world = World::new();
    let handle = load_root_with_child(&mut world, "");
    let scope = DeferredWorldScope::enter(&mut world);
    let root = spawn(handle);
    assert_eq!(
        unsafe { acacia_node_tags_change(root, TAG.as_ptr(), TAG.len() as i32, 1) },
        StatusCode::Ok
    );
    assert!(!has_tag(root));
    scope.commit();
    assert!(!has_tag(root));
    assert_eq!(flush_core_commands(&mut world), StatusCode::Ok);
    assert!(has_tag(root));
    clear_world_ptr();
}

#[test]
fn identity_and_clone_of_a_pending_root_are_not_ready_until_the_flush() {
    clear_world_ptr();
    let mut world = World::new();
    let handle = load_root_with_child(&mut world, "");
    let live = FfiEntity::from(acacia_node::create_node(
        &mut world,
        acacia_node::NodeDimension::General,
    ));
    let mut id = [0u8; 16];
    let scope = DeferredWorldScope::enter(&mut world);
    let root = spawn(handle);
    assert_eq!(acacia_node_is_node(root), FfiBool::FALSE);
    assert_eq!(
        unsafe { acacia_node_get_id(root, id.as_mut_ptr()) },
        StatusCode::NotReady
    );
    assert_eq!(clone_node(root, None), (StatusCode::NotReady, FfiEntity(0)));
    assert_eq!(
        clone_node(live, Some(root)),
        (StatusCode::NotReady, FfiEntity(0))
    );
    scope.commit();
    // The refusal assigned no id to the reservation.
    assert_eq!(world.get_entity_id(root.into()), None);
    assert_eq!(flush_core_commands(&mut world), StatusCode::Ok);
    assert_eq!(
        unsafe { acacia_node_get_id(root, id.as_mut_ptr()) },
        StatusCode::Ok
    );
    assert_eq!(
        world.get_entity_id(root.into()),
        Some(uuid::Uuid::from_bytes(id))
    );
    clear_world_ptr();
}

#[test]
fn set_active_on_a_disabled_authored_pending_root_applies_at_the_flush() {
    clear_world_ptr();
    let mut world = World::new();
    let handle = load_root_with_child(&mut world, DISABLED_ROOT);
    let scope = DeferredWorldScope::enter(&mut world);
    let enabled = spawn(handle);
    let untouched = spawn(handle);
    assert_eq!(
        acacia_entity_set_active(enabled, FfiBool::TRUE),
        StatusCode::Ok
    );
    scope.commit();
    assert_eq!(flush_core_commands(&mut world), StatusCode::Ok);
    // The untouched copy shows the root is authored disabled.
    let untouched = Entity::from(untouched);
    assert!(world.get::<Disabled>(untouched).is_some());
    assert!(!world.is_active_in_hierarchy(only_child(&world, untouched)));
    let enabled = Entity::from(enabled);
    assert!(world.get::<Disabled>(enabled).is_none());
    assert!(world.is_active_in_hierarchy(only_child(&world, enabled)));
    clear_world_ptr();
}
