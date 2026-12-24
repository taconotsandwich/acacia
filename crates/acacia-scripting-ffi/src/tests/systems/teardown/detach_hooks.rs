//! The packages' detach hooks when an entity with scripts goes: once for each
//! attachment, after its callbacks, however it ends.

use acacia_benchmark_support::allocations_during;
use acacia_scripting_core::managed_dispatch::is_managed_dispatch_poisoned;
use acacia_scripting_core::script_teardown::register_detach_hook;
use acacia_scripting_core::{FfiEntity, FfiScriptTypeId, StatusCode};

use super::*;
use crate::ffi::script::{
    acacia_script_detach_for_reload_from_world, acacia_script_detach_from_world, discard_all_managed_script_storage,
};
use crate::systems::sequential::flush_script_commands;

const FIRST: ScriptTypeId = ScriptTypeId::from_raw_unchecked(0x11);
const SECOND: ScriptTypeId = ScriptTypeId::from_raw_unchecked(0x22);

type Reaction = Box<dyn FnOnce(&mut World)>;

thread_local! {
    /// What the next hook to run does once it is recorded.
    static REACTION: RefCell<Option<Reaction>> = const { RefCell::new(None) };
}

/// Whether the commands of the callbacks had applied when a hook's did.
struct HookCommandLanded {
    after_callbacks: bool,
}

impl Resource for HookCommandLanded {}

fn hooked_world(behavior: Behavior) -> World {
    struct Package;
    register_detach_hook::<Package>(|world, entity, script_type, attachment| {
        record(Step::Detached(entity, script_type, attachment));
        if let Some(reaction) = REACTION.take() {
            reaction(world);
        }
    });
    reset_test_state(behavior);
    REACTION.take();
    scriptless_world()
}

fn react(reaction: impl FnOnce(&mut World) + 'static) {
    REACTION.replace(Some(Box::new(reaction)));
}

/// An entity with an active script of each of `script_types`.
fn scripted(world: &mut World, script_types: &[ScriptTypeId]) -> Entity {
    let entity = world.spawn();
    for &script_type in script_types {
        attach_script(world, entity, script_type);
        world
            .resource_mut::<ManagedScriptStore>()
            .set_lifecycle_active(entity, script_type, true);
    }
    assert!(ensure_dispatch_index(world));
    entity
}

fn has_script(world: &World, entity: Entity, script_type: ScriptTypeId) -> bool {
    world.resource::<ManagedScriptStore>().contains(entity, script_type)
}

/// The steps that end the scripts `entity` has.
fn scripts_end(world: &World, entity: Entity) -> Vec<Step> {
    let store = world.resource::<ManagedScriptStore>();
    let scripts: Vec<_> = store
        .scripts_for_entity(entity)
        .map(|(script_type, entry)| (script_type, entry.attachment_identity()))
        .collect();
    let disabled = scripts
        .iter()
        .map(|&(script_type, _)| Step::Disabled(entity, script_type));
    let destroyed = scripts
        .iter()
        .map(|&(script_type, _)| Step::Destroyed(entity, script_type));
    let detached = scripts
        .iter()
        .map(|&(script_type, attachment)| Step::Detached(entity, script_type, attachment));
    disabled.chain(destroyed).chain(detached).collect()
}

/// The steps that despawn `entity`.
fn despawned(world: &World, entity: Entity) -> Vec<Step> {
    let mut steps = scripts_end(world, entity);
    steps.push(Step::EntityDestroyed(entity));
    steps
}

fn steps_of(steps: &[Step], entity: Entity) -> Vec<Step> {
    steps
        .iter()
        .copied()
        .filter(|step| match *step {
            Step::Disabled(on, _) | Step::Destroyed(on, _) | Step::Detached(on, _, _) | Step::EntityDestroyed(on) => {
                on == entity
            }
        })
        .collect()
}

fn detach(world: &mut World, entity: Entity, script_type: ScriptTypeId) -> StatusCode {
    acacia_script_detach_from_world(world, FfiEntity::from(entity), FfiScriptTypeId(script_type.value()))
}

