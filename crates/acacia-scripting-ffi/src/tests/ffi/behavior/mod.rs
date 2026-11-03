mod clock;

use acacia_behavior::{
    ActiveDelayTimer, BehaviorGraph, BehaviorInstance, BehaviorOwner, BehaviorRuntimeSet,
    BehaviorSnapshot, BehaviorVm, BtNodeKind, BtNodeStatus, ExecutionId, ExecutionPhase, ExitCause,
    LayerStatus, LeafKind, TaskExit, VmYield,
};
use acacia_ecs::{Entity, World};
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::{
    CallbackMask, FfiBehaviorState, FfiBehaviorYield, FfiEntity, GCHandle, ManagedScriptEntry,
    ManagedScriptStore, ScriptSlot, ScriptTypeId, StatusCode,
};

use super::access::remove_owner_instances;
use super::snapshot::encode_snapshot;
use super::wire::encode_yield;
use super::{
    acacia_behavior_cancel, acacia_behavior_continue_event, acacia_behavior_create,
    acacia_behavior_destroy, acacia_behavior_force_state, acacia_behavior_get_state,
    acacia_behavior_resume_condition, acacia_behavior_resume_task, acacia_behavior_set_paused,
    acacia_behavior_snapshot_copy, acacia_behavior_snapshot_len, acacia_behavior_stop,
    acacia_behavior_swap, acacia_behavior_tick,
};
use acacia_scripting_core::abi::{Out, out_value};

#[test]
fn leaf_yield_conversion_preserves_wire_fields() {
    let mut vm = condition_vm();
    let yielded = vm.begin_tick(0.0).expect("begin condition tick");
    let wire = encode_yield(&vm, yielded).expect("encode leaf yield");

    assert_eq!(wire.graph_revision, 1);
    assert_eq!(wire.kind, 0);
    assert_eq!(wire.leaf_index, 0);
    assert_eq!(wire.leaf_kind, LeafKind::Condition as u8);
    assert_eq!(wire.just_entered, 0);
    assert_eq!(wire.from_state, -1);
    assert_eq!(wire.execution, 0);
    assert_eq!(wire.exit_action, 0);
    assert_eq!(wire.reserved0, 0);
    assert!(matches!(vm.cancel_operation(), Ok(())));
}

#[test]
fn task_exit_yield_carries_identity_status_and_cause() {
    let vm = condition_vm();
    let exit = |index| {
        VmYield::TaskExited(TaskExit {
            index,
            execution: ExecutionId::from_bits(9),
            status: LayerStatus::Failure,
            cause: ExitCause::Replaced,
        })
    };
    let wire = encode_yield(&vm, exit(0)).expect("encode exit yield");

    assert_eq!(wire.graph_revision, 1);
    assert_eq!(wire.kind, 2);
    assert_eq!(wire.leaf_index, 0);
    assert_eq!(wire.leaf_kind, LeafKind::Condition as u8);
    assert_eq!(wire.just_entered, 0);
    assert_eq!(wire.execution, 9);
    assert_eq!(wire.status, LayerStatus::Failure as u8);
    assert_eq!(wire.cause, ExitCause::Replaced as u8);
    assert_eq!(encode_yield(&vm, exit(1)), Err(StatusCode::InternalError));
}

#[test]
fn snapshot_encoding_matches_acbs_v1_layout() {
    let snapshot = BehaviorSnapshot::new(
        Some("Idle".to_owned()),
        None,
        LayerStatus::Failure,
        vec!["Root:Idle".to_owned()],
        vec![BtNodeStatus::new(
            "0".to_owned(),
            BtNodeKind::Task,
            LayerStatus::Success,
        )],
        vec![ActiveDelayTimer::new(
            "Root".to_owned(),
            "*".to_owned(),
            "Idle".to_owned(),
            0.25,
            1.0,
        )],
    );

    let encoded = encode_snapshot(7, &snapshot).expect("encode snapshot");
    let mut expected = b"ACBS".to_vec();
    expected.extend_from_slice(&1_u16.to_le_bytes());
    expected.extend_from_slice(&0_u16.to_le_bytes());
    expected.extend_from_slice(&7_u64.to_le_bytes());
    expected.push(1);
    push_expected_string(&mut expected, "Idle");
    expected.push(0);
    expected.push(LayerStatus::Failure as u8);
    expected.extend_from_slice(&1_u32.to_le_bytes());
    push_expected_string(&mut expected, "Root:Idle");
    expected.extend_from_slice(&1_u32.to_le_bytes());
    push_expected_string(&mut expected, "0");
    expected.push(BtNodeKind::Task as u8);
    expected.push(LayerStatus::Success as u8);
    expected.extend_from_slice(&1_u32.to_le_bytes());
    push_expected_string(&mut expected, "Root");
    push_expected_string(&mut expected, "*");
    push_expected_string(&mut expected, "Idle");
    expected.extend_from_slice(&0.25_f32.to_le_bytes());
    expected.extend_from_slice(&1.0_f32.to_le_bytes());

    assert_eq!(encoded, expected);
}

