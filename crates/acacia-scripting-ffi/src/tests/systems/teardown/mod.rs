use acacia_core::engine::EntityBits;
use std::cell::{Cell, RefCell};
use std::panic::{AssertUnwindSafe, catch_unwind};

use acacia_core::{Entity, Resource};
use acacia_scripting_core::dispatch::ScriptDispatcher;
use acacia_scripting_core::ffi::world_ptr;
use acacia_scripting_core::managed_dispatch::{
    ActiveManagedDispatchSerial, DispatchControlBatch, ManagedDispatchState, dispatch_controls,
    dispatch_or_defer_controls,
};
use acacia_scripting_core::script_commands::{self, CoreCommand};
use acacia_scripting_core::script_fatal::{self, EngineAccessFatal, EngineAccessViolation};
use acacia_scripting_core::script_packet::{
    DispatchControlRecord, DispatchLifecycleEntry, Opcode, PACKET_FLAG_RESPONSE, PACKET_HEADER_BYTES, PacketHeader,
    PacketStatus, PacketView, ScriptDispatchControl, ScriptStorageEpoch,
};
use acacia_scripting_core::script_slot::ScriptSlot;
use acacia_scripting_core::script_type_map::ScriptTypeMap;
use acacia_scripting_core::{ManagedScriptEntry, ManagedScriptStore};
use {
    acacia_script_fields::reference_table::GCHandle,
    acacia_scripting_core::script_host::{CallbackMask, ScriptTypeId},
};

use super::*;
use crate::systems::index::{ScriptDispatchIndex, ensure_dispatch_index};

mod detach_hooks;
mod reentry;

const TEST_LAYOUT_FINGERPRINT: u64 = 0x98ef_6c84_043d_8621;
const ROOT_FATAL_MESSAGE: &str = "despawn teardown root fatal";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Behavior {
    Idle,
    ObserveDeferredOrder,
    Fatal,
}

/// One thing a teardown did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Disabled(Entity, ScriptTypeId),
    Destroyed(Entity, ScriptTypeId),
    Detached(Entity, ScriptTypeId, u64),
    EntityDestroyed(Entity),
}

thread_local! {
    static STEPS: RefCell<Vec<Step>> = const { RefCell::new(Vec::new()) };
    static BEHAVIOR: Cell<Behavior> = const { Cell::new(Behavior::Idle) };
    static DESTROY_RELEASES: Cell<u32> = const { Cell::new(0) };
    static ENTITY_DESTROYED_CALLS: Cell<u32> = const { Cell::new(0) };
    static PUMP_CALLS: Cell<u32> = const { Cell::new(0) };
}

#[derive(Debug)]
struct DeferredCleanupObservation {
    store_entry_was_absent: bool,
}

impl Resource for DeferredCleanupObservation {}

unsafe extern "C" fn teardown_dispatch(packet_ptr: *mut u8, packet_len: u32) -> u32 {
    if packet_ptr.is_null() || packet_len < PACKET_HEADER_BYTES as u32 {
        return u32::from(PacketStatus::InvalidPacket);
    }
    // SAFETY: the teardown tests install this mock only as `ScriptDispatcher::dispatch_packet`, and
    // the native teardown control crossing calls it with the pointer and exact length of its own
    // mutably borrowed packet Vec. With the null check above, the bytes are initialized, writable,
    // and exclusive to this callback; u8 needs no alignment.
    let packet = unsafe { std::slice::from_raw_parts_mut(packet_ptr, packet_len as usize) };
    let (request, destroy_entries, entity_destroyed) = {
        let view = match PacketView::decode_request(packet) {
            Ok(view) => view,
            Err(_) => return u32::from(PacketStatus::InvalidPacket),
        };
        let request = view.header();
        if request.opcode != Opcode::DispatchControl {
            (request, Vec::new(), false)
        } else {
            if view.validate_top_level::<DispatchControlRecord>().is_err() {
                return u32::from(PacketStatus::InvalidPacket);
            }
            let controls = match view.records::<DispatchControlRecord>(
                request.records_offset,
                request.record_count,
                "teardown test controls",
            ) {
                Ok(controls) => controls,
                Err(_) => return u32::from(PacketStatus::InvalidPacket),
            };
            let mut destroy_entries = Vec::new();
            let mut entity_destroyed = false;
            for control in controls {
                match control.control {
                    kind @ (ScriptDispatchControl::Disable | ScriptDispatchControl::Destroy) => {
                        let entries = match view.records::<DispatchLifecycleEntry>(
                            control.entries_offset,
                            control.entry_count,
                            "teardown test lifecycle entries",
                        ) {
                            Ok(entries) => entries,
                            Err(_) => return u32::from(PacketStatus::InvalidPacket),
                        };
                        let destroys = kind == ScriptDispatchControl::Destroy;
                        for entry in &entries {
                            let entity = entity_from_bits(entry.entity_bits);
                            let script_type = ScriptTypeId::from_raw_unchecked(entry.script_type_id);
                            record(if destroys {
                                Step::Destroyed(entity, script_type)
                            } else {
                                Step::Disabled(entity, script_type)
                            });
                        }
                        if destroys {
                            destroy_entries.extend_from_slice(&entries);
                        }
                    }
                    ScriptDispatchControl::EntityDestroyed => {
                        record(Step::EntityDestroyed(entity_from_bits(control.context_entity_bits)));
                        entity_destroyed = true;
                    }
                    ScriptDispatchControl::PumpEvents => {
                        PUMP_CALLS.with(|count| count.set(count.get() + 1));
                    }
                    _ => {}
                }
            }
            (request, destroy_entries, entity_destroyed)
        }
    };

    let behavior = BEHAVIOR.with(Cell::get);
    for entry in destroy_entries {
        DESTROY_RELEASES.with(|count| count.set(count.get() + 1));
        match behavior {
            Behavior::ObserveDeferredOrder => queue_order_observation(entry),
            Behavior::Fatal => queue_then_report_fatal(entry),
            Behavior::Idle => {}
        }
    }
    if entity_destroyed {
        ENTITY_DESTROYED_CALLS.with(|count| count.set(count.get() + 1));
    }

    packet.fill(0);
    let response = PacketHeader {
        opcode: request.opcode,
        flags: PACKET_FLAG_RESPONSE,
        status: PacketStatus::Ok,
        used_bytes: PACKET_HEADER_BYTES as u32,
        required_bytes: PACKET_HEADER_BYTES as u32,
        record_count: 0,
        records_offset: 0,
        payload_offset: 0,
        payload_length: 0,
        request_id: request.request_id,
        transaction_id: 0,
        storage_epoch: request.storage_epoch,
    };
    if response.encode(packet).is_err() {
        return u32::from(PacketStatus::Internal);
    }
    u32::from(PacketStatus::Ok)
}

