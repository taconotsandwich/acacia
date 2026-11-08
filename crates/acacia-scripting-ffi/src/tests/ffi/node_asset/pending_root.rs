use std::mem::MaybeUninit;

use super::{acacia_node_asset_instantiate, identity_transform, load_handle, spawn_options};
use crate::ffi::entity_ext::{acacia_entity_get_render_layers, acacia_entity_set_render_layers};
use crate::ffi::node::{
    acacia_node_clone, acacia_node_destroy, acacia_node_destroy_batch,
    acacia_node_destroy_deferred, acacia_node_get_id, acacia_node_is_node, acacia_node_tags_change,
    acacia_node_tags_match,
};
use acacia_core::Entity;
use acacia_ecs::RenderLayers;
use acacia_ecs::World;
use acacia_ecs::disable::Disabled;
use acacia_scripting_core::ffi::active::acacia_entity_set_active;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::script_commands::{
    DeferredCommandScope, DeferredWorldScope, begin_script_overlay, end_script_overlay,
    flush_core_commands,
};
use acacia_scripting_core::{FfiBool, FfiEntity, StatusCode};

const TAG: &str = "spawned";
const DISABLED_ROOT: &str = "[node.components.\"acacia.core.Disabled\"]\n";

/// Load an asset whose general root has one general child, with `root_extra`
/// authored on the root's table.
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

/// Run `body` with `world` bound under a deferred scope, then commit the scope.
fn in_deferred_scope<R>(world: &mut World, body: impl FnOnce() -> R) -> R {
    let mut scope = DeferredWorldScope::enter(world);
    let out = enter_world(scope.world(), |_| body()).expect("no world is bound");
    scope.commit();
    out
}

/// Run `body` with `world` bound.
fn bound<R>(world: &mut World, body: impl FnOnce() -> R) -> R {
    enter_world(world, |_| body()).expect("no world is bound")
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
    // SAFETY: `TAG` is a live UTF-8 string of `TAG.len()` bytes.
    unsafe { acacia_node_tags_match(entity, TAG.as_ptr(), TAG.len() as i32, 0, 0) == 1 }
}

fn clone_node(source: FfiEntity, parent: Option<FfiEntity>) -> (StatusCode, FfiEntity) {
    let mut out = MaybeUninit::new(FfiEntity(0));
    let status = acacia_node_clone(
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
        Some(&mut out),
    );
    // SAFETY: the slot starts initialized and the export only stores whole values.
    (status, unsafe { out.assume_init() })
}

#[test]
fn destroy_of_a_pending_root_removes_the_whole_asset_at_the_flush() {
    let mut world = World::new();
    let handle = load_root_with_child(&mut world, "");
    let root = in_deferred_scope(&mut world, || {
        let root = spawn(handle);
        assert_eq!(acacia_node_destroy(root), StatusCode::Ok);
        root
    });
    assert_eq!(flush_core_commands(&mut world), StatusCode::Ok);
    assert!(!world.is_alive(root.into()));
    assert_eq!(world.alive_count(), 0);
}

#[test]
fn batch_destroy_of_a_pending_root_removes_the_whole_asset_at_the_flush() {
    let mut world = World::new();
    let handle = load_root_with_child(&mut world, "");
    let root = in_deferred_scope(&mut world, || {
        let root = spawn(handle);
        let mut status = StatusCode::InvalidArgument;
        assert_eq!(
            // SAFETY: `&root` is one live `FfiEntity` on this frame and `&mut status` one distinct,
            // writable `StatusCode`, so with `count` 1 both meet `acacia_node_destroy_batch`'s
            // readable-entities and writable-statuses contract.
            unsafe { acacia_node_destroy_batch(&root, &mut status, 1) },
            StatusCode::Ok
        );
        assert_eq!(status, StatusCode::Ok);
        root
    });
    assert_eq!(flush_core_commands(&mut world), StatusCode::Ok);
    assert!(!world.is_alive(root.into()));
    assert_eq!(world.alive_count(), 0);
}

#[test]
fn delayed_destroy_of_a_pending_root_times_the_spawned_subtree() {
    let mut world = World::new();
    let handle = load_root_with_child(&mut world, "");
    let root = in_deferred_scope(&mut world, || {
        let root = spawn(handle);
        assert_eq!(acacia_node_destroy_deferred(root, 0.5), StatusCode::Ok);
        root
    });
    assert_eq!(flush_core_commands(&mut world), StatusCode::Ok);
    let root = Entity::from(root);
    let child = only_child(&world, root);
    assert!(world.is_alive(root) && world.is_alive(child));
    world.tick_delayed_destroys(0.5);
    assert!(!world.is_alive(root));
    assert!(!world.is_alive(child));
}

