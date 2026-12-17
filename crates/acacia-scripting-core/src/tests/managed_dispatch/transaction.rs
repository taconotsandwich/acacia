use std::cell::{Cell, RefCell};
use std::panic::{AssertUnwindSafe, catch_unwind};

use acacia_ecs::World;

use super::super::*;
use super::support::{CAPTURE, FATAL_RESPONSE, mock_dispatch, phase_entry, world};
use crate::dispatch::ScriptDispatcher;
use crate::ffi::world_ptr::{enter_world, with_active_world};
use crate::script_packet::{
    DispatchControlRecord, DispatchLifecycleEntry, MAX_PHASE_ENTRIES, Opcode, PacketView, ScriptDispatchControl,
    ScriptDispatchPhase,
};

thread_local! {
    static NESTED_MODE: Cell<u8> = const { Cell::new(0) };
    static NESTED_STATUSES: RefCell<Vec<bool>> = const { RefCell::new(Vec::new()) };
    static CONTROL_COMPLETED: Cell<bool> = const { Cell::new(false) };
    static NESTED_GC_HANDLE_RELEASES: Cell<u64> = const { Cell::new(0) };
}

fn nested_lifecycle(control: ScriptDispatchControl) -> DispatchControlBatch {
    DispatchControlBatch::Lifecycle {
        control,
        entries: vec![DispatchLifecycleEntry {
            gc_handle: 91,
            entity_bits: 92,
            script_type_id: 93,
        }],
    }
}

unsafe extern "C" fn nested_dispatch(packet_ptr: *mut u8, packet_len: u32) -> u32 {
    // SAFETY: `nested_world` installs `nested_dispatch` as the world's `ScriptDispatcher`, so only
    // `managed_dispatch::invoke` calls it, lending `state.packet` (sized by `ensure_capacity` to at
    // most `MAX_PACKET_BYTES`, request encoded) with its full length. That state is out of the
    // world during the crossing, so the nested dispatches below cannot reach this buffer.
    let packet = unsafe { std::slice::from_raw_parts_mut(packet_ptr, packet_len as usize) };
    let view = PacketView::decode_request(packet).expect("valid nested reverse request");
    let header = view.header();
    let control = if header.opcode == Opcode::DispatchControl {
        Some(
            view.records::<DispatchControlRecord>(header.records_offset, header.record_count, "nested controls")
                .expect("nested control records")[0]
                .control,
        )
    } else {
        None
    };
    let mode = NESTED_MODE.with(Cell::get);
    if mode == 1 && header.opcode == Opcode::DispatchPhase {
        let disabled =
            nested_controls(|world| dispatch_controls(world, &[nested_lifecycle(ScriptDispatchControl::Disable)]));
        let enabled =
            nested_controls(|world| dispatch_controls(world, &[nested_lifecycle(ScriptDispatchControl::Enable)]));
        NESTED_STATUSES.with(|statuses| statuses.borrow_mut().extend([disabled, enabled]));
    } else if mode == 2 {
        let next = match control {
            None => Some(ScriptDispatchControl::Disable),
            Some(ScriptDispatchControl::Disable) => Some(ScriptDispatchControl::Enable),
            Some(ScriptDispatchControl::Enable) => Some(ScriptDispatchControl::Disable),
            _ => None,
        };
        if let Some(next) = next {
            let accepted = nested_controls(|world| dispatch_controls(world, &[nested_lifecycle(next)]));
            NESTED_STATUSES.with(|statuses| statuses.borrow_mut().push(accepted));
        }
    } else if mode == 3 && header.opcode == Opcode::DispatchPhase {
        let accepted = nested_controls(|world| {
            dispatch_controls_then(world, vec![nested_lifecycle(ScriptDispatchControl::Destroy)], |_| {
                CONTROL_COMPLETED.with(|completed| completed.set(true))
            })
        });
        NESTED_STATUSES.with(|statuses| statuses.borrow_mut().push(accepted));
        FATAL_RESPONSE.with(|fatal| fatal.set(true));
    } else if mode == 4 && header.opcode == Opcode::DispatchPhase {
        let entries = (0..MAX_PHASE_ENTRIES)
            .map(|index| DispatchLifecycleEntry {
                gc_handle: index as u64 + 1,
                entity_bits: index as u64 + 2,
                script_type_id: index as u64 + 3,
            })
            .collect();
        let accepted = nested_controls(|world| {
            dispatch_controls(
                world,
                &[DispatchControlBatch::Lifecycle {
                    control: ScriptDispatchControl::Disable,
                    entries,
                }],
            )
        });
        NESTED_STATUSES.with(|statuses| statuses.borrow_mut().push(accepted));
    } else if mode == 5 && header.opcode == Opcode::DispatchPhase {
        let handles = (1..=NESTED_GC_HANDLE_RELEASES.with(Cell::get)).collect();
        let accepted =
            nested_controls(|world| dispatch_controls(world, &[DispatchControlBatch::ReleaseGCHandles { handles }]));
        NESTED_STATUSES.with(|statuses| statuses.borrow_mut().push(accepted));
    }
    // SAFETY: `mock_dispatch` has this callback's packet contract and gets the very `packet_ptr`
    // and `packet_len` this call was lent; `packet` and `view` from above are not used again, so
    // the buffer has a single live borrow when the mock rebuilds its slice.
    unsafe { mock_dispatch(packet_ptr, packet_len) }
}