#[test]
fn owner_cleanup_removes_exact_instances_and_empty_component() {
    let mut world = World::new();
    world.register_clonable_component::<BehaviorRuntimeSet>("BehaviorRuntimeSet");
    let entity = world.spawn();
    let first_owner = BehaviorOwner::new(entity, 10, 20);
    let second_owner = BehaviorOwner::new(entity, 10, 21);
    let mut set = BehaviorRuntimeSet::default();
    set.insert(BehaviorInstance::new(first_owner, condition_vm()));
    set.insert(BehaviorInstance::new(second_owner, condition_vm()));
    world.add_component(entity, set);

    assert_eq!(remove_owner_instances(&mut world, first_owner).instances, 1);
    let survivors = world
        .get_component::<BehaviorRuntimeSet>(entity)
        .expect("surviving owner keeps component");
    assert_eq!(survivors.len(), 1);
    drop(survivors);

    assert_eq!(
        remove_owner_instances(&mut world, second_owner).instances,
        1
    );
    assert!(world.get_component::<BehaviorRuntimeSet>(entity).is_none());
}

#[test]
fn native_abi_lifecycle_executes_against_live_ecs_owner() {
    let mut world = World::new();
    let (entity, ffi_entity, script_type_id, attachment_identity) = attach_script(&mut world);

    enter_world(&mut world, |_| {
        let handle = create_condition_behavior(ffi_entity, script_type_id, attachment_identity);

        let mut yielded = blank_yield();
        assert_eq!(
            acacia_behavior_tick(
                ffi_entity,
                script_type_id.0,
                attachment_identity,
                handle,
                0.0,
                Out::from(&mut yielded),
            ),
            StatusCode::Ok
        );
        assert_eq!(yielded.kind, 0);
        assert_eq!(yielded.leaf_index, 0);
        assert_eq!(yielded.leaf_kind, LeafKind::Condition as u8);

        let mut completed = blank_yield();
        assert_eq!(
            acacia_behavior_resume_condition(
                ffi_entity,
                script_type_id.0,
                attachment_identity,
                handle,
                1,
                Out::from(&mut completed),
            ),
            StatusCode::Ok
        );
        assert_eq!(completed.kind, 3);
        assert_eq!(completed.status, LayerStatus::Success as u8);

        let mut state = blank_state();
        assert_eq!(
            acacia_behavior_get_state(
                ffi_entity,
                script_type_id.0,
                attachment_identity,
                handle,
                Out::from(&mut state),
            ),
            StatusCode::Ok
        );
        assert_eq!(state.graph_revision, 1);
        assert_eq!(state.status, LayerStatus::Success as u8);

        let mut snapshot_len = 0_i32;
        assert_eq!(
            acacia_behavior_snapshot_len(
                ffi_entity,
                script_type_id.0,
                attachment_identity,
                handle,
                Out::from(&mut snapshot_len),
            ),
            StatusCode::Ok
        );
        let mut snapshot = vec![0; snapshot_len as usize];
        let mut written = 0_i32;
        assert_eq!(
            // SAFETY: `snapshot` is writable for `snapshot_len` bytes.
            unsafe {
                acacia_behavior_snapshot_copy(
                    ffi_entity,
                    script_type_id.0,
                    attachment_identity,
                    handle,
                    snapshot.as_mut_ptr(),
                    snapshot_len,
                    Out::from(&mut written),
                )
            },
            StatusCode::Ok
        );
        assert_eq!(written, snapshot_len);
        assert_eq!(&snapshot[..4], b"ACBS");
        let mut written = 0_i32;
        assert_eq!(
            // SAFETY: a zero length never touches the buffer.
            unsafe {
                acacia_behavior_snapshot_copy(
                    ffi_entity,
                    script_type_id.0,
                    attachment_identity,
                    handle,
                    std::ptr::null_mut(),
                    0,
                    Out::from(&mut written),
                )
            },
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "behavior snapshot buffer is too small");

        assert_eq!(
            acacia_behavior_destroy(ffi_entity, script_type_id.0, attachment_identity, handle),
            StatusCode::Ok
        );
        let mut stale_state = blank_state();
        assert_eq!(
            acacia_behavior_get_state(
                ffi_entity,
                script_type_id.0,
                attachment_identity,
                handle,
                Out::from(&mut stale_state),
            ),
            StatusCode::InvalidHandle
        );
    })
    .expect("no world is bound");
    assert!(world.get_component::<BehaviorRuntimeSet>(entity).is_none());
}

