use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use acacia_ecs::{LogicalAccessKey, Resource, World};
use acacia_scripting_core::ffi::time::{
    acacia_time_get_delta_time, acacia_time_get_elapsed, acacia_time_get_frame_count, acacia_time_get_paused,
    acacia_time_get_scale, acacia_time_set_paused, acacia_time_set_scale,
};
use acacia_scripting_core::ffi::world_ptr;
use acacia_scripting_core::managed_dispatch::{DispatchControlBatch, ManagedDispatchState};
use acacia_scripting_core::managed_lifecycle::{
    MANAGED_SCRIPT_STATE_DOMAIN, ManagedLifecycleDescriptor, ManagedLifecycleRegistry,
};
use acacia_scripting_core::script_host::{CallbackMask, ScriptTypeId};
use acacia_scripting_core::script_packet::{
    DispatchAttachmentEntry, DispatchControlRecord, DispatchLifecycleEntry, Opcode, PACKET_FLAG_RESPONSE,
    PACKET_HEADER_BYTES, PacketHeader, PacketStatus, PacketView, ScriptDispatchControl, ScriptStorageEpoch,
};
use acacia_scripting_core::{FfiBool, ScriptDispatcher, ScriptTypeMap, StatusCode, script_commands};

use super::{ManagedLifecycleEvent, dispatch_lifecycle_transition};

pub(super) static TEST_LOCK: Mutex<()> = Mutex::new(());
static CALLS: Mutex<Vec<ObservedCall>> = Mutex::new(Vec::new());
static SEQUENCE: AtomicUsize = AtomicUsize::new(0);
static ACTIVE: AtomicUsize = AtomicUsize::new(0);
pub(super) static MAX_ACTIVE: AtomicUsize = AtomicUsize::new(0);
/// The script types whose callbacks wait for a second running callback; see [`holds`].
pub(super) static HOLD_TYPES: AtomicU64 = AtomicU64::new(0);
pub(super) static REENTER_ATTACHMENT: AtomicBool = AtomicBool::new(false);
pub(super) static NESTED_DEFERRED: AtomicBool = AtomicBool::new(false);
pub(super) static ADVANCE_FALLBACK_EPOCH: AtomicBool = AtomicBool::new(false);
pub(super) static QUEUE_WORLD_COMMAND: AtomicBool = AtomicBool::new(false);
/// The script type whose callback answers with a failed packet; zero for none.
pub(super) static FAIL_TYPE: AtomicU64 = AtomicU64::new(0);
/// The scale and pause each listed script type's callback sets.
static CLOCK_SETS: Mutex<Vec<(u64, f32, bool)>> = Mutex::new(Vec::new());

pub(super) struct LifecycleCommandApplied;

impl Resource for LifecycleCommandApplied {}

/// What one callback read from the script clock, the statuses of the scale and
/// pause sets it made, if it made them, and the scale and pause it read after.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct ObservedClock {
    pub(super) elapsed: f64,
    pub(super) delta: f32,
    pub(super) frame: u64,
    pub(super) read: (f32, bool),
    pub(super) sets: Option<(StatusCode, StatusCode)>,
    pub(super) left: (f32, bool),
}

#[derive(Clone, Copy, Debug)]
pub(super) struct ObservedCall {
    pub(super) control: ScriptDispatchControl,
    pub(super) script_type_id: u64,
    pub(super) attachment_identity: u64,
    pub(super) storage_epoch: u64,
    pub(super) world_available: bool,
    pub(super) clock: ObservedClock,
    pub(super) started: usize,
    pub(super) finished: usize,
}

