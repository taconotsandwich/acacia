//! `ScriptCtx` world-surface tests, driven against a real `acacia-ecs` `World`.
//!
//! Each test builds a live world, registers real columns (both Rust *script
//! structs* as dynamic blob columns and genuine *engine* components), then
//! exercises the context surface end to end: component access through the name
//! seam, hierarchy queries, and the deferred structural commands (flushed at the
//! same point the managed C# packets are). The resource and event halves of the
//! name seam live in [`resources`] and [`events`].
//!
//! Note the surface has no `insert`/`remove`: runtime component-attach is
//! forbidden, so there is deliberately nothing to call - the absence is the
//! enforcement.

use std::mem::ManuallyDrop;
use std::panic::{catch_unwind, AssertUnwindSafe};

use acacia_ecs::{
    Children, Component, ComponentTypeId, Disabled, DisabledByParent, Entity, Name, Parent, World,
};
use acacia_scripting_core::script_commands;

use super::{ScriptCtx, ScriptSeams};
use crate::abi::{ScriptManifest, ScriptRecord, SCRIPT_ABI_REVISION};
use crate::lifecycle::NativeScriptStates;
use crate::registry::NativeScriptRegistry;
use crate::storage::register_script_components;
use crate::ScriptTypeId;

mod drift;
mod events;
mod instantiate;
mod resources;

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

#[derive(Default, Clone)]
struct EnginePosition {
    x: f32,
}
impl Component for EnginePosition {
    fn name() -> &'static str {
        "EnginePosition"
    }
}

// ---- Helpers ---------------------------------------------------------------

fn record<T: Default + Clone + Send + Sync + 'static>(name: &'static str) -> ScriptRecord {
    use crate::__private::{deserialize_thunk, make_record, EMPTY_ACCESS, EMPTY_FIELDS};
    make_record::<T>(
        name,
        deserialize_thunk::<T>,
        [None; 8],
        [EMPTY_ACCESS; 5],
        EMPTY_FIELDS,
    )
}

/// Register `T` as a dynamic script column named `name` (matching `T::name()`),
/// returning its host-issued component id.
fn register_script<T: Default + Clone + Send + Sync + 'static>(
    world: &mut World,
    name: &'static str,
) -> ComponentTypeId {
    let records = [record::<T>(name)];
    let manifest = ScriptManifest {
        abi_revision: SCRIPT_ABI_REVISION,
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
    let seams = ScriptSeams::default();
    let ctx = ScriptCtx::new(entity, 0.016, 0.02, 42.5, &mut world, &seams);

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
    world.register_component::<EnginePosition>("EnginePosition");

    let entity = world.spawn();
    let other = world.spawn();
    attach_value(&mut world, entity, health_id, Health { hp: 7 });
    attach_value(&mut world, other, health_id, Health { hp: 100 });
    world.add_component(entity, EnginePosition::default());

    let seams = ScriptSeams::default();
    let mut ctx = ScriptCtx::new(entity, 0.0, 0.0, 0.0, &mut world, &seams);

    // A script struct, reached through the name seam.
    assert!(ctx.has::<Health>());
    assert_eq!(ctx.get::<Health>().unwrap().hp, 7);
    ctx.get_mut::<Health>().unwrap().hp = 42;
    assert_eq!(ctx.get::<Health>().unwrap().hp, 42);

    // A genuine engine component, reached through the *same* path.
    assert!(ctx.has::<EnginePosition>());
    assert_eq!(ctx.get::<EnginePosition>().unwrap().x, 0.0);
    ctx.get_mut::<EnginePosition>().unwrap().x = 5.0;
    assert_eq!(ctx.get::<EnginePosition>().unwrap().x, 5.0);

    // Other nodes via `get_on` / `get_on_mut`.
    assert_eq!(ctx.get_on::<Health>(other).unwrap().hp, 100);
    ctx.get_on_mut::<Health>(other).unwrap().hp = 1;
    assert_eq!(ctx.get_on::<Health>(other).unwrap().hp, 1);
    // The own-node value is independent of the other node's.
    assert_eq!(ctx.get::<Health>().unwrap().hp, 42);

    // Registered-but-absent: `other` has no engine position.
    assert!(ctx.get_on::<EnginePosition>(other).is_none());
    // Unregistered / absent on own node.
    assert!(!ctx.has::<Marker>());
    assert!(ctx.get::<Marker>().is_none());
}

fn panic_message(payload: Box<dyn std::any::Any + Send>) -> String {
    payload
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| {
            payload
                .downcast_ref::<&str>()
                .map(|message| (*message).into())
        })
        .expect("panic payload is text")
}