/// Run a nested control call the way native code that a managed callback
/// invokes does: on the world the root dispatch's crossing lent.
fn nested_controls(call: impl FnOnce(&mut World) -> bool) -> bool {
    with_active_world(call).expect("the root dispatch crossing lends the scoped world")
}

/// Run a root dispatch the way the host does: inside the world scope, so its
/// managed crossing lends the world to `nested_dispatch`.
fn root_dispatch(world: &mut World) -> bool {
    enter_world(world, |scope| {
        scope.with_mut(|world| dispatch_phase(world, ScriptDispatchPhase::Update, 0.0, &[phase_entry(0)]))
    })
    .expect("no world is bound on the test thread")
}

fn nested_world(mode: u8) -> World {
    let mut world = world();
    world.insert_resource(ScriptDispatcher {
        dispatch_packet: Some(nested_dispatch),
    });
    NESTED_MODE.with(|value| value.set(mode));
    NESTED_STATUSES.with(|statuses| statuses.borrow_mut().clear());
    CONTROL_COMPLETED.with(|completed| completed.set(false));
    world
}

#[test]
fn nested_control_calls_drain_fifo_after_root_dispatch() {
    let mut world = nested_world(1);

    assert!(root_dispatch(&mut world));

    assert_eq!(
        NESTED_STATUSES.with(|statuses| statuses.borrow().clone()),
        vec![true, true]
    );
    CAPTURE.with(|capture| {
        let controls = capture
            .borrow()
            .controls
            .iter()
            .flatten()
            .map(|record| record.control)
            .collect::<Vec<_>>();
        assert_eq!(
            controls,
            vec![ScriptDispatchControl::Disable, ScriptDispatchControl::Enable]
        );
    });
    let queue = world
        .get_resource::<DeferredManagedControlCalls>()
        .expect("deferred control queue");
    assert!(queue.calls.is_empty());
    assert!(!queue.draining);
}