unsafe extern "C" fn capture_dispatch(packet_ptr: *mut u8, packet_len: u32) -> u32 {
    // SAFETY: this mock is only installed as `ScriptDispatcher::dispatch_packet`, which the native
    // phase and control crossings call with the non-null pointer and exact length of their own
    // packet Vec, mutably borrowed for the call, so the slice covers initialized, writable bytes no
    // one else touches until the callback returns; u8 needs no alignment.
    let packet = unsafe { std::slice::from_raw_parts_mut(packet_ptr, packet_len as usize) };
    let request_header = match PacketView::decode_request(packet) {
        Ok(request) => request.header(),
        Err(_) => return u32::from(PacketStatus::InvalidPacket),
    };
    let observations = match decode_observations(packet) {
        Some(observations) => observations,
        None => return u32::from(PacketStatus::InvalidPacket),
    };
    let world_available = world_ptr::with_world(|_| ()).is_some();
    if world_available && ADVANCE_FALLBACK_EPOCH.swap(false, Ordering::AcqRel) {
        let _ = world_ptr::with_world_mut(|world| {
            let _ = world.resource_mut::<ScriptStorageEpoch>().advance();
        });
    }
    let observed_types = observations.iter().map(|(_, id, _)| *id).collect::<Vec<_>>();
    let started = SEQUENCE.fetch_add(1, Ordering::AcqRel) + 1;
    let active = ACTIVE.fetch_add(1, Ordering::AcqRel) + 1;
    MAX_ACTIVE.fetch_max(active, Ordering::AcqRel);
    if !world_available && holds(&HOLD_TYPES, observations.iter().map(|(_, id, _)| *id)) {
        hold_until_overlap(&MAX_ACTIVE);
    }

    if REENTER_ATTACHMENT.swap(false, Ordering::AcqRel) {
        let deferred = world_ptr::with_world_mut(|world| {
            dispatch_lifecycle_transition(
                world,
                vec![DispatchControlBatch::Attachments {
                    entries: vec![attachment_entry(202)],
                }],
                &[],
            )
        });
        NESTED_DEFERRED.store(deferred == Some(true), Ordering::Release);
    }
    if QUEUE_WORLD_COMMAND.swap(false, Ordering::AcqRel) {
        script_commands::push_world_command(|world| {
            world.insert_resource(LifecycleCommandApplied);
        });
    }

    let clock = observe_clock(&observed_types);
    std::thread::sleep(Duration::from_millis(5));
    ACTIVE.fetch_sub(1, Ordering::AcqRel);
    let finished = SEQUENCE.fetch_add(1, Ordering::AcqRel) + 1;
    CALLS
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .extend(
            observations
                .into_iter()
                .map(|(control, type_id, attachment)| ObservedCall {
                    control,
                    script_type_id: type_id,
                    attachment_identity: attachment,
                    storage_epoch: request_header.storage_epoch,
                    world_available,
                    clock,
                    started,
                    finished,
                }),
        );

    let fail_type = FAIL_TYPE.load(Ordering::Acquire);
    if fail_type != 0 && observed_types.contains(&fail_type) {
        return u32::from(PacketStatus::InvalidPacket);
    }
    packet.fill(0);
    PacketHeader {
        opcode: request_header.opcode,
        flags: PACKET_FLAG_RESPONSE,
        status: PacketStatus::Ok,
        used_bytes: PACKET_HEADER_BYTES as u32,
        required_bytes: PACKET_HEADER_BYTES as u32,
        record_count: 0,
        records_offset: 0,
        payload_offset: 0,
        payload_length: 0,
        request_id: request_header.request_id,
        transaction_id: 0,
        storage_epoch: request_header.storage_epoch,
    }
    .encode(packet)
    .expect("test response header");
    u32::from(PacketStatus::Ok)
}

/// Has the callback of `type_id` set the script clock's scale and pause.
pub(super) fn set_clock_in(type_id: u64, scale: f32, paused: bool) {
    CLOCK_SETS
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .push((type_id, scale, paused));
}

/// Reads the script clock as a callback of `type_ids` does, making the sets
/// [`set_clock_in`] listed for one of them.
fn observe_clock(type_ids: &[u64]) -> ObservedClock {
    let read = (acacia_time_get_scale(), acacia_time_get_paused());
    let set = CLOCK_SETS
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .iter()
        .find(|(setter, _, _)| type_ids.contains(setter))
        .map(|&(_, scale, paused)| (scale, paused));
    let sets = set.map(|(scale, paused)| {
        (
            acacia_time_set_scale(scale),
            acacia_time_set_paused(if paused { FfiBool::TRUE } else { FfiBool::FALSE }),
        )
    });
    ObservedClock {
        elapsed: acacia_time_get_elapsed(),
        delta: acacia_time_get_delta_time(),
        frame: acacia_time_get_frame_count(),
        read,
        sets,
        left: (acacia_time_get_scale(), acacia_time_get_paused()),
    }
}

/// The bits [`holds`] reads for `type_ids` (each below 64).
pub(super) fn hold_bits(type_ids: impl IntoIterator<Item = u64>) -> u64 {
    type_ids.into_iter().fold(0, |bits, id| bits | 1 << id)
}

/// Whether a mock callback without world access for `type_ids` waits in
/// [`hold_until_overlap`]: one of them is in `hold_types` ([`hold_bits`]). A test asserting
/// that declared callbacks overlap holds at least two types the schedule makes ready together;
/// the first of them to start then waits, and the next one starting releases it, however late
/// the pool picks either up.
pub(super) fn holds(hold_types: &AtomicU64, mut type_ids: impl Iterator<Item = u64>) -> bool {
    let bits = hold_types.load(Ordering::Acquire);
    type_ids.any(|id| id < 64 && bits & 1 << id != 0)
}

/// Keeps a mock callback running until a second one has started. Bounded, so a schedule that
/// never runs two callbacks at once fails the overlap assertion instead of hanging.
pub(super) fn hold_until_overlap(max_active: &AtomicUsize) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while max_active.load(Ordering::Acquire) < 2 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_micros(100));
    }
}

