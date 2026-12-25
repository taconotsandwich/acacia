//! The native tasks of a managed brain when the script that owns it ends: each
//! exits once, and what its exit writes lands.

use std::cell::Cell;
use std::panic::{AssertUnwindSafe, catch_unwind};

use acacia_behavior::engine::{NativeTask, NativeTaskContext, NativeTaskSet, NativeTaskType};
use acacia_behavior::{BtNodeKind, ExitCause, LayerStatus};
use acacia_ecs::{Entity, World};
use acacia_scripting_core::dispatch::ScriptDispatcher;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::managed_dispatch::{DispatchControlBatch, dispatch_controls, is_managed_dispatch_poisoned};
use acacia_scripting_core::script_commands::{DeferredWorldScope, flush_core_commands};
use acacia_scripting_core::script_packet::ScriptDispatchControl;
use acacia_scripting_core::{FfiEntity, FfiScriptTypeId, ScriptTypeId, StatusCode};
use acacia_scripting_ffi::ffi::script::{acacia_script_detach_from_world, discard_all_managed_script_storage};
use acacia_scripting_ffi::systems::install_script_teardown_observer;

use super::attach_script;
use super::detach::install_dispatch;
use super::native::{create, graph, running, tick};

pub(super) const HOLD: &str = "acacia.test.hold";

/// The causes the held tasks of a brain exited with, on an entity that
/// outlives the brain.
#[derive(Clone, Debug, Default, acacia_ecs::Component)]
pub(super) struct Exits(pub(super) Vec<ExitCause>);

/// The entity that has the [`Exits`] of the brains on this one.
#[derive(Clone, Copy, Debug, acacia_ecs::Component)]
pub(super) struct Witness(#[entities] pub(super) Entity);

/// Runs until it is ended.
struct Hold;

impl NativeTask for Hold {
    fn tick(&mut self, _: &mut NativeTaskContext<'_, '_>) -> LayerStatus {
        LayerStatus::Running
    }

    fn exit(&mut self, context: &mut NativeTaskContext<'_, '_>, cause: ExitCause) {
        let world = context.world();
        let witness = world
            .component::<Witness>(context.owner())
            .expect("the owner names a witness")
            .0;
        world.write::<Exits>(witness, move |exits| exits.0.push(cause));
    }
}

/// A world that ends the scripts of a despawned entity.
fn world() -> World {
    crate::register();
    let mut world = World::new();
    install_dispatch(&mut world);
    install_script_teardown_observer(&mut world);
    world.insert_resource(NativeTaskSet::default());
    register_hold(&mut world);
    world
}

/// Registers the task that holds, and the components it reads and writes.
pub(super) fn register_hold(world: &mut World) {
    world.register_component::<Exits>("Exits");
    world.register_component::<Witness>("Witness");
    let hold = NativeTaskType::of(HOLD, || Hold).expect("the task type declares");
    world
        .resource_mut::<NativeTaskSet>()
        .register(hold)
        .expect("the task type registers");
}

/// An entity whose script has a brain that holds a native task, and its
/// witness.
fn holding(world: &mut World) -> (Entity, Entity) {
    let (owner, ffi_entity, script_type_id, attachment_identity) = attach_script(world);
    let identity: (FfiEntity, ScriptTypeId, u64) = (ffi_entity, script_type_id, attachment_identity);
    let witness = world.spawn();
    world.add_component(witness, Exits::default());
    world.add_component(owner, Witness(witness));
    enter_world(world, |_| {
        let handle = create(identity, &graph(BtNodeKind::Parallel, HOLD));
        tick(identity, handle, 0.5);
        running(identity, handle);
    })
    .expect("no world is bound");
    assert!(exits(world, witness).is_empty());
    (owner, witness)
}

fn exits(world: &World, witness: Entity) -> Vec<ExitCause> {
    world
        .get_component::<Exits>(witness)
        .expect("the witness lives")
        .0
        .clone()
}

type Destroy = fn(&mut World, Entity);

#[test]
fn a_native_task_ends_once_however_its_owner_is_destroyed() {
    let destroys: [(&str, Destroy); 5] = [
        ("at once", |world, owner| assert!(world.despawn(owner))),
        ("after a delay", |world, owner| {
            world.push_delayed_destroy(owner, 1.0);
            world.tick_delayed_destroys(1.0);
        }),
        ("by a script call", |world, owner| {
            enter_world(world, |scope| scope.with_mut(|world| assert!(world.despawn(owner))))
                .expect("no world is bound");
        }),
        ("while commands are deferred", |world, owner| {
            let mut scope = DeferredWorldScope::enter(world);
            assert!(scope.world().despawn(owner));
            scope.commit();
            assert_eq!(flush_core_commands(world), StatusCode::Ok);
        }),
        ("after its script was detached", |world, owner| {
            let script_type = FfiScriptTypeId(41);
            assert_eq!(
                acacia_script_detach_from_world(world, owner.into(), script_type),
                StatusCode::Ok
            );
            assert!(world.despawn(owner));
        }),
    ];
    for (how, destroy) in destroys {
        let mut world = world();
        let (owner, witness) = holding(&mut world);

        destroy(&mut world, owner);

        assert!(!world.is_alive(owner), "destroyed {how}");
        assert_eq!(exits(&world, witness), [ExitCause::OwnerLost], "destroyed {how}");
    }
}

#[test]
fn a_parent_destroyed_with_its_child_ends_the_native_tasks_of_both_once() {
    let mut world = world();
    world.register_component::<acacia_ecs::Parent>("Parent");
    world.register_component::<acacia_ecs::Children>("Children");
    let [(parent, parent_witness), (child, child_witness)] = [holding(&mut world), holding(&mut world)];
    world.set_parent(child, parent);

    world.despawn_recursive(parent);

    assert!(!world.is_alive(parent) && !world.is_alive(child));
    assert_eq!(exits(&world, parent_witness), [ExitCause::OwnerLost]);
    assert_eq!(exits(&world, child_witness), [ExitCause::OwnerLost]);
}

#[test]
fn discarding_the_scripts_of_a_poisoned_host_ends_a_native_task_without_a_call_to_it() {
    thread_local! {
        static CALLS: Cell<u32> = const { Cell::new(0) };
    }
    unsafe extern "C" fn answer_nothing(_: *mut u8, _: u32) -> u32 {
        CALLS.set(CALLS.get() + 1);
        0
    }
    let mut world = world();
    let (owner, witness) = holding(&mut world);
    world.resource_mut::<ScriptDispatcher>().dispatch_packet = Some(answer_nothing);
    let pump = [DispatchControlBatch::Empty(ScriptDispatchControl::PumpEvents)];
    catch_unwind(AssertUnwindSafe(|| dispatch_controls(&mut world, &pump))).expect_err("the host gives no response");
    assert!(is_managed_dispatch_poisoned(&world));
    assert_eq!(CALLS.get(), 1);

    assert_eq!(discard_all_managed_script_storage(&mut world), 1);

    assert!(world.is_alive(owner));
    assert_eq!(exits(&world, witness), [ExitCause::OwnerLost]);
    assert_eq!(CALLS.get(), 1);
}