fn queue_order_observation(entry: DispatchLifecycleEntry) {
    let entity = entity_from_bits(entry.entity_bits);
    let script_type = ScriptTypeId::from_raw_unchecked(entry.script_type_id);
    script_commands::push_world_command(move |world| {
        let store_entry_was_absent = world
            .get_resource::<ManagedScriptStore>()
            .is_none_or(|store| !store.contains(entity, script_type));
        world.insert_resource(DeferredCleanupObservation { store_entry_was_absent });
    });
}

fn queue_then_report_fatal(entry: DispatchLifecycleEntry) {
    let entity = entity_from_bits(entry.entity_bits);
    script_commands::push_command(CoreCommand::Despawn(entity));
    script_commands::push_world_command(|world| {
        world.insert_resource(DeferredCleanupObservation {
            store_entry_was_absent: false,
        });
    });
    struct FatalDomainCommand;
    crate::domain_commands::register_domain_command::<FatalDomainCommand>(|_, _| {
        panic!("fatal teardown must discard queued domain effects");
    });
    crate::domain_commands::push_domain_command(FatalDomainCommand);
    let queued = world_ptr::with_world_mut(|world| {
        dispatch_or_defer_controls(
            world,
            vec![DispatchControlBatch::Empty(ScriptDispatchControl::PumpEvents)],
        )
    });
    assert_eq!(queued, Some(true));
    script_fatal::report(EngineAccessFatal {
        violation: EngineAccessViolation::DeadEntity,
        entity_bits: entry.entity_bits,
        script_type_id: entry.script_type_id,
        message: ROOT_FATAL_MESSAGE.to_owned(),
    });
}

#[test]
fn deferred_teardown_commands_run_after_native_script_cleanup() {
    reset_test_state(Behavior::ObserveDeferredOrder);
    let (mut world, entity, _) = setup_world();

    assert!(world.despawn(entity));

    let observation = world
        .get_resource::<DeferredCleanupObservation>()
        .expect("deferred teardown command did not run");
    assert!(observation.store_entry_was_absent);
    assert_eq!(destroy_releases(), 1);
    assert_eq!(entity_destroyed_calls(), 1);
    assert!(script_commands::take_commands().is_empty());
    assert!(crate::domain_commands::take_domain_commands().is_empty());
    reset_test_state(Behavior::Idle);
}