#[test]
fn exclusive_callback_context_rejects_its_own_script_row() {
    let mut world = World::new();
    let health_id = register_script::<Health>(&mut world, "test_game::Health");
    let entity = world.spawn();
    attach_value(&mut world, entity, health_id, Health { hp: 7 });
    let seams = ScriptSeams::default();
    let ctx = ScriptCtx::new(entity, 0.0, 0.0, 0.0, &mut world, &seams).for_instance(health_id);

    let payload = catch_unwind(AssertUnwindSafe(|| {
        let _ = ctx.get::<Health>();
    }))
    .expect_err("callback self-row access must panic");

    assert_eq!(
        panic_message(payload),
        "script callback cannot access its own `test_game::Health` component through ScriptCtx; use callback `self` instead"
    );
}

#[test]
fn declared_callback_context_rejects_its_own_script_row() {
    use acacia_ecs::{Access, WorldAccess};

    let mut world = World::new();
    let health_id = register_script::<Health>(&mut world, "test_game::Health");
    let entity = world.spawn();
    attach_value(&mut world, entity, health_id, Health { hp: 7 });
    let mut access = Access::new();
    access.add_component_write(health_id);
    let seams = ScriptSeams::default();
    // SAFETY: the declared context is the only user of `world`, remains on this
    // thread, and is dropped before `world` is accessed again.
    let cell = unsafe { WorldAccess::from_world(&mut world) };
    // SAFETY: the world, access, seams, and cell remain live for the context.
    let mut ctx = unsafe {
        ScriptCtx::new_declared(
            entity,
            0.0,
            0.0,
            0.0,
            cell,
            &access,
            &seams,
            "test_game::Health",
            crate::mask::Callback::Update,
        )
    }
    .for_instance(health_id);

    let payload = catch_unwind(AssertUnwindSafe(|| {
        let _ = ctx.get_mut::<Health>();
    }))
    .expect_err("callback self-row access must panic");

    assert_eq!(
        panic_message(payload),
        "script callback cannot access its own `test_game::Health` component through ScriptCtx; use callback `self` instead"
    );
}

// ---- Identity seam: scanned at most once per type --------------------------

#[test]
fn seam_is_scanned_at_most_once_per_type() {
    let mut world = World::new();
    let health_id = register_script::<Health>(&mut world, "test_game::Health");
    world.register_component::<EnginePosition>("EnginePosition");

    let entity = world.spawn();
    attach_value(&mut world, entity, health_id, Health { hp: 1 });
    world.add_component(entity, EnginePosition::default());

    let seams = ScriptSeams::default();
    let mut ctx = ScriptCtx::new(entity, 0.0, 0.0, 0.0, &mut world, &seams);

    assert_eq!(seams.components().scans(), 0);

    // First resolution of a type scans the registry exactly once, then caches.
    let _ = ctx.get::<Health>();
    assert_eq!(seams.components().scans(), 1);
    let _ = ctx.get::<Health>();
    let _ = ctx.get_mut::<Health>();
    let _ = ctx.has::<Health>();
    assert_eq!(
        seams.components().scans(),
        1,
        "cached type must not re-scan the seam"
    );

    // A distinct type costs exactly one more scan, then also caches.
    let _ = ctx.get::<EnginePosition>();
    assert_eq!(seams.components().scans(), 2);
    let _ = ctx.get::<EnginePosition>();
    assert_eq!(seams.components().scans(), 2);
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

    let seams = ScriptSeams::default();
    let ctx = ScriptCtx::new(root, 0.0, 0.0, 0.0, &mut world, &seams);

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

    let seams = ScriptSeams::default();
    {
        let mut ctx = ScriptCtx::new(self_entity, 0.0, 0.0, 0.0, &mut world, &seams);
        ctx.set_parent(child, root);
        assert_eq!(ctx.parent(child), None, "not wired before flush");
    }
    assert!(world.get_component::<Parent>(child).is_none());

    script_commands::flush_core_commands(&mut world);
    script_commands::exit_deferred();

    assert_eq!(world.get_component::<Parent>(child).unwrap().0, root);
}

// ---- Structural commands: destroy callback deferral ------------------------

#[test]
fn destroy_requires_and_uses_callback_deferral() {
    let mut world = World::new();
    let self_entity = world.spawn();

    // Deferred: destroy waits for the flush.
    let victim = world.spawn();
    let _ = script_commands::take_commands();
    script_commands::enter_deferred();
    let seams = ScriptSeams::default();
    {
        let mut ctx = ScriptCtx::new(self_entity, 0.0, 0.0, 0.0, &mut world, &seams);
        ctx.destroy(victim);
        assert!(ctx.is_alive(victim), "deferred destroy waits for flush");
    }
    assert!(world.is_alive(victim));
    script_commands::flush_core_commands(&mut world);
    script_commands::exit_deferred();
    assert!(!world.is_alive(victim));

    // Callback contexts require the dispatcher's deferred scope.
    let victim2 = world.spawn();
    assert!(!script_commands::is_deferred());
    let seams2 = ScriptSeams::default();
    let result = catch_unwind(AssertUnwindSafe(|| {
        let mut ctx = ScriptCtx::new(self_entity, 0.0, 0.0, 0.0, &mut world, &seams2);
        ctx.destroy(victim2);
    }));
    assert!(result.is_err());
    assert!(world.is_alive(victim2));
}

