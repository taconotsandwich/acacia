//! Native tasks in a managed brain: the exports answer native leaves and
//! hand the managed host only its own, with native exits and feedback, and
//! defer native writes while script calls are deferred.

use acacia_behavior::engine::{NativeTask, NativeTaskContext, NativeTaskSet, NativeTaskType};
use acacia_behavior::{
    AbortPolicy, BehaviorOutcome, BehaviorOwner, BehaviorRuntimeSet, BtNodeKind, ExitCause, LayerStatus, ParallelPolicy,
};
use acacia_core::engine::EntityBits;
use acacia_ecs::{Entity, World};
use acacia_ffi_abi::Out;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::script_commands::{enter_deferred, exit_deferred, flush_core_commands};
use acacia_scripting_core::{FfiEntity, ScriptTypeId, StatusCode};

use super::{attach_script, call, create_behavior, push_expected_string};
use crate::access::remove_owner_instances;
use crate::{
    acacia_behavior_bind_target, acacia_behavior_continue_event, acacia_behavior_create, acacia_behavior_destroy,
    acacia_behavior_post_feedback, acacia_behavior_resume_task, acacia_behavior_swap, acacia_behavior_tick,
};

const NOTE: &str = "acacia.test.note";
const ONCE: &str = "acacia.test.once";
const AIM: &str = "acacia.test.aim";
const MISSING: &str = "acacia.test.missing";
const LEAF: u8 = 0;
const TASK_EXITED: u8 = 2;
const COMPLETE: u8 = 3;
const FEEDBACK: u8 = 4;

/// What the native tasks did, in order, on the owner entity.
#[derive(Clone, Debug, Default, acacia_ecs::Component)]
struct Log(Vec<String>);

/// Logs each hook, and succeeds on its first tick when `once`.
struct Note {
    once: bool,
    ticks: u32,
}

impl NativeTask for Note {
    fn enter(&mut self, context: &mut NativeTaskContext<'_, '_>) {
        log(context, String::from("enter"));
    }

    fn tick(&mut self, context: &mut NativeTaskContext<'_, '_>) -> LayerStatus {
        self.ticks += 1;
        log(context, format!("tick {} {}", self.ticks, context.delta_time()));
        if self.once {
            LayerStatus::Success
        } else {
            LayerStatus::Running
        }
    }

    fn exit(&mut self, context: &mut NativeTaskContext<'_, '_>, cause: ExitCause) {
        log(context, format!("exit {cause:?}"));
    }

    fn feedback(&mut self, context: &mut NativeTaskContext<'_, '_>, outcome: BehaviorOutcome) {
        log(context, format!("feedback {}", outcome.value));
    }
}

/// Logs the entity target 1 names on each tick.
struct Aim;

impl NativeTask for Aim {
    fn tick(&mut self, context: &mut NativeTaskContext<'_, '_>) -> LayerStatus {
        log(context, format!("aims at {:?}", context.target(1)));
        LayerStatus::Running
    }
}

fn log(context: &NativeTaskContext<'_, '_>, line: String) {
    context
        .world()
        .write::<Log>(context.owner(), move |log| log.0.push(line));
}

/// A world with a live script on `entity`, its `Log`, and the test task
/// types.
fn native_world() -> (World, Entity, (FfiEntity, ScriptTypeId, u64)) {
    let mut world = World::new();
    let (entity, ffi_entity, script_type_id, attachment_identity) = attach_script(&mut world);
    world.register_component::<Log>("Log");
    world.add_component(entity, Log::default());
    let mut set = NativeTaskSet::default();
    let note = NativeTaskType::of(NOTE, || Note { once: false, ticks: 0 }).expect("the note type declares");
    let once = NativeTaskType::of(ONCE, || Note { once: true, ticks: 0 }).expect("the once type declares");
    let aim = NativeTaskType::of(AIM, || Aim).expect("the aim type declares");
    set.register(note).expect("the note type registers");
    set.register(once).expect("the once type registers");
    set.register(aim).expect("the aim type registers");
    world.insert_resource(set);
    (world, entity, (ffi_entity, script_type_id, attachment_identity))
}

fn taken_log(world: &mut World, entity: Entity) -> Vec<String> {
    let mut log = world.get_component_mut::<Log>(entity).expect("the owner logs");
    std::mem::take(&mut log.0)
}