#[test]
fn fatal_teardown_completes_native_cleanup_and_preserves_root_panic() {
    reset_test_state(Behavior::Fatal);
    let (mut world, entity, script_type) = setup_world();
    let rebuilds = world.resource::<ScriptDispatchIndex>().rebuild_count();
    let epoch_before = world.resource::<ScriptStorageEpoch>().get();

    let result = catch_unwind(AssertUnwindSafe(|| world.despawn(entity)));
    let payload = result.expect_err("managed teardown fatal must unwind despawn");
    let message = panic_message(payload.as_ref());

    assert!(message.contains(ROOT_FATAL_MESSAGE), "{message}");
    assert_eq!(destroy_releases(), 1, "Destroy must release exactly once");
    assert_eq!(
        entity_destroyed_calls(),
        0,
        "a poisoned dispatcher must not receive cleanup notifications"
    );
    assert!(!world.resource::<ManagedScriptStore>().contains(entity, script_type));
    assert!(ensure_dispatch_index(&mut world));
    let index = world.resource::<ScriptDispatchIndex>();
    assert_eq!(index.rebuild_count(), rebuilds);
    assert_eq!(index.ordered().count(), 0);
    drop(index);
    assert_ne!(world.resource::<ScriptStorageEpoch>().get(), epoch_before);
    assert!(world.get_resource::<ActiveManagedDispatchSerial>().is_none());
    assert_eq!(
        world.resource::<ManagedDispatchState>().crossing_count(),
        1,
        "the fatal lifecycle crossing must restore dispatch state"
    );
    assert!(acacia_scripting_core::managed_dispatch::is_managed_dispatch_poisoned(
        &world
    ));
    assert!(world.get_resource::<DeferredCleanupObservation>().is_none());
    assert!(script_commands::take_commands().is_empty());
    assert!(crate::domain_commands::take_domain_commands().is_empty());
    assert!(!script_fatal::is_pending());
    assert!(world_ptr::current_world_address().is_none());
    assert!(!dispatch_controls(
        &mut world,
        &[DispatchControlBatch::Empty(ScriptDispatchControl::PumpEvents,)],
    ));
    assert_eq!(PUMP_CALLS.with(Cell::get), 0);
    assert_eq!(world.resource::<ManagedDispatchState>().crossing_count(), 1);

    acacia_scripting_core::managed_dispatch::reset_managed_dispatch_after_play_exit(&mut world);
    assert!(dispatch_controls(
        &mut world,
        &[DispatchControlBatch::Empty(ScriptDispatchControl::PumpEvents,)],
    ));
    assert_eq!(
        PUMP_CALLS.with(Cell::get),
        1,
        "the callback-deferred managed control must have been discarded"
    );
    assert_eq!(
        world.resource::<ManagedDispatchState>().crossing_count(),
        2,
        "a clean dispatch after teardown must reuse the restored state"
    );
    reset_test_state(Behavior::Idle);
}

fn setup_world() -> (World, Entity, ScriptTypeId) {
    let mut world = scriptless_world();
    let entity = world.spawn();
    let script_type = ScriptTypeId::from_raw_unchecked(0x4153_5049_5245);
    attach_script(&mut world, entity, script_type);
    assert!(ensure_dispatch_index(&mut world));
    (world, entity, script_type)
}

fn scriptless_world() -> World {
    let mut world = World::new();
    let mut dispatcher = ScriptDispatcher::new();
    dispatcher.dispatch_packet = Some(teardown_dispatch);
    world.insert_resource(dispatcher);
    world.insert_resource(ScriptStorageEpoch::default());
    world.insert_resource(ManagedScriptStore::new());
    world.insert_resource(ScriptTypeMap::new());
    install_script_teardown_observer(&mut world);
    world
}

fn attach_script(world: &mut World, entity: Entity, script_type: ScriptTypeId) {
    world.resource_mut::<ScriptTypeMap>().register(
        script_type,
        format!("DespawnTeardownTest{:x}", script_type.value()),
        TEST_LAYOUT_FINGERPRINT,
        CallbackMask::ALL,
    );
    let mut slot = ScriptSlot::new(GCHandle(0x51), entity_bits(entity), CallbackMask::ALL);
    slot.started = 1;

    world
        .resource_mut::<ManagedScriptStore>()
        .insert(entity, script_type, ManagedScriptEntry::new(slot, Vec::new()), 0)
        .expect("test script must be unique");
    acacia_scripting_core::managed_component::attach(world, entity, script_type, true);
}

fn record(step: Step) {
    STEPS.with_borrow_mut(|steps| steps.push(step));
}

fn reset_test_state(behavior: Behavior) {
    BEHAVIOR.with(|value| value.set(behavior));
    DESTROY_RELEASES.with(|value| value.set(0));
    ENTITY_DESTROYED_CALLS.with(|value| value.set(0));
    PUMP_CALLS.with(|value| value.set(0));
    STEPS.take();
    let _ = script_commands::take_commands();
    let _ = crate::domain_commands::take_domain_commands();
    script_fatal::clear();
}

fn destroy_releases() -> u32 {
    DESTROY_RELEASES.with(Cell::get)
}

fn entity_destroyed_calls() -> u32 {
    ENTITY_DESTROYED_CALLS.with(Cell::get)
}

fn entity_bits(entity: Entity) -> u64 {
    (u64::from(entity.generation()) << 32) | u64::from(entity.index())
}

fn entity_from_bits(bits: u64) -> Entity {
    Entity::new(bits as u32, (bits >> 32) as u32)
}

fn panic_message(payload: &(dyn std::any::Any + Send)) -> &str {
    payload
        .downcast_ref::<String>()
        .map(String::as_str)
        .or_else(|| payload.downcast_ref::<&'static str>().copied())
        .unwrap_or("non-string panic payload")
}