// ---- Structural commands: destroy_delayed ----------------------------------

#[test]
fn destroy_delayed_fires_after_delay_and_non_positive_is_immediate() {
    let mut world = World::new();
    let self_entity = world.spawn();
    let delayed = world.spawn();
    let now = world.spawn();

    let seams = ScriptSeams::default();
    script_commands::enter_deferred_for(&mut world);
    {
        let mut ctx = ScriptCtx::new(self_entity, 0.0, 0.0, 0.0, &mut world, &seams);
        ctx.destroy_delayed(delayed, 0.5);
        assert!(ctx.is_alive(delayed), "alive right after scheduling");
        ctx.destroy_delayed(now, 0.0);
        assert!(
            ctx.is_alive(now),
            "non-positive delay waits for the callback flush"
        );
    }
    script_commands::flush_core_commands(&mut world);
    script_commands::exit_deferred();

    assert!(world.is_alive(delayed));
    assert!(!world.is_alive(now));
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

    script_commands::enter_deferred_for(&mut world);

    let seams = ScriptSeams::default();
    {
        let mut ctx = ScriptCtx::new(self_entity, 0.0, 0.0, 0.0, &mut world, &seams);
        ctx.set_enabled(node, false);
        assert!(ctx.is_alive(node));
    }
    script_commands::flush_core_commands(&mut world);
    assert!(
        world.get_component::<Disabled>(node).is_some(),
        "disabled after set_enabled(false)"
    );

    let seams2 = ScriptSeams::default();
    {
        let mut ctx = ScriptCtx::new(self_entity, 0.0, 0.0, 0.0, &mut world, &seams2);
        ctx.set_enabled(node, true);
    }
    script_commands::flush_core_commands(&mut world);
    script_commands::exit_deferred();
    assert!(
        world.get_component::<Disabled>(node).is_none(),
        "enabled after set_enabled(true)"
    );
}

// ---- Structural commands: set_script_enabled (self-targeting) --------------

/// Read the per-script enabled bit straight off the table, so the assertion does
/// not lean on the same absent-reads-as-enabled default the writer relies on.
fn script_enabled(world: &World, entity: Entity, cid: ComponentTypeId) -> bool {
    world
        .get_resource::<NativeScriptStates>()
        .expect("the write created the table")
        .is_enabled(entity, cid)
}

#[test]
fn set_script_enabled_writes_the_lifecycle_table_at_once_on_the_exclusive_arm() {
    let mut world = World::new();
    let health_id = register_script::<Health>(&mut world, "test_game::Health");
    let entity = world.spawn();
    attach_value(&mut world, entity, health_id, Health { hp: 3 });
    world.insert_resource(NativeScriptStates::new());

    let seams = ScriptSeams::default();
    {
        let mut ctx =
            ScriptCtx::new(entity, 0.0, 0.0, 0.0, &mut world, &seams).for_instance(health_id);
        ctx.set_script_enabled(false);
    }
    assert!(
        !script_enabled(&world, entity, health_id),
        "the exclusive arm writes through, with no barrier to wait for"
    );

    let seams2 = ScriptSeams::default();
    {
        let mut ctx =
            ScriptCtx::new(entity, 0.0, 0.0, 0.0, &mut world, &seams2).for_instance(health_id);
        ctx.set_script_enabled(true);
    }
    assert!(script_enabled(&world, entity, health_id));
}

#[test]
#[should_panic(expected = "only available inside a script callback dispatch")]
fn set_script_enabled_outside_a_dispatch_panics() {
    let mut world = World::new();
    let entity = world.spawn();
    let seams = ScriptSeams::default();
    // No `for_instance`: nothing names which of the entity's instances `self` is.
    let mut ctx = ScriptCtx::new(entity, 0.0, 0.0, 0.0, &mut world, &seams);
    ctx.set_script_enabled(false);
}

// ---- Declared-access violation diagnostics ---------------------------------
//
// The one designed violation shape, asserted verbatim. Building a declared
// context directly (rather than through the parallel runner, which catches and
// logs the panic) lets us read the panic payload back and pin its exact text -
// the single diagnostic authors see when a declared script reaches out of view.
mod violation_diagnostics {
    use acacia_ecs::{Access, Component, World, WorldAccess};

    use super::super::ScriptCtx;
    use super::ScriptSeams;
    use crate::mask::Callback;