/// A behavior tree root `composite` over a configured `native` task and the
/// managed task `Ready`, at leaf indices 0 and 1.
pub(super) fn graph(composite: BtNodeKind, native: &str) -> Vec<u8> {
    let mut bytes = b"ACBG".to_vec();
    bytes.extend_from_slice(&acacia_behavior::BEHAVIOR_GRAPH_VERSION.to_le_bytes());
    bytes.extend_from_slice(&0_u16.to_le_bytes());
    bytes.push(0);
    push_expected_string(&mut bytes, "Root");
    bytes.extend_from_slice(&1_u32.to_le_bytes());
    push_expected_string(&mut bytes, "Root");
    bytes.push(1);
    node(&mut bytes, composite, None, None, 2);
    node(
        &mut bytes,
        BtNodeKind::Task,
        Some(native),
        Some(&0_u32.to_le_bytes()),
        0,
    );
    node(&mut bytes, BtNodeKind::Task, Some("Ready"), None, 0);
    bytes
}

fn node(bytes: &mut Vec<u8>, kind: BtNodeKind, leaf: Option<&str>, config: Option<&[u8]>, children: u32) {
    bytes.push(kind as u8);
    match leaf {
        Some(leaf) => {
            bytes.push(1);
            push_expected_string(bytes, leaf);
        }
        None => bytes.push(0),
    }
    bytes.push(ParallelPolicy::RequireAll as u8);
    bytes.push(AbortPolicy::None as u8);
    bytes.extend_from_slice(&(-1_i32).to_le_bytes());
    bytes.extend_from_slice(&0_f32.to_le_bytes());
    match config {
        Some(config) => {
            bytes.push(1);
            bytes.extend_from_slice(&(config.len() as u32).to_le_bytes());
            bytes.extend_from_slice(config);
        }
        None => bytes.push(0),
    }
    bytes.extend_from_slice(&children.to_le_bytes());
}

pub(super) fn create(identity: (FfiEntity, ScriptTypeId, u64), graph: &[u8]) -> u64 {
    create_behavior(identity.0, identity.1, identity.2, graph)
}

/// The status `acacia_behavior_create` returns for `graph`.
fn create_status(identity: (FfiEntity, ScriptTypeId, u64), graph: &[u8]) -> StatusCode {
    let mut handle = 0_u64;
    // SAFETY: `graph` is readable for its whole length.
    unsafe {
        acacia_behavior_create(
            identity.0,
            identity.1.value(),
            identity.2,
            graph.as_ptr(),
            graph.len() as i32,
            Out::from(&mut handle),
        )
    }
}

pub(super) fn tick(
    identity: (FfiEntity, ScriptTypeId, u64),
    handle: u64,
    delta_time: f32,
) -> crate::ffi_types::FfiBehaviorYield {
    call(|out| acacia_behavior_tick(identity.0, identity.1.value(), identity.2, handle, delta_time, out))
}

pub(super) fn running(identity: (FfiEntity, ScriptTypeId, u64), handle: u64) -> crate::ffi_types::FfiBehaviorYield {
    let status = LayerStatus::Running as u8;
    call(|out| acacia_behavior_resume_task(identity.0, identity.1.value(), identity.2, handle, status, out))
}

fn continue_event(identity: (FfiEntity, ScriptTypeId, u64), handle: u64) -> crate::ffi_types::FfiBehaviorYield {
    call(|out| acacia_behavior_continue_event(identity.0, identity.1.value(), identity.2, handle, out))
}

fn swap(
    identity: (FfiEntity, ScriptTypeId, u64),
    handle: u64,
    graph: &[u8],
) -> (StatusCode, crate::ffi_types::FfiBehaviorYield) {
    let mut yielded = super::blank_yield();
    // SAFETY: `graph` is readable for its whole length.
    let status = unsafe {
        acacia_behavior_swap(
            identity.0,
            identity.1.value(),
            identity.2,
            handle,
            graph.as_ptr(),
            graph.len() as i32,
            0,
            Out::from(&mut yielded),
        )
    };
    (status, yielded)
}

#[test]
fn a_tick_hands_the_host_only_its_own_leaves() {
    let (mut world, entity, identity) = native_world();

    enter_world(&mut world, |_| {
        let handle = create(identity, &graph(BtNodeKind::Parallel, NOTE));
        let first = tick(identity, handle, 0.5);
        assert_eq!((first.kind, first.leaf_index), (LEAF, 1));
        assert_eq!(running(identity, handle).kind, COMPLETE);
        let second = tick(identity, handle, 0.5);
        assert_eq!((second.kind, second.leaf_index), (LEAF, 1));
        assert_eq!(running(identity, handle).kind, COMPLETE);
    })
    .expect("no world is bound");

    assert_eq!(taken_log(&mut world, entity), ["enter", "tick 1 0.5", "tick 2 0.5"]);
}