#[test]
fn a_despawn_runs_the_hook_once_for_each_script_after_the_callbacks() {
    let mut world = hooked_world(Behavior::Idle);
    let entity = scripted(&mut world, &[FIRST, SECOND]);
    let expected = despawned(&world, entity);

    assert!(world.despawn(entity));

    assert_eq!(STEPS.take(), expected);
}

#[test]
fn a_child_destroyed_with_its_parent_and_a_delayed_destroy_run_the_hook_once() {
    let mut world = hooked_world(Behavior::Idle);
    world.register_component::<acacia_ecs::Parent>("Parent");
    world.register_component::<acacia_ecs::Children>("Children");
    let entities @ [parent, child, delayed] = std::array::from_fn(|_| scripted(&mut world, &[FIRST]));
    world.set_parent(child, parent);
    let expected = entities.map(|entity| despawned(&world, entity));

    world.despawn_recursive(parent);
    world.push_delayed_destroy(delayed, 1.0);
    world.tick_delayed_destroys(1.0);

    let steps = STEPS.take();
    assert_eq!(entities.map(|entity| steps_of(&steps, entity)), expected);
    assert_eq!(steps.len(), expected.iter().map(Vec::len).sum::<usize>());
}

#[test]
fn a_script_detached_and_destroyed_with_its_entity_in_one_frame_runs_the_hook_once() {
    let mut world = hooked_world(Behavior::Idle);
    let entity = scripted(&mut world, &[FIRST]);
    let expected = despawned(&world, entity);
    assert_eq!(detach(&mut world, entity, FIRST), StatusCode::Ok);
    assert!(world.despawn(entity));
    assert_eq!(STEPS.take(), expected);

    let entity = scripted(&mut world, &[FIRST]);
    let expected = despawned(&world, entity);
    world.insert_resource(ActiveManagedDispatchSerial::new(7).expect("the serial is not zero"));
    let mut callback = script_commands::DeferredWorldScope::enter(&mut world);
    script_commands::push_command(CoreCommand::Despawn(entity));
    assert_eq!(detach(callback.world(), entity, FIRST), StatusCode::Ok);
    callback.commit();
    assert!(STEPS.with_borrow(Vec::is_empty), "both wait for the callback to return");
    world.remove_resource::<ActiveManagedDispatchSerial>();
    acacia_scripting_core::managed_dispatch::flush_deferred_controls(&mut world);
    flush_script_commands(&mut world);

    assert!(!world.is_alive(entity));
    assert_eq!(STEPS.take(), expected);
}

#[test]
fn an_entity_without_a_live_script_runs_no_hook() {
    let mut world = hooked_world(Behavior::Idle);
    let plain = world.spawn();
    let placeholder = scripted(&mut world, &[FIRST]);
    let status = acacia_script_detach_for_reload_from_world(
        &mut world,
        FfiEntity::from(placeholder),
        FfiScriptTypeId(FIRST.value()),
    );
    assert_eq!(status, StatusCode::Ok);
    assert!(has_script(&world, placeholder, FIRST), "a reload keeps the fields");
    STEPS.take();

    let ((), allocations) = allocations_during(|| run_entity_detach_hooks(&mut world, plain));
    assert_eq!(allocations, 0);
    assert!(world.despawn(plain));
    assert!(world.despawn(placeholder));

    assert_eq!(
        STEPS.take(),
        [Step::EntityDestroyed(plain), Step::EntityDestroyed(placeholder)]
    );
}