#[test]
fn tag_add_on_a_pending_root_applies_at_the_flush() {
    let mut world = World::new();
    let handle = load_root_with_child(&mut world, "");
    let root = in_deferred_scope(&mut world, || {
        let root = spawn(handle);
        assert_eq!(
            // SAFETY: `TAG` is a `&'static str`, so its pointer covers the `TAG.len()` readable
            // bytes passed for as long as anything could read them.
            unsafe { acacia_node_tags_change(root, TAG.as_ptr(), TAG.len() as i32, 1) },
            StatusCode::Ok
        );
        assert!(!has_tag(root));
        root
    });
    assert!(!bound(&mut world, || has_tag(root)));
    assert_eq!(flush_core_commands(&mut world), StatusCode::Ok);
    assert!(bound(&mut world, || has_tag(root)));
}

#[test]
fn identity_and_clone_of_a_pending_root_are_not_ready_until_the_flush() {
    let mut world = World::new();
    let handle = load_root_with_child(&mut world, "");
    let live = FfiEntity::from(acacia_node::create_node(
        &mut world,
        acacia_node::NodeDimension::General,
    ));
    let mut id = MaybeUninit::new([0u8; 16]);
    let root = in_deferred_scope(&mut world, || {
        let root = spawn(handle);
        assert_eq!(acacia_node_is_node(root), FfiBool::FALSE);
        assert_eq!(
            acacia_node_get_id(root, Some(&mut id)),
            StatusCode::NotReady
        );
        assert_eq!(clone_node(root, None), (StatusCode::NotReady, FfiEntity(0)));
        assert_eq!(
            clone_node(live, Some(root)),
            (StatusCode::NotReady, FfiEntity(0))
        );
        root
    });
    // The refusal assigned no id to the reservation.
    assert_eq!(world.get_entity_id(root.into()), None);
    assert_eq!(flush_core_commands(&mut world), StatusCode::Ok);
    assert_eq!(
        bound(&mut world, || acacia_node_get_id(root, Some(&mut id))),
        StatusCode::Ok
    );
    // SAFETY: the slot starts initialized and the export only stores whole values.
    let id = unsafe { id.assume_init() };
    assert_eq!(
        world.get_entity_id(root.into()),
        Some(uuid::Uuid::from_bytes(id))
    );
}

#[test]
fn set_active_on_a_disabled_authored_pending_root_applies_at_the_flush() {
    let mut world = World::new();
    let handle = load_root_with_child(&mut world, DISABLED_ROOT);
    let (enabled, untouched) = in_deferred_scope(&mut world, || {
        let enabled = spawn(handle);
        let untouched = spawn(handle);
        assert_eq!(
            acacia_entity_set_active(enabled, FfiBool::TRUE),
            StatusCode::Ok
        );
        (enabled, untouched)
    });
    assert_eq!(flush_core_commands(&mut world), StatusCode::Ok);
    // The untouched copy shows the root is authored disabled.
    let untouched = Entity::from(untouched);
    assert!(world.get::<Disabled>(untouched).is_some());
    assert!(!world.is_active_in_hierarchy(only_child(&world, untouched)));
    let enabled = Entity::from(enabled);
    assert!(world.get::<Disabled>(enabled).is_none());
    assert!(world.is_active_in_hierarchy(only_child(&world, enabled)));
}

#[test]
fn set_render_layers_on_a_pending_root_reads_back_and_applies_at_the_flush() {
    let mut world = World::new();
    let handle = load_root_with_child(&mut world, "");
    begin_script_overlay();
    let root = in_deferred_scope(&mut world, || {
        let root = spawn(handle);
        assert_eq!(acacia_entity_set_render_layers(root, 3), StatusCode::Ok);
        assert_eq!(acacia_entity_get_render_layers(root), 3);
        root
    });
    end_script_overlay();
    // The spawn kept its reservation, so the whole asset landed.
    assert_eq!(flush_core_commands(&mut world), StatusCode::Ok);
    assert!(world.is_alive(only_child(&world, root.into())));
    // The overlay is gone, so this reads the component the flush added.
    assert_eq!(
        bound(&mut world, || acacia_entity_get_render_layers(root)),
        3
    );
}

#[test]
fn set_render_layers_on_a_live_node_in_a_deferred_scope_writes_at_once() {
    let mut world = World::new();
    acacia_node::ensure_node_runtime(&mut world);
    let live = acacia_node::create_node(&mut world, acacia_node::NodeDimension::General);
    enter_world(&mut world, |scope| {
        let deferred =
            scope.with_mut(|world| DeferredCommandScope::enter_without_write_access(world));
        assert_eq!(
            acacia_entity_set_render_layers(live.into(), 3),
            StatusCode::Ok
        );
        // Layer filters cannot read the overlay, so a live write never queues.
        let bits = scope.with_mut(|world| {
            world
                .get_component::<RenderLayers>(live)
                .map(|layers| layers.0)
        });
        assert_eq!(bits, Some(3));
        deferred.commit();
    })
    .expect("no world is bound");
}