#[test]
fn a_native_exit_and_feedback_still_reach_the_host() {
    let (mut world, entity, identity) = native_world();

    enter_world(&mut world, |scope| {
        let handle = create(identity, &graph(BtNodeKind::Sequence, ONCE));
        let exited = tick(identity, handle, 0.25);
        assert_eq!((exited.kind, exited.leaf_index), (TASK_EXITED, 0));
        assert_eq!(exited.cause, ExitCause::Completed as u8);
        assert_eq!(exited.status, LayerStatus::Success as u8);
        assert_eq!(continue_event(identity, handle).leaf_index, 1);
        assert_eq!(running(identity, handle).kind, COMPLETE);

        let note = create(identity, &graph(BtNodeKind::Parallel, NOTE));
        tick(identity, note, 0.25);
        running(identity, note);
        let execution = scope.with_mut(|world| {
            let set = world.get_component::<BehaviorRuntimeSet>(entity).expect("the brains");
            let instance = set.iter().find(|(id, _)| id.value() == note).expect("the note brain").1;
            let inspection = instance.vm().inspect();
            let task = inspection
                .tasks
                .iter()
                .find(|task| task.leaf == NOTE)
                .expect("the note runs");
            acacia_behavior::engine::execution_bits(task.execution)
        });
        let mut posted = u8::MAX;
        assert_eq!(
            acacia_behavior_post_feedback(
                identity.0,
                identity.1.value(),
                identity.2,
                note,
                execution,
                3,
                9,
                Out::from(&mut posted),
            ),
            StatusCode::Ok
        );
        assert_eq!(posted, 0, "the feedback is queued");
        let feedback = tick(identity, note, 0.25);
        assert_eq!((feedback.kind, feedback.execution), (FEEDBACK, execution));
        assert_eq!((feedback.outcome_kind, feedback.outcome_value), (3, 9));
        assert_eq!(continue_event(identity, note).leaf_index, 1);
    })
    .expect("no world is bound");

    assert_eq!(
        taken_log(&mut world, entity),
        [
            "enter",
            "tick 1 0.25",
            "exit Completed",
            "enter",
            "tick 1 0.25",
            "feedback 9",
            "tick 2 0.25",
        ]
    );
}

#[test]
fn a_bound_target_reaches_the_native_tasks_until_it_is_unbound() {
    let (mut world, entity, identity) = native_world();
    let [first, second] = [world.spawn(), world.spawn()];

    enter_world(&mut world, |_| {
        let handle = create(identity, &graph(BtNodeKind::Parallel, AIM));
        let bind = |handle, target, bound| {
            acacia_behavior_bind_target(identity.0, identity.1.value(), identity.2, handle, target, bound)
        };
        let evaluate = || {
            tick(identity, handle, 0.5);
            running(identity, handle);
        };

        evaluate();
        assert_eq!(bind(handle, 1, first.into()), StatusCode::Ok);
        evaluate();
        assert_eq!(bind(handle, 2, second.into()), StatusCode::Ok);
        evaluate();
        assert_eq!(bind(handle, 1, second.into()), StatusCode::Ok);
        evaluate();
        assert_eq!(bind(handle, 1, FfiEntity(u64::from(first.index()))), StatusCode::Ok);
        evaluate();

        assert_eq!(bind(handle, 0, first.into()), StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "behavior task target 0 always means the owner");
        assert_eq!(bind(handle + 1, 1, first.into()), StatusCode::InvalidHandle);
        evaluate();
    })
    .expect("no world is bound");

    let aims = [None, Some(first), Some(first), Some(second), None, None];
    assert_eq!(
        taken_log(&mut world, entity),
        aims.map(|aim| format!("aims at {aim:?}"))
    );
}

#[test]
fn deferred_native_writes_land_in_order_when_the_commands_apply() {
    let (mut world, entity, identity) = native_world();

    enter_world(&mut world, |_| {
        let handle = create(identity, &graph(BtNodeKind::Parallel, NOTE));
        enter_deferred();
        tick(identity, handle, 0.5);
        running(identity, handle);
        tick(identity, handle, 0.5);
        running(identity, handle);
        exit_deferred();
    })
    .expect("no world is bound");
    assert!(
        taken_log(&mut world, entity).is_empty(),
        "nothing lands before the commands apply"
    );

    assert_eq!(flush_core_commands(&mut world), StatusCode::Ok);

    assert_eq!(taken_log(&mut world, entity), ["enter", "tick 1 0.5", "tick 2 0.5"]);
}