#[test]
fn what_a_hook_defers_applies_with_the_commands_of_the_callbacks() {
    let defer = |_: &mut World| {
        script_commands::push_world_command(|world| {
            let after_callbacks = world.get_resource::<DeferredCleanupObservation>().is_some();
            world.insert_resource(HookCommandLanded { after_callbacks });
        });
    };
    let mut world = hooked_world(Behavior::ObserveDeferredOrder);
    let entity = scripted(&mut world, &[FIRST]);
    react(defer);
    assert!(world.despawn(entity));
    assert!(world.resource::<HookCommandLanded>().after_callbacks);

    let mut world = hooked_world(Behavior::ObserveDeferredOrder);
    let entity = scripted(&mut world, &[FIRST]);
    react(defer);
    let mut outer = script_commands::DeferredWorldScope::enter(&mut world);
    assert!(outer.world().despawn(entity));
    assert!(outer.world().get_resource::<HookCommandLanded>().is_none());
    outer.commit();
    flush_script_commands(&mut world);
    assert!(world.resource::<HookCommandLanded>().after_callbacks);
}

#[test]
fn a_hook_that_panics_stops_neither_the_other_hooks_nor_the_teardown() {
    let mut world = hooked_world(Behavior::Idle);
    let entity = scripted(&mut world, &[FIRST, SECOND]);
    let expected = despawned(&world, entity);
    react(|_| panic!("the hook fails"));

    let failed = catch_unwind(AssertUnwindSafe(|| world.despawn(entity))).expect_err("the panic goes on");

    assert_eq!(panic_message(failed.as_ref()), "the hook fails");
    assert_eq!(STEPS.take(), expected);
    assert!(!has_script(&world, entity, FIRST) && !has_script(&world, entity, SECOND));
}

#[test]
fn a_hook_may_end_the_scripts_of_other_entities_but_not_of_its_own() {
    let mut world = hooked_world(Behavior::Idle);
    let entity = scripted(&mut world, &[FIRST, SECOND]);
    let [destroyed, queued, detached] = std::array::from_fn(|_| scripted(&mut world, &[FIRST]));
    let gone = [entity, destroyed, queued];
    let expected = gone.map(|gone| despawned(&world, gone));
    let expected_detached = scripts_end(&world, detached);
    react(move |world| {
        assert!(world.despawn(destroyed));
        script_commands::push_command(CoreCommand::Despawn(queued));
        assert_eq!(detach(world, detached, FIRST), StatusCode::Ok);
        assert_eq!(detach(world, entity, SECOND), StatusCode::EntityDead);
        assert!(!world.despawn(entity));
    });

    assert!(world.despawn(entity));

    let steps = STEPS.take();
    assert_eq!(gone.map(|gone| steps_of(&steps, gone)), expected);
    assert_eq!(steps_of(&steps, detached), expected_detached);
    assert!(gone.iter().all(|&gone| !world.is_alive(gone)));
    assert!(world.is_alive(detached) && !has_script(&world, detached, FIRST));
}

#[test]
fn discarding_the_scripts_of_a_poisoned_host_runs_the_hook_once_for_each_and_no_callback() {
    let mut world = hooked_world(Behavior::Fatal);
    let poisons = scripted(&mut world, &[FIRST]);
    catch_unwind(AssertUnwindSafe(|| world.despawn(poisons))).expect_err("its callback fails");
    assert!(is_managed_dispatch_poisoned(&world));
    for _ in 0..2 {
        scripted(&mut world, &[FIRST, SECOND]);
    }
    let expected: Vec<_> = world
        .resource::<ManagedScriptStore>()
        .iter()
        .map(|(entity, script_type, entry)| Step::Detached(entity, script_type, entry.attachment_identity()))
        .collect();
    assert_eq!(expected.len(), 4);
    let crossings = world.resource::<ManagedDispatchState>().crossing_count();
    STEPS.take();
    react(|_| panic!("the hook fails"));

    let failed = catch_unwind(AssertUnwindSafe(|| discard_all_managed_script_storage(&mut world)))
        .expect_err("the panic goes on");

    assert_eq!(panic_message(failed.as_ref()), "the hook fails");
    assert_eq!(STEPS.take(), expected);
    assert_eq!(world.resource::<ManagedDispatchState>().crossing_count(), crossings);
    assert_eq!(world.resource::<ManagedScriptStore>().iter().count(), 0);
    assert_eq!(discard_all_managed_script_storage(&mut world), 0);
    assert!(STEPS.with_borrow(Vec::is_empty));
}