#[test]
fn null_outputs_name_the_argument() {
    let entity = FfiEntity(1);
    assert_eq!(
        acacia_behavior_tick(entity, 1, 1, 1, 0.0, Out::null()),
        StatusCode::InvalidArgument
    );
    assert_eq!(peek_last_error(), "out_yield: null pointer");
    assert_eq!(
        acacia_behavior_get_state(entity, 1, 1, 1, Out::null()),
        StatusCode::InvalidArgument
    );
    assert_eq!(peek_last_error(), "out_state: null pointer");
    assert_eq!(
        acacia_behavior_snapshot_len(entity, 1, 1, 1, Out::null()),
        StatusCode::InvalidArgument
    );
    assert_eq!(peek_last_error(), "out_len: null pointer");
}

#[test]
fn bad_buffers_name_the_argument() {
    let entity = FfiEntity(1);
    let mut handle = 0_u64;
    // SAFETY: a null graph with a length is refused before it is read.
    let status = unsafe {
        acacia_behavior_create(entity, 1, 1, std::ptr::null(), 4, Out::from(&mut handle))
    };
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(peek_last_error(), "graph_ptr: null pointer with length 4");
    // SAFETY: a zero length never reads the graph.
    let status = unsafe {
        acacia_behavior_create(entity, 1, 1, std::ptr::null(), 0, Out::from(&mut handle))
    };
    assert_eq!(status, StatusCode::InvalidArgument);
    assert!(
        peek_last_error().starts_with("invalid behavior graph: "),
        "a null graph of length 0 is the empty graph, which does not parse"
    );

    // SAFETY: a negative length is refused before the buffer is touched.
    let (status, _) = out_value(|out| unsafe {
        acacia_behavior_snapshot_copy(entity, 1, 1, 1, std::ptr::null_mut(), -1, out)
    });
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(peek_last_error(), "buffer: negative length -1");

    // SAFETY: a null name with a length is refused before it is read.
    let status = unsafe {
        acacia_behavior_force_state(
            entity,
            1,
            1,
            1,
            std::ptr::null(),
            2,
            std::ptr::null(),
            0,
            Out::from(&mut blank_yield()),
        )
    };
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(peek_last_error(), "region_ptr: null pointer with length 2");
}

#[test]
fn null_empty_values_reach_the_vm_like_live_empty_values() {
    let mut world = World::new();
    let (_, entity, script_type_id, attachment_identity) = attach_script(&mut world);
    enter_world(&mut world, |_| {
        let handle = create_condition_behavior(entity, script_type_id, attachment_identity);
        let script_type_id = script_type_id.0;
        let pointers = [std::ptr::null(), b"Root".as_ptr()];

        let Err(vm_error) = condition_vm().begin_force_state("", "") else {
            panic!("the VM forces no state into an unnamed region");
        };
        let expected = (
            StatusCode::InvalidArgument,
            format!("behavior operation failed: {vm_error}"),
        );
        for region_ptr in pointers {
            for state_ptr in pointers {
                // SAFETY: both lengths are zero, so neither pointer is read.
                let status = unsafe {
                    acacia_behavior_force_state(
                        entity,
                        script_type_id,
                        attachment_identity,
                        handle,
                        region_ptr,
                        0,
                        state_ptr,
                        0,
                        Out::from(&mut blank_yield()),
                    )
                };
                assert_eq!((status, peek_last_error()), expected);
            }
        }

        let Err(graph_error) = BehaviorGraph::from_runtime_bytes(&[]) else {
            panic!("the empty graph does not parse");
        };
        let expected = (
            StatusCode::InvalidArgument,
            format!("invalid behavior graph: {graph_error}"),
        );
        for graph_ptr in pointers {
            // SAFETY: the length is zero, so `graph_ptr` is not read.
            let status = unsafe {
                acacia_behavior_swap(
                    entity,
                    script_type_id,
                    attachment_identity,
                    handle,
                    graph_ptr,
                    0,
                    1,
                    Out::from(&mut blank_yield()),
                )
            };
            assert_eq!((status, peek_last_error()), expected);
        }

        let mut yielded = blank_yield();
        assert_eq!(
            acacia_behavior_tick(
                entity,
                script_type_id,
                attachment_identity,
                handle,
                0.0,
                Out::from(&mut yielded),
            ),
            StatusCode::Ok,
            "the refused calls leave the VM idle"
        );
        assert_eq!(yielded.kind, 0);
        assert_eq!(yielded.leaf_kind, LeafKind::Condition as u8);
    })
    .expect("no world is bound");
}