#[test]
fn create_and_swap_refuse_a_graph_whose_native_nodes_cannot_bind() {
    let (mut world, entity, identity) = native_world();

    enter_world(&mut world, |_| {
        assert_eq!(
            create_status(identity, &graph(BtNodeKind::Parallel, MISSING)),
            StatusCode::InvalidArgument
        );
        assert!(
            peek_last_error().contains(&format!(
                "Task type '{MISSING}' is not registered; no engine package of this game has it."
            )),
            "{}",
            peek_last_error()
        );
        let handle = create(identity, &graph(BtNodeKind::Parallel, NOTE));
        tick(identity, handle, 0.5);
        running(identity, handle);

        let (refused, _) = swap(identity, handle, &graph(BtNodeKind::Parallel, MISSING));
        assert_eq!(refused, StatusCode::InvalidArgument);
        let kept = tick(identity, handle, 0.5);
        assert_eq!((kept.kind, kept.leaf_index), (LEAF, 1));
        assert_eq!(running(identity, handle).kind, COMPLETE);

        let (swapped, mut next) = swap(identity, handle, &graph(BtNodeKind::Sequence, ONCE));
        assert_eq!(swapped, StatusCode::Ok);
        let mut exits = Vec::new();
        while next.kind == TASK_EXITED {
            exits.push((next.leaf_index, next.cause));
            next = continue_event(identity, handle);
        }
        exits.sort_unstable();
        let replaced = ExitCause::Replaced as u8;
        assert_eq!((exits, next.kind), (vec![(0, replaced), (1, replaced)], COMPLETE));
        let exited = tick(identity, handle, 0.5);
        assert_eq!((exited.kind, exited.leaf_index), (TASK_EXITED, 0));
    })
    .expect("no world is bound");

    assert_eq!(
        taken_log(&mut world, entity),
        [
            "enter",
            "tick 1 0.5",
            "tick 2 0.5",
            "exit Replaced",
            "enter",
            "tick 1 0.5",
            "exit Completed"
        ]
    );
}

#[test]
fn a_world_without_native_task_types_refuses_an_engine_task_node() {
    for inserted in [true, false] {
        let mut world = World::new();
        let (_, ffi_entity, script_type_id, attachment_identity) = attach_script(&mut world);
        let identity = (ffi_entity, script_type_id, attachment_identity);
        if inserted {
            world.insert_resource(NativeTaskSet::default());
        }

        enter_world(&mut world, |_| {
            assert_eq!(
                create_status(identity, &graph(BtNodeKind::Sequence, MISSING)),
                StatusCode::InvalidArgument
            );
            assert!(
                peek_last_error().contains(&format!(
                    "Task type '{MISSING}' is not registered; no engine package of this game has it."
                )),
                "{}",
                peek_last_error()
            );
        })
        .expect("no world is bound");
    }
}

#[test]
fn destroy_and_detach_end_the_native_tasks_still_running() {
    let (mut world, entity, identity) = native_world();

    enter_world(&mut world, |_| {
        let destroyed = create(identity, &graph(BtNodeKind::Parallel, NOTE));
        tick(identity, destroyed, 0.5);
        running(identity, destroyed);
        assert_eq!(
            acacia_behavior_destroy(identity.0, identity.1.value(), identity.2, destroyed),
            StatusCode::Ok
        );
        let detached = create(identity, &graph(BtNodeKind::Parallel, NOTE));
        tick(identity, detached, 0.5);
        running(identity, detached);
    })
    .expect("no world is bound");
    assert_eq!(
        taken_log(&mut world, entity),
        ["enter", "tick 1 0.5", "exit Cancelled", "enter", "tick 1 0.5"]
    );

    let owner = BehaviorOwner::new(entity, identity.1.value(), identity.2);
    let released = remove_owner_instances(&mut world, owner);

    assert_eq!(released.instances, 1);
    assert!(released.exits.iter().all(|exit| exit.cause == ExitCause::OwnerLost));
    assert_eq!(taken_log(&mut world, entity), ["exit OwnerLost"]);
    assert!(world.get_component::<BehaviorRuntimeSet>(entity).is_none());
}
