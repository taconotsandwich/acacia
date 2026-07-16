//! `ScriptCtx` world-surface tests, driven against a real `acacia-ecs` `World`.
//!
//! Each test builds a live world, registers real columns (both Rust *script
//! structs* as dynamic blob columns and genuine *engine* components), then
//! exercises the context surface end to end: component access through the name
//! seam, resource generics, hierarchy queries, and the deferred structural
//! commands (flushed at the same point the managed C# packets are).
//!
//! Note the surface has no `insert`/`remove`: runtime component-attach is
//! forbidden, so there is deliberately nothing to call - the absence is the
//! enforcement.

use std::mem::ManuallyDrop;

use acacia_ecs::{
    Children, Component, ComponentTypeId, Disabled, DisabledByParent, Entity, LocalTransform3D,
    Name, Parent, Resource, World,
};
use acacia_scripting_core::script_commands;

use super::{ComponentIds, ScriptCtx};
use crate::abi::{ScriptManifest, ScriptRecord, SCRIPT_ABI_VERSION};
use crate::registry::NativeScriptRegistry;
use crate::storage::register_script_components;
use crate::ScriptTypeId;

// ---- Fixtures --------------------------------------------------------------

/// A Rust *script struct*: it is its own ECS component (dynamic blob column) and
/// carries the `Component` name seam, exactly like a `#[script]` type. Its
/// `Component::name()` is the two-segment `<crate>::<Ident>` the host registers
/// the column under - the same shape `#[script]` emits.
#[derive(Default, Clone, PartialEq, Debug)]
struct Health {
    hp: i32,
}
impl Component for Health {
    fn name() -> &'static str {
        "test_game::Health"
    }
}

/// A component type that is registered but never attached, to exercise the
/// "registered, absent" access path.
#[derive(Default, Clone)]
struct Marker;
impl Component for Marker {
    fn name() -> &'static str {
        "test_game::Marker"
    }
}

#[derive(Default, PartialEq, Debug)]
struct Score(u32);
impl Resource for Score {}

#[derive(Default)]
struct AbsentResource;
impl Resource for AbsentResource {}

// ---- Helpers ---------------------------------------------------------------

fn record<T: Default + Clone>(name: &'static str) -> ScriptRecord {
    use crate::__private::{deserialize_thunk, make_record, EMPTY_ACCESS, EMPTY_FIELDS};
    make_record::<T>(
        name,
        deserialize_thunk::<T>,
        [None; 8],
        [EMPTY_ACCESS; 4],
        EMPTY_FIELDS,
        &[],
    )
}

/// Register `T` as a dynamic script column named `name` (matching `T::name()`),
/// returning its host-issued component id.
fn register_script<T: Default + Clone>(world: &mut World, name: &'static str) -> ComponentTypeId {
    let records = [record::<T>(name)];
    let manifest = ScriptManifest {
        abi_version: SCRIPT_ABI_VERSION,
        record_count: records.len(),
        records: records.as_ptr(),
    };
    let mut registry = NativeScriptRegistry::new();
    // SAFETY: `records` outlives the call; every thunk and name pointer is valid.
    unsafe { registry.register_manifest(&manifest, None) }.expect("manifest registers");
    register_script_components(world, &mut registry).expect("columns register");
    registry
        .get(ScriptTypeId::from_name(name))
        .unwrap()
        .component_type_id()
        .unwrap()
}

/// Byte-move `value` into `entity`'s dynamic column `cid` (the same move-out the
/// engine performs), so a heap-owning field would be transferred, not copied.
fn attach_value<T>(world: &mut World, entity: Entity, cid: ComponentTypeId, value: T) {
    let value = ManuallyDrop::new(value);
    let ptr = (&*value as *const T).cast::<u8>();
    // SAFETY: `ptr` addresses `size_of::<T>()` bytes of a valid `T`;
    // `add_component_by_id` byte-moves them into the column, which becomes the
    // owner. `value` is wrapped in `ManuallyDrop`, so the moved-out bytes are
    // not dropped here.
    unsafe {
        world
            .add_component_by_id(entity, cid, ptr, std::mem::size_of::<T>())
            .expect("insert must succeed");
    }
}