fn decode_observations(packet: &[u8]) -> Option<Vec<(ScriptDispatchControl, u64, u64)>> {
    let view = PacketView::decode_request(packet).ok()?;
    if view.header().opcode != Opcode::DispatchControl {
        return None;
    }
    view.validate_top_level::<DispatchControlRecord>().ok()?;
    let controls = view
        .records::<DispatchControlRecord>(
            view.header().records_offset,
            view.header().record_count,
            "event test controls",
        )
        .ok()?;
    let mut observations = Vec::new();
    for control in controls {
        if control.control == ScriptDispatchControl::BindAttachment {
            let entries = view
                .records::<DispatchAttachmentEntry>(
                    control.entries_offset,
                    control.entry_count,
                    "event test attachments",
                )
                .ok()?;
            observations.extend(
                entries
                    .iter()
                    .map(|entry| (control.control, entry.script_type_id, entry.attachment_identity)),
            );
        } else {
            let entries = view
                .records::<DispatchLifecycleEntry>(
                    control.entries_offset,
                    control.entry_count,
                    "event test lifecycle entries",
                )
                .ok()?;
            observations.extend(entries.iter().map(|entry| (control.control, entry.script_type_id, 0)));
        }
    }
    Some(observations)
}

pub(super) fn test_world() -> World {
    let mut world = World::new();
    let mut dispatcher = ScriptDispatcher::new();
    dispatcher.dispatch_packet = Some(capture_dispatch);
    world.insert_resource(dispatcher);
    world.insert_resource(ManagedDispatchState::default());
    world.insert_resource(ScriptStorageEpoch::default());
    world.insert_resource(ScriptTypeMap::new());
    world.insert_resource(ManagedLifecycleRegistry::new());
    world
}

pub(super) fn reset_capture() {
    CALLS.lock().unwrap_or_else(|error| error.into_inner()).clear();
    SEQUENCE.store(0, Ordering::Release);
    ACTIVE.store(0, Ordering::Release);
    MAX_ACTIVE.store(0, Ordering::Release);
    HOLD_TYPES.store(0, Ordering::Release);
    REENTER_ATTACHMENT.store(false, Ordering::Release);
    NESTED_DEFERRED.store(false, Ordering::Release);
    ADVANCE_FALLBACK_EPOCH.store(false, Ordering::Release);
    QUEUE_WORLD_COMMAND.store(false, Ordering::Release);
    FAIL_TYPE.store(0, Ordering::Release);
    CLOCK_SETS.lock().unwrap_or_else(|error| error.into_inner()).clear();
}

pub(super) fn register_type(world: &mut World, type_id: u64, order: i32, callbacks: &[u16], declared: bool) {
    let type_id = ScriptTypeId::from_raw_unchecked(type_id);
    world.resource_mut::<ScriptTypeMap>().register(
        type_id,
        format!("Game.Script{}", type_id.value()),
        0x8195_4b12_0000_0000 | type_id.value(),
        CallbackMask(callbacks.iter().fold(0, |mask, callback| mask | callback)),
    );
    world
        .resource_mut::<ScriptTypeMap>()
        .set_execution_order(type_id, order);
    for callback in callbacks {
        let descriptor = if declared {
            ManagedLifecycleDescriptor::declared(
                Vec::new(),
                vec![LogicalAccessKey::new(MANAGED_SCRIPT_STATE_DOMAIN, type_id.value())],
            )
            .expect("unique test access key")
        } else {
            ManagedLifecycleDescriptor::world_exclusive()
        };
        world
            .resource_mut::<ManagedLifecycleRegistry>()
            .register(type_id, *callback, descriptor)
            .expect("valid lifecycle callback");
    }
}

const fn lifecycle_entry(type_id: u64) -> DispatchLifecycleEntry {
    DispatchLifecycleEntry {
        gc_handle: type_id + 100,
        entity_bits: type_id + 200,
        script_type_id: type_id,
    }
}

pub(super) const fn attachment_entry(identity: u64) -> DispatchAttachmentEntry {
    DispatchAttachmentEntry {
        gc_handle: identity + 100,
        entity_bits: identity + 200,
        script_type_id: 1,
        attachment_identity: identity,
        enabled: 1,
        fixed_blob: acacia_scripting_core::script_packet::DispatchFixedBlob {
            page: 0,
            word_offset: 0,
            len: 0,
            generation: 0,
        },
    }
}

pub(super) fn event(control: ScriptDispatchControl, type_id: u64) -> ManagedLifecycleEvent {
    ManagedLifecycleEvent::new(control, lifecycle_entry(type_id))
}

pub(super) fn calls() -> Vec<ObservedCall> {
    let mut calls = CALLS.lock().unwrap_or_else(|error| error.into_inner()).clone();
    calls.sort_by_key(|call| call.started);
    calls
}

pub(super) fn assert_order_barriers(calls: &[ObservedCall], control: ScriptDispatchControl) {
    let finish = |types: &[u64]| {
        calls
            .iter()
            .filter(|call| control == call.control && types.contains(&call.script_type_id))
            .map(|call| call.finished)
            .max()
            .expect("order group finished")
    };
    let start = |types: &[u64]| {
        calls
            .iter()
            .filter(|call| control == call.control && types.contains(&call.script_type_id))
            .map(|call| call.started)
            .min()
            .expect("order group started")
    };
    assert!(finish(&[1]) < start(&[2, 3]));
    assert!(finish(&[2, 3]) < start(&[4]));
}