/// Attaches a live script to a new entity of `world`, returning the entity,
/// its FFI handle, the script type and the attachment identity.
fn attach_script(world: &mut World) -> (Entity, FfiEntity, ScriptTypeId, u64) {
    world.register_clonable_component::<BehaviorRuntimeSet>("BehaviorRuntimeSet");
    let entity = world.spawn();
    let ffi_entity = FfiEntity::from(entity);
    let script_type_id = ScriptTypeId(41);
    let slot = ScriptSlot::new(GCHandle(73), ffi_entity.0, CallbackMask::ALL);
    let mut store = ManagedScriptStore::new();
    store
        .insert(
            entity,
            script_type_id,
            ManagedScriptEntry::new(slot, Vec::new()),
            0,
        )
        .expect("insert live script attachment");
    let attachment_identity = store
        .get(entity, script_type_id)
        .expect("inserted script attachment")
        .attachment_identity();
    world.insert_resource(store);
    (entity, ffi_entity, script_type_id, attachment_identity)
}

/// Creates a behavior from [`condition_graph`] on the bound world's script.
fn create_condition_behavior(
    entity: FfiEntity,
    script_type_id: ScriptTypeId,
    attachment_identity: u64,
) -> u64 {
    create_behavior(
        entity,
        script_type_id,
        attachment_identity,
        &condition_graph(),
    )
}

/// Creates a behavior from `graph` on the bound world's script.
fn create_behavior(
    entity: FfiEntity,
    script_type_id: ScriptTypeId,
    attachment_identity: u64,
    graph: &[u8],
) -> u64 {
    let mut handle = 0_u64;
    assert_eq!(
        // SAFETY: `graph` is readable for its whole length.
        unsafe {
            acacia_behavior_create(
                entity,
                script_type_id.0,
                attachment_identity,
                graph.as_ptr(),
                graph.len() as i32,
                Out::from(&mut handle),
            )
        },
        StatusCode::Ok
    );
    assert_ne!(handle, 0);
    handle
}

/// A yield with every field at its maximum, which no export writes.
fn blank_yield() -> FfiBehaviorYield {
    FfiBehaviorYield {
        graph_revision: u64::MAX,
        execution: u64::MAX,
        outcome_value: u64::MAX,
        leaf_index: u32::MAX,
        region_index: u32::MAX,
        from_state: i32::MAX,
        to_state: u32::MAX,
        priority: i32::MAX,
        outcome_kind: u32::MAX,
        delta_time: f32::MAX,
        kind: u8::MAX,
        status: u8::MAX,
        leaf_kind: u8::MAX,
        just_entered: u8::MAX,
        forced: u8::MAX,
        cause: u8::MAX,
        exit_action: u8::MAX,
        reserved0: u8::MAX,
    }
}

/// A state with every field at its maximum, which no export writes.
fn blank_state() -> FfiBehaviorState {
    FfiBehaviorState {
        graph_revision: u64::MAX,
        current_state: i32::MAX,
        previous_state: i32::MAX,
        tick_interval: u32::MAX,
        tick_phase: u32::MAX,
        rejected_ticks: u32::MAX,
        dropped_feedback: u32::MAX,
        status: u8::MAX,
        paused: u8::MAX,
        phase: u8::MAX,
        clock: u8::MAX,
        pause_policy: u8::MAX,
        reserved0: u8::MAX,
        reserved1: u8::MAX,
        reserved2: u8::MAX,
    }
}