/// Register the trio `set_parent` / `set_active` touch, so hierarchy tests can
/// build real edges.
fn register_hierarchy(world: &mut World) {
    world.register_component::<Parent>("Parent");
    world.register_component::<Children>("Children");
    world.register_component::<DisabledByParent>("DisabledByParent");
}

// ---- Identity and time -----------------------------------------------------

#[test]
fn identity_and_time_accessors_round_trip() {
    let mut world = World::new();
    let entity = world.spawn();
    let ids = ComponentIds::new();
    let ctx = ScriptCtx::new(entity, 0.016, 0.02, 42.5, &mut world, &ids);

    assert_eq!(ctx.entity(), entity);
    assert_eq!(ctx.delta_time(), 0.016);
    assert_eq!(ctx.fixed_delta_time(), 0.02);
    assert_eq!(ctx.elapsed(), 42.5);
}

// ---- Components: script struct + engine component, one path ----------------

#[test]
fn get_get_mut_has_over_script_struct_and_engine_component() {
    let mut world = World::new();
    let health_id = register_script::<Health>(&mut world, "test_game::Health");
    let _marker_id = register_script::<Marker>(&mut world, "test_game::Marker");
    world.register_component::<LocalTransform3D>("LocalTransform3D");

    let entity = world.spawn();
    let other = world.spawn();
    attach_value(&mut world, entity, health_id, Health { hp: 7 });
    attach_value(&mut world, other, health_id, Health { hp: 100 });
    world.add_component(entity, LocalTransform3D::default());

    let ids = ComponentIds::new();
    let mut ctx = ScriptCtx::new(entity, 0.0, 0.0, 0.0, &mut world, &ids);

    // A script struct, reached through the name seam.
    assert!(ctx.has::<Health>());
    assert_eq!(ctx.get::<Health>().unwrap().hp, 7);
    ctx.get_mut::<Health>().unwrap().hp = 42;
    assert_eq!(ctx.get::<Health>().unwrap().hp, 42);

    // A genuine engine component, reached through the *same* path.
    assert!(ctx.has::<LocalTransform3D>());
    assert_eq!(ctx.get::<LocalTransform3D>().unwrap().position.x, 0.0);
    ctx.get_mut::<LocalTransform3D>().unwrap().position.x = 5.0;
    assert_eq!(ctx.get::<LocalTransform3D>().unwrap().position.x, 5.0);

    // Other nodes via `get_on` / `get_on_mut`.
    assert_eq!(ctx.get_on::<Health>(other).unwrap().hp, 100);
    ctx.get_on_mut::<Health>(other).unwrap().hp = 1;
    assert_eq!(ctx.get_on::<Health>(other).unwrap().hp, 1);
    // The own-node value is independent of the other node's.
    assert_eq!(ctx.get::<Health>().unwrap().hp, 42);

    // Registered-but-absent: `other` has no transform.
    assert!(ctx.get_on::<LocalTransform3D>(other).is_none());
    // Unregistered / absent on own node.
    assert!(!ctx.has::<Marker>());
    assert!(ctx.get::<Marker>().is_none());
}

// ---- Identity seam: scanned at most once per type --------------------------

#[test]
fn seam_is_scanned_at_most_once_per_type() {
    let mut world = World::new();
    let health_id = register_script::<Health>(&mut world, "test_game::Health");
    world.register_component::<LocalTransform3D>("LocalTransform3D");

    let entity = world.spawn();
    attach_value(&mut world, entity, health_id, Health { hp: 1 });
    world.add_component(entity, LocalTransform3D::default());

    let ids = ComponentIds::new();
    let mut ctx = ScriptCtx::new(entity, 0.0, 0.0, 0.0, &mut world, &ids);

    assert_eq!(ids.scans(), 0);

    // First resolution of a type scans the registry exactly once, then caches.
    let _ = ctx.get::<Health>();
    assert_eq!(ids.scans(), 1);
    let _ = ctx.get::<Health>();
    let _ = ctx.get_mut::<Health>();
    let _ = ctx.has::<Health>();
    assert_eq!(ids.scans(), 1, "cached type must not re-scan the seam");

    // A distinct type costs exactly one more scan, then also caches.
    let _ = ctx.get::<LocalTransform3D>();
    assert_eq!(ids.scans(), 2);
    let _ = ctx.get::<LocalTransform3D>();
    assert_eq!(ids.scans(), 2);
}