    // Registered-but-never-valued marker components: the violation fires on the
    // access check, before any column data is touched, so these need no fields.
    #[derive(Default, Clone)]
    struct Position;
    impl Component for Position {
        fn name() -> &'static str {
            "Position"
        }
    }

    #[derive(Default, Clone)]
    struct Velocity;
    impl Component for Velocity {
        fn name() -> &'static str {
            "Velocity"
        }
    }

    /// Catch the panic from `f` and return its message. Every designed violation
    /// is a `panic!` with a formatted `String` payload, so the downcast holds.
    fn caught_message(f: impl FnOnce()) -> String {
        let payload = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f))
            .expect_err("operation must raise the designed violation");
        payload
            .downcast_ref::<String>()
            .expect("violation payload is a formatted String")
            .clone()
    }

    #[test]
    fn undeclared_component_read_names_the_component_and_fix_verbatim() {
        let mut world = World::new();
        let pos = world.register_component::<Position>("Position");
        world.register_component::<Velocity>("Velocity");
        let entity = world.spawn();

        // Declares read(Position) and nothing else, so reading Velocity violates.
        let mut access = Access::new();
        access.add_component_read(pos);
        let seams = ScriptSeams::default();

        // SAFETY: the declared context is the only user of `world`, remains on
        // this thread, and is dropped before `world` is accessed again.
        let cell = unsafe { WorldAccess::from_world(&mut world) };
        // SAFETY: `cell` wraps the live `world`; `access` and `seams` outlive
        // `ctx`, and nothing else touches `world` while the cell is held.
        let ctx = unsafe {
            ScriptCtx::new_declared(
                entity,
                0.0,
                0.0,
                0.0,
                cell,
                &access,
                &seams,
                "test_game::Mover",
                Callback::Update,
            )
        };

        let expected = format!(
            "declared Rust script `test_game::Mover` tried to read component `Velocity` in \
             Update on {entity:?}, but its `#[script(access(..))]` does not declare it; add \
             `read(Velocity)` to the access list on `test_game::Mover`"
        );
        let msg = caught_message(|| {
            let _ = ctx.get_on::<Velocity>(entity);
        });
        assert_eq!(msg, expected);
    }

    #[test]
    fn undeclared_component_write_names_the_write_clause_verbatim() {
        let mut world = World::new();
        let pos = world.register_component::<Position>("Position");
        let entity = world.spawn();

        // Declares only read(Position); mutating it needs write(Position).
        let mut access = Access::new();
        access.add_component_read(pos);
        let seams = ScriptSeams::default();
        // SAFETY: the declared context is the only user of `world`, remains on
        // this thread, and is dropped before `world` is accessed again.
        let cell = unsafe { WorldAccess::from_world(&mut world) };
        let mut ctx = unsafe {
            ScriptCtx::new_declared(
                entity,
                0.0,
                0.0,
                0.0,
                cell,
                &access,
                &seams,
                "test_game::Mover",
                Callback::Update,
            )
        };

        let expected = format!(
            "declared Rust script `test_game::Mover` tried to write component `Position` in \
             Update on {entity:?}, but its `#[script(access(..))]` does not declare it; add \
             `write(Position)` to the access list on `test_game::Mover`"
        );
        let msg = caught_message(|| {
            let _ = ctx.get_on_mut::<Position>(entity);
        });
        assert_eq!(msg, expected);
    }

    #[test]
    fn declared_instantiate_raises_the_structural_violation_with_guidance() {
        let mut world = World::new();
        let entity = world.spawn();
        let proto = world.spawn();

        let access = Access::new();
        let seams = ScriptSeams::default();
        // SAFETY: the declared context is the only user of `world`, remains on
        // this thread, and is dropped before `world` is accessed again.
        let cell = unsafe { WorldAccess::from_world(&mut world) };
        let mut ctx = unsafe {
            ScriptCtx::new_declared(
                entity,
                0.0,
                0.0,
                0.0,
                cell,
                &access,
                &seams,
                "test_game::Spawner",
                Callback::Update,
            )
        };

        let msg = caught_message(|| {
            let _ = ctx.instantiate(proto);
        });
        // The structural shape names the op and points at the exclusive escape
        // hatch; assert the load-bearing pieces (the guidance tail is long).
        let prefix = format!(
            "declared Rust script `test_game::Spawner` called `instantiate` in Update on \
             {entity:?}, which has no sound declared-access form;"
        );
        assert!(
            msg.starts_with(&prefix),
            "unexpected structural-violation prefix: {msg}"
        );
        assert!(msg.contains("Reserve entities from a world-exclusive lifecycle callback"));
        assert!(msg.contains("make this script exclusive by removing its `#[script(access(..))]`."));
    }
}