#[test]
fn alternating_nested_controls_hit_budget_clear_queue_and_poison() {
    crate::script_fatal::clear();
    let mut world = nested_world(2);

    assert!(!root_dispatch(&mut world));

    let statuses = NESTED_STATUSES.with(|statuses| statuses.borrow().clone());
    assert_eq!(statuses.len(), MAX_DEFERRED_CONTROL_CALLS + 1);
    assert!(statuses[..MAX_DEFERRED_CONTROL_CALLS].iter().all(|accepted| *accepted));
    assert!(!statuses[MAX_DEFERRED_CONTROL_CALLS]);
    let queue = world
        .get_resource::<DeferredManagedControlCalls>()
        .expect("deferred control queue");
    assert!(queue.calls.is_empty());
    assert!(!queue.draining);
    drop(queue);
    assert!(world.get_resource::<ManagedDispatchPoison>().is_some());
    let fatal = catch_unwind(AssertUnwindSafe(|| {
        bail_if_managed_dispatch_failed(&mut world);
    }));
    assert!(fatal.is_err());
    crate::script_fatal::clear();
}

#[test]
fn nested_payload_budget_rejects_large_call_and_poison() {
    crate::script_fatal::clear();
    let mut world = nested_world(4);

    assert!(!root_dispatch(&mut world));

    assert_eq!(NESTED_STATUSES.with(|statuses| statuses.borrow().clone()), vec![false]);
    let queue = world
        .get_resource::<DeferredManagedControlCalls>()
        .expect("deferred control queue");
    assert!(queue.calls.is_empty());
    assert!(!queue.draining);
    assert_eq!(queue.accepted_work_items, 0);
    drop(queue);
    assert!(world.get_resource::<ManagedDispatchPoison>().is_some());
    let fatal = catch_unwind(AssertUnwindSafe(|| {
        bail_if_managed_dispatch_failed(&mut world);
    }));
    assert!(fatal.is_err());
    crate::script_fatal::clear();
}

#[test]
fn fatal_root_dispatch_drops_staged_completion_and_poison_rejects_crossings() {
    crate::script_fatal::clear();
    let mut world = nested_world(3);

    let result = catch_unwind(AssertUnwindSafe(|| root_dispatch(&mut world)));

    assert!(result.is_err());
    assert_eq!(NESTED_STATUSES.with(|statuses| statuses.borrow().clone()), vec![true]);
    assert!(!CONTROL_COMPLETED.with(Cell::get));
    let queue = world
        .get_resource::<DeferredManagedControlCalls>()
        .expect("deferred control queue");
    assert!(queue.calls.is_empty());
    assert!(!queue.draining);
    drop(queue);
    assert!(world.get_resource::<ManagedDispatchPoison>().is_some());
    FATAL_RESPONSE.with(|fatal| fatal.set(false));
    assert!(!dispatch_controls(
        &mut world,
        &[nested_lifecycle(ScriptDispatchControl::Destroy)],
    ));
    assert!(!CONTROL_COMPLETED.with(Cell::get));
    crate::script_fatal::clear();
}

#[test]
fn a_gc_handle_release_during_a_dispatch_crosses_after_it() {
    let mut world = nested_world(5);
    NESTED_GC_HANDLE_RELEASES.with(|count| count.set(2));

    assert!(root_dispatch(&mut world));

    assert_eq!(NESTED_STATUSES.with(|statuses| statuses.borrow().clone()), vec![true]);
    CAPTURE.with(|capture| assert_eq!(capture.borrow().gc_handle_releases, [vec![1, 2]]));
}

#[test]
fn a_deferred_gc_handle_release_counts_each_handle_against_the_budget() {
    crate::script_fatal::clear();
    let mut world = nested_world(5);
    NESTED_GC_HANDLE_RELEASES.with(|count| count.set(MAX_PHASE_ENTRIES as u64));

    assert!(!root_dispatch(&mut world));

    assert_eq!(NESTED_STATUSES.with(|statuses| statuses.borrow().clone()), vec![false]);
    CAPTURE.with(|capture| assert!(capture.borrow().gc_handle_releases.is_empty()));
    assert!(world.get_resource::<ManagedDispatchPoison>().is_some());
    let fatal = catch_unwind(AssertUnwindSafe(|| {
        bail_if_managed_dispatch_failed(&mut world);
    }));
    assert!(fatal.is_err());
    crate::script_fatal::clear();
}