// ---- Resources: generic read/mutate ----------------------------------------

#[test]
fn resources_read_and_mutate_through_generics() {
    let mut world = World::new();
    world.insert_resource(Score(3));
    let entity = world.spawn();

    let ids = ComponentIds::new();
    let mut ctx = ScriptCtx::new(entity, 0.0, 0.0, 0.0, &mut world, &ids);

    assert_eq!(ctx.resource::<Score>().unwrap().0, 3);
    ctx.resource_mut::<Score>().unwrap().0 = 9;
    assert_eq!(ctx.resource::<Score>().unwrap().0, 9);
    assert!(ctx.resource::<AbsentResource>().is_none());
}

// ---- Hierarchy: parent / children / find_node / is_alive -------------------

#[test]
fn hierarchy_parent_children_find_and_is_alive() {
    let mut world = World::new();
    register_hierarchy(&mut world);
    world.register_component::<Name>("Name");

    let root = world.spawn();
    let child_a = world.spawn();
    let child_b = world.spawn();
    world.add_component(child_a, Name("childA".to_string()));
    world.set_parent(child_a, root);
    world.set_parent(child_b, root);

    let doomed = world.spawn();
    world.despawn(doomed);

    let ids = ComponentIds::new();
    let ctx = ScriptCtx::new(root, 0.0, 0.0, 0.0, &mut world, &ids);

    assert_eq!(ctx.parent(child_a), Some(root));
    assert_eq!(ctx.parent(root), None);

    let kids = ctx.children(root);
    assert_eq!(kids.len(), 2);
    assert!(kids.contains(&child_a) && kids.contains(&child_b));
    assert!(ctx.children(child_a).is_empty());

    assert_eq!(ctx.find_node("childA"), Some(child_a));
    assert_eq!(ctx.find_node("nope"), None);

    assert!(ctx.is_alive(root));
    assert!(!ctx.is_alive(doomed));
}

// ---- Structural commands: instantiate --------------------------------------

#[test]
fn instantiate_reserves_now_and_clones_at_flush() {
    let mut world = World::new();
    let health_id = register_script::<Health>(&mut world, "test_game::Health");
    register_hierarchy(&mut world);

    let proto = world.spawn();
    attach_value(&mut world, proto, health_id, Health { hp: 55 });
    let self_entity = world.spawn();

    let _ = script_commands::take_commands();
    script_commands::enter_deferred();

    let ids = ComponentIds::new();
    let inst;
    {
        let mut ctx = ScriptCtx::new(self_entity, 0.0, 0.0, 0.0, &mut world, &ids);
        inst = ctx.instantiate(proto);
        // The reserved id is alive and usable immediately, but empty until flush.
        assert!(ctx.is_alive(inst));
        assert!(ctx.get_on::<Health>(inst).is_none());
    }

    // The clone is deferred: nothing has landed on the reserved id yet.
    assert!(world.is_alive(inst));
    assert!(!world.has_component_by_id(inst, health_id));

    script_commands::flush_core_commands(&mut world);
    script_commands::exit_deferred();

    // At flush, the prototype's subtree is deep-cloned onto the reserved id.
    assert!(world.has_component_by_id(inst, health_id));
    let ptr = world.get_component_ptr_by_id(inst, health_id).unwrap();
    // SAFETY: `inst` carries the `Health` column after flush; `ptr` is live.
    assert_eq!(unsafe { (*ptr.cast::<Health>()).hp }, 55);
}

// ---- Structural commands: set_parent (deferred) ----------------------------