#[test]
fn native_abi_stop_pause_and_cleanup_follow_the_execution_contract() {
    let mut world = World::new();
    let (entity, ffi_entity, script_type_id, attachment_identity) = attach_script(&mut world);
    let identity = (ffi_entity, script_type_id.0, attachment_identity);

    enter_world(&mut world, |_| {
        let handle = create_behavior(
            ffi_entity,
            script_type_id,
            attachment_identity,
            &task_graph(),
        );

        let started =
            call(|out| acacia_behavior_tick(identity.0, identity.1, identity.2, handle, 0.1, out));
        assert_eq!(started.kind, 0);
        assert_ne!(started.execution, 0);
        assert_eq!(started.just_entered, 1);
        let running = call(|out| {
            acacia_behavior_resume_task(
                identity.0,
                identity.1,
                identity.2,
                handle,
                LayerStatus::Running as u8,
                out,
            )
        });
        assert_eq!(running.kind, 3);

        assert_eq!(
            acacia_behavior_set_paused(identity.0, identity.1, identity.2, handle, 1),
            StatusCode::Ok
        );
        assert_eq!(read_state(identity, handle).paused, 1);
        let frozen =
            call(|out| acacia_behavior_tick(identity.0, identity.1, identity.2, handle, 0.1, out));
        assert_eq!(frozen.kind, 3, "a paused execution does not evaluate");
        assert_eq!(
            acacia_behavior_set_paused(identity.0, identity.1, identity.2, handle, 0),
            StatusCode::Ok
        );
        let resumed =
            call(|out| acacia_behavior_tick(identity.0, identity.1, identity.2, handle, 0.1, out));
        assert_eq!(resumed.execution, started.execution);
        assert_eq!(resumed.just_entered, 0);
        assert_eq!(
            acacia_behavior_cancel(identity.0, identity.1, identity.2, handle),
            StatusCode::Ok
        );

        let mut rejected = blank_yield();
        assert_eq!(
            acacia_behavior_stop(
                identity.0,
                identity.1,
                identity.2,
                handle,
                ExitCause::OwnerLost as u8,
                Out::from(&mut rejected),
            ),
            StatusCode::InvalidArgument
        );

        let exited = call(|out| {
            acacia_behavior_stop(
                identity.0,
                identity.1,
                identity.2,
                handle,
                ExitCause::Disabled as u8,
                out,
            )
        });
        assert_eq!(exited.kind, 2);
        assert_eq!(exited.execution, started.execution);
        assert_eq!(exited.status, LayerStatus::Running as u8);
        assert_eq!(exited.cause, ExitCause::Disabled as u8);
        let stopped = call(|out| {
            acacia_behavior_continue_event(identity.0, identity.1, identity.2, handle, out)
        });
        assert_eq!(stopped.kind, 3);
        assert_eq!(
            read_state(identity, handle).phase,
            ExecutionPhase::Stopped as u8
        );
        let mut refused = blank_yield();
        assert_eq!(
            acacia_behavior_tick(
                identity.0,
                identity.1,
                identity.2,
                handle,
                0.1,
                Out::from(&mut refused),
            ),
            StatusCode::InvalidArgument
        );
    })
    .expect("bind behavior world");

    let released = remove_owner_instances(
        &mut world,
        BehaviorOwner::new(entity, script_type_id.0, attachment_identity),
    );
    assert_eq!(released.instances, 1);
    assert!(released.exits.is_empty());
}

/// Runs an export that must succeed and returns the yield it wrote.
fn call(operation: impl FnOnce(Out<'_, FfiBehaviorYield>) -> StatusCode) -> FfiBehaviorYield {
    let mut yielded = blank_yield();
    assert_eq!(operation(Out::from(&mut yielded)), StatusCode::Ok);
    yielded
}

fn read_state(identity: (FfiEntity, u64, u64), handle: u64) -> FfiBehaviorState {
    let mut state = blank_state();
    assert_eq!(
        acacia_behavior_get_state(
            identity.0,
            identity.1,
            identity.2,
            handle,
            Out::from(&mut state),
        ),
        StatusCode::Ok
    );
    state
}

fn condition_vm() -> BehaviorVm {
    BehaviorVm::new(
        BehaviorGraph::from_runtime_bytes(&condition_graph()).expect("compile condition graph"),
    )
}

fn condition_graph() -> Vec<u8> {
    leaf_graph(BtNodeKind::Condition)
}

fn task_graph() -> Vec<u8> {
    leaf_graph(BtNodeKind::Task)
}

fn leaf_graph(kind: BtNodeKind) -> Vec<u8> {
    let mut bytes = b"ACBG".to_vec();
    bytes.extend_from_slice(&1_u16.to_le_bytes());
    bytes.extend_from_slice(&0_u16.to_le_bytes());
    bytes.push(0);
    push_expected_string(&mut bytes, "Root");
    bytes.extend_from_slice(&1_u32.to_le_bytes());
    push_expected_string(&mut bytes, "Root");
    bytes.push(1);
    bytes.push(kind as u8);
    bytes.push(1);
    push_expected_string(&mut bytes, "Ready");
    bytes.push(0);
    bytes.push(0);
    bytes.extend_from_slice(&(-1_i32).to_le_bytes());
    bytes.extend_from_slice(&0_f32.to_le_bytes());
    bytes.extend_from_slice(&0_u32.to_le_bytes());
    bytes
}

fn push_expected_string(bytes: &mut Vec<u8>, value: &str) {
    bytes.extend_from_slice(&(value.len() as u32).to_le_bytes());
    bytes.extend_from_slice(value.as_bytes());
}