#[test]
fn set_parent_defers_until_flush() {
    let mut world = World::new();
    register_hierarchy(&mut world);
    let root = world.spawn();
    let child = world.spawn();
    let self_entity = world.spawn();

    let _ = script_commands::take_commands();
    script_commands::enter_deferred();

    let ids = ComponentIds::new();
    {
        let mut ctx = ScriptCtx::new(self_entity, 0.0, 0.0, 0.0, &mut world, &ids);
        ctx.set_parent(child, root);
        assert_eq!(ctx.parent(child), None, "not wired before flush");
    }
    assert!(world.get_component::<Parent>(child).is_none());

    script_commands::flush_core_commands(&mut world);
    script_commands::exit_deferred();

    assert_eq!(world.get_component::<Parent>(child).unwrap().0, root);
}

// ---- Structural commands: destroy conditional deferral ---------------------

#[test]
fn destroy_defers_in_deferred_mode_and_is_immediate_otherwise() {
    let mut world = World::new();
    let self_entity = world.spawn();

    // Deferred: destroy waits for the flush.
    let victim = world.spawn();
    let _ = script_commands::take_commands();
    script_commands::enter_deferred();
    let ids = ComponentIds::new();
    {
        let mut ctx = ScriptCtx::new(self_entity, 0.0, 0.0, 0.0, &mut world, &ids);
        ctx.destroy(victim);
        assert!(ctx.is_alive(victim), "deferred destroy waits for flush");
    }
    assert!(world.is_alive(victim));
    script_commands::flush_core_commands(&mut world);
    script_commands::exit_deferred();
    assert!(!world.is_alive(victim));

    // Not deferred: destroy applies immediately, matching destroy_runtime_node.
    let victim2 = world.spawn();
    assert!(!script_commands::is_deferred());
    let ids2 = ComponentIds::new();
    {
        let mut ctx = ScriptCtx::new(self_entity, 0.0, 0.0, 0.0, &mut world, &ids2);
        ctx.destroy(victim2);
        assert!(!ctx.is_alive(victim2), "immediate destroy applies at once");
    }
    assert!(!world.is_alive(victim2));
}

// ---- Structural commands: destroy_delayed ----------------------------------

#[test]
fn destroy_delayed_fires_after_delay_and_non_positive_is_immediate() {
    let mut world = World::new();
    let self_entity = world.spawn();
    let delayed = world.spawn();
    let now = world.spawn();

    let ids = ComponentIds::new();
    {
        let mut ctx = ScriptCtx::new(self_entity, 0.0, 0.0, 0.0, &mut world, &ids);
        ctx.destroy_delayed(delayed, 0.5);
        assert!(ctx.is_alive(delayed), "alive right after scheduling");
        ctx.destroy_delayed(now, 0.0);
        assert!(
            !ctx.is_alive(now),
            "non-positive delay destroys immediately"
        );
    }

    assert!(world.is_alive(delayed));
    world.tick_delayed_destroys(0.25);
    assert!(world.is_alive(delayed), "timer not yet elapsed");
    world.tick_delayed_destroys(0.30);
    assert!(!world.is_alive(delayed), "timer elapsed -> despawned");
}

// ---- Structural commands: set_enabled --------------------------------------

#[test]
fn set_enabled_toggles_disabled_marker() {
    let mut world = World::new();
    let self_entity = world.spawn();
    let node = world.spawn();

    assert!(!script_commands::is_deferred());

    let ids = ComponentIds::new();
    {
        let mut ctx = ScriptCtx::new(self_entity, 0.0, 0.0, 0.0, &mut world, &ids);
        ctx.set_enabled(node, false);
        assert!(ctx.is_alive(node));
    }
    assert!(
        world.get_component::<Disabled>(node).is_some(),
        "disabled after set_enabled(false)"
    );

    let ids2 = ComponentIds::new();
    {
        let mut ctx = ScriptCtx::new(self_entity, 0.0, 0.0, 0.0, &mut world, &ids2);
        ctx.set_enabled(node, true);
    }
    assert!(
        world.get_component::<Disabled>(node).is_none(),
        "enabled after set_enabled(true)"
    );
}
