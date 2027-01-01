use std::cell::{Cell, RefCell};

use acacia_core::Entity;
use acacia_ecs::world::World;
use acacia_scripting_core::script_commands;
use acacia_scripting_core::script_fatal;
use acacia_scripting_core::script_packet::{
    DispatchAttachmentEntry, DispatchControlRecord, DispatchLifecycleEntry, DispatchPhaseEntry, DispatchPhaseRecord,
    Opcode, PACKET_FLAG_RESPONSE, PACKET_HEADER_BYTES, PHASE_ENTRY_FLAG_INVOKE, PHASE_ENTRY_FLAG_START, PacketHeader,
    PacketStatus, PacketView, ScriptDispatchControl, ScriptDispatchPhase, ScriptStorageEpoch, WireResult,
};
use acacia_scripting_core::script_slot::ScriptSlot;
use acacia_scripting_core::script_type_map::ScriptTypeMap;
use acacia_scripting_core::{FfiBool, FfiEntity, FfiScriptTypeId, StatusCode};
use acacia_scripting_core::{ManagedScriptEntry, ManagedScriptStore};
use {
    acacia_script_fields::reference_table::GCHandle,
    acacia_scripting_core::script_host::{CallbackMask, ScriptTypeId},
};

use super::slots::ScriptDispatchScratch;
use super::*;
use acacia_scripting_core::dispatch::ScriptDispatcher;
use acacia_scripting_core::ffi::world_ptr;

// ---------------------------------------------------------------------------
// Mock managed batch loop.
//
// `mock_dispatch_packet` is a faithful Rust port of the managed packet
// phase/control loops (Start, then phase callback):
// same flag gating, same overlay bracketing around Start
// and the phase callback, same frame bracketing around the whole batch, and
// the same fatal-stops-batch early return (`GuardWithFatalSignal` returning
// true maps to `script_fatal::is_pending()` flipping after a callback). The
// per-script behaviors are injected through thread-local hook cells so each
// test observes exactly what the managed loop would have dispatched.
// ---------------------------------------------------------------------------

type LifecycleHook = fn(u64, u64);
type PhaseHook = fn(u64, u64, f32);

const PHASE_UPDATE: u32 = 0;
const PHASE_FIXED_UPDATE: u32 = 1;
const PHASE_LATE_UPDATE: u32 = 2;
const TEST_LAYOUT_FINGERPRINT: u64 = 0x889b_f4eb_3dbf_c7f3;

thread_local! {
    static HOOK_START: Cell<Option<LifecycleHook>> = const { Cell::new(None) };
    static HOOK_UPDATE: Cell<Option<PhaseHook>> = const { Cell::new(None) };
    static HOOK_FIXED: Cell<Option<PhaseHook>> = const { Cell::new(None) };
    static HOOK_LATE: Cell<Option<PhaseHook>> = const { Cell::new(None) };
    /// One record per managed crossing: (phase, entry count). This is the
    /// crossing-count evidence: one entry per dispatched phase, regardless of
    /// how many scripts are live.
    static BATCH_CALLS: RefCell<Vec<(u32, i32)>> = const { RefCell::new(Vec::new()) };
}

unsafe extern "C" fn mock_dispatch_packet(packet_ptr: *mut u8, packet_len: u32) -> u32 {
    if packet_ptr.is_null() || packet_len < PACKET_HEADER_BYTES as u32 {
        return u32::from(PacketStatus::InvalidPacket);
    }
    // SAFETY: the systems tests install this mock only as `ScriptDispatcher::dispatch_packet`,
    // which the native crossings call with the pointer and exact length of their own mutably
    // borrowed packet Vec. With the null check above, the slice covers initialized, writable bytes
    // exclusive to this callback; u8 needs no alignment.
    let packet = unsafe { std::slice::from_raw_parts_mut(packet_ptr, packet_len as usize) };
    let request_header = match PacketHeader::decode(packet) {
        Ok(header) => header,
        Err(_) => return u32::from(PacketStatus::InvalidPacket),
    };
    let status = match PacketView::decode_request(packet) {
        Ok(view) => match view.header().opcode {
            Opcode::DispatchPhase => mock_dispatch_phase(&view),
            Opcode::DispatchControl => mock_dispatch_controls(&view),
            _ => Err(acacia_scripting_core::script_packet::WireError::InvalidSemantics(
                "test dispatcher received a non-dispatch opcode",
            )),
        }
        .map_or(PacketStatus::InvalidPacket, |()| PacketStatus::Ok),
        Err(_) => PacketStatus::InvalidPacket,
    };

    packet.fill(0);
    let response = PacketHeader {
        opcode: request_header.opcode,
        flags: PACKET_FLAG_RESPONSE,
        status,
        used_bytes: PACKET_HEADER_BYTES as u32,
        required_bytes: PACKET_HEADER_BYTES as u32,
        record_count: 0,
        records_offset: 0,
        payload_offset: 0,
        payload_length: 0,
        request_id: request_header.request_id,
        transaction_id: 0,
        storage_epoch: request_header.storage_epoch,
    };
    if response.encode(packet).is_err() {
        return u32::from(PacketStatus::Internal);
    }
    u32::from(status)
}

fn mock_dispatch_phase(view: &PacketView<'_>) -> WireResult<()> {
    view.validate_top_level::<DispatchPhaseRecord>()?;
    let header = view.header();
    let phase = view.records::<DispatchPhaseRecord>(header.records_offset, 1, "test phase")?[0];
    let entries = view.records::<DispatchPhaseEntry>(phase.entries_offset, phase.entry_count, "test phase entries")?;
    phase.validate_entries(&entries)?;
    let phase_number = u32::from(u16::from(phase.phase));
    BATCH_CALLS.with(|calls| {
        calls.borrow_mut().push((
            phase_number,
            i32::try_from(entries.len()).expect("test phase entry count exceeds i32"),
        ));
    });
    mock_frame_begin();
    mock_phase_passes(&entries, phase.phase, phase.delta_seconds);
    mock_frame_end();
    Ok(())
}

fn mock_phase_passes(entries: &[DispatchPhaseEntry], phase: ScriptDispatchPhase, delta_time: f32) {
    if phase == ScriptDispatchPhase::Update {
        for e in entries {
            if e.flags & PHASE_ENTRY_FLAG_START != 0 {
                script_commands::begin_script_overlay();
                if let Some(f) = HOOK_START.with(|h| h.get()) {
                    f(e.gc_handle, e.entity_bits);
                }
                script_commands::end_script_overlay();
                if script_fatal::is_pending() {
                    return;
                }
            }
        }
    }

    for e in entries {
        if e.flags & PHASE_ENTRY_FLAG_INVOKE != 0 {
            script_commands::begin_script_overlay();
            match phase {
                ScriptDispatchPhase::Update => {
                    if let Some(f) = HOOK_UPDATE.with(|h| h.get()) {
                        f(e.gc_handle, e.entity_bits, delta_time);
                    }
                }
                ScriptDispatchPhase::FixedUpdate => {
                    if let Some(f) = HOOK_FIXED.with(|h| h.get()) {
                        f(e.gc_handle, e.entity_bits, delta_time);
                    }
                }
                ScriptDispatchPhase::LateUpdate => {
                    if let Some(f) = HOOK_LATE.with(|h| h.get()) {
                        f(e.gc_handle, e.entity_bits, delta_time);
                    }
                }
            }
            script_commands::end_script_overlay();
            if script_fatal::is_pending() {
                return;
            }
        }
    }
}

fn mock_dispatch_controls(view: &PacketView<'_>) -> WireResult<()> {
    view.validate_top_level::<DispatchControlRecord>()?;
    let header = view.header();
    let controls =
        view.records::<DispatchControlRecord>(header.records_offset, header.record_count, "test controls")?;
    for control in controls {
        match control.control {
            ScriptDispatchControl::BeginFrame => mock_frame_begin(),
            ScriptDispatchControl::EndFrame => mock_frame_end(),
            ScriptDispatchControl::Enable | ScriptDispatchControl::Disable => {
                let entries = view.records::<DispatchLifecycleEntry>(
                    control.entries_offset,
                    control.entry_count,
                    "test lifecycle entries",
                )?;
                for entry in entries {
                    if control.control == ScriptDispatchControl::Enable {
                        mock_on_enable(entry.gc_handle, entry.entity_bits);
                    } else {
                        mock_on_disable(entry.gc_handle, entry.entity_bits);
                    }
                }
            }
            ScriptDispatchControl::Destroy => {
                let entries = view.records::<DispatchLifecycleEntry>(
                    control.entries_offset,
                    control.entry_count,
                    "test lifecycle entries",
                )?;
                for entry in entries {
                    mock_on_destroy(entry.gc_handle, entry.entity_bits);
                }
            }
            ScriptDispatchControl::ApplicationQuit
            | ScriptDispatchControl::ApplicationFocusGained
            | ScriptDispatchControl::ApplicationFocusLost
            | ScriptDispatchControl::ApplicationSuspended
            | ScriptDispatchControl::ApplicationResumed
            | ScriptDispatchControl::LowMemory => {
                let entries = view.records::<DispatchLifecycleEntry>(
                    control.entries_offset,
                    control.entry_count,
                    "test lifecycle entries",
                )?;
                CONTROL_ORDER.with(|order| order.borrow_mut().push(control.control));
                for entry in entries {
                    mock_application_signal(control.control, entry.gc_handle);
                }
            }
            ScriptDispatchControl::Awake
            | ScriptDispatchControl::RetireReferences
            | ScriptDispatchControl::PumpEvents
            | ScriptDispatchControl::EntityDestroyed
            | ScriptDispatchControl::InvokeMethod
            | ScriptDispatchControl::InputFixedStep
            | ScriptDispatchControl::DispatchUIEvent
            | ScriptDispatchControl::ReleaseGCHandles
            | ScriptDispatchControl::InputProviders
            | ScriptDispatchControl::FixedUpdateWaits
            | ScriptDispatchControl::EndOfFrameWaits => {}
            ScriptDispatchControl::BindAttachment => {
                view.records::<DispatchAttachmentEntry>(
                    control.entries_offset,
                    control.entry_count,
                    "test attachment entries",
                )?;
            }
        }
    }
    Ok(())
}

fn batch_calls() -> Vec<(u32, i32)> {
    BATCH_CALLS.with(|v| v.borrow().clone())
}

// ---------------------------------------------------------------------------
// Counters and default hooks.
// ---------------------------------------------------------------------------

thread_local! {
    static START_COUNT: Cell<u32> = const { Cell::new(0) };
    static UPDATE_COUNT: Cell<u32> = const { Cell::new(0) };
    static FIXED_COUNT: Cell<u32> = const { Cell::new(0) };
    static LATE_COUNT: Cell<u32> = const { Cell::new(0) };
    static ENABLE_COUNT: Cell<u32> = const { Cell::new(0) };
    static DISABLE_COUNT: Cell<u32> = const { Cell::new(0) };
    static DESTROY_COUNT: Cell<u32> = const { Cell::new(0) };
    static CONTROL_ORDER: RefCell<Vec<ScriptDispatchControl>> = const { RefCell::new(Vec::new()) };
    /// One record per application-signal callback: (control, gc handle). Keeps
    /// the receiving script visible, which is what the fan-out tests assert.
    /// The crossing itself is counted once per control record in
    /// `CONTROL_ORDER`.
    static SIGNAL_CALLS: RefCell<Vec<(ScriptDispatchControl, u64)>> =
        const { RefCell::new(Vec::new()) };
    static FRAME_BEGIN_COUNT: Cell<u32> = const { Cell::new(0) };
    static FRAME_END_COUNT: Cell<u32> = const { Cell::new(0) };
    static FRAME_DEPTH: Cell<u32> = const { Cell::new(0) };
    static CALLBACKS_INSIDE_FRAME: Cell<u32> = const { Cell::new(0) };
}

fn reset_counts() {
    START_COUNT.with(|c| c.set(0));
    UPDATE_COUNT.with(|c| c.set(0));
    FIXED_COUNT.with(|c| c.set(0));
    LATE_COUNT.with(|c| c.set(0));
    ENABLE_COUNT.with(|c| c.set(0));
    DISABLE_COUNT.with(|c| c.set(0));
    DESTROY_COUNT.with(|c| c.set(0));
    CONTROL_ORDER.with(|order| order.borrow_mut().clear());
    SIGNAL_CALLS.with(|calls| calls.borrow_mut().clear());
    FRAME_BEGIN_COUNT.with(|c| c.set(0));
    FRAME_END_COUNT.with(|c| c.set(0));
    FRAME_DEPTH.with(|c| c.set(0));
    CALLBACKS_INSIDE_FRAME.with(|c| c.set(0));
    BATCH_CALLS.with(|v| v.borrow_mut().clear());
}

fn install_counting_hooks() {
    HOOK_START.with(|h| h.set(Some(hook_count_start)));
    HOOK_UPDATE.with(|h| h.set(Some(hook_count_update)));
    HOOK_FIXED.with(|h| h.set(Some(hook_count_fixed)));
    HOOK_LATE.with(|h| h.set(Some(hook_count_late)));
}

fn start_count() -> u32 {
    START_COUNT.with(|c| c.get())
}

fn update_count() -> u32 {
    UPDATE_COUNT.with(|c| c.get())
}

fn fixed_count() -> u32 {
    FIXED_COUNT.with(|c| c.get())
}

fn late_count() -> u32 {
    LATE_COUNT.with(|c| c.get())
}

fn enable_count() -> u32 {
    ENABLE_COUNT.with(|c| c.get())
}

fn disable_count() -> u32 {
    DISABLE_COUNT.with(|c| c.get())
}

fn destroy_count() -> u32 {
    DESTROY_COUNT.with(|c| c.get())
}

fn signal_calls() -> Vec<(ScriptDispatchControl, u64)> {
    SIGNAL_CALLS.with(|calls| calls.borrow().clone())
}

fn control_order() -> Vec<ScriptDispatchControl> {
    CONTROL_ORDER.with(|order| order.borrow().clone())
}

fn frame_begin_count() -> u32 {
    FRAME_BEGIN_COUNT.with(|c| c.get())
}

fn frame_end_count() -> u32 {
    FRAME_END_COUNT.with(|c| c.get())
}

fn frame_depth() -> u32 {
    FRAME_DEPTH.with(|c| c.get())
}

fn callbacks_inside_frame() -> u32 {
    CALLBACKS_INSIDE_FRAME.with(|c| c.get())
}

fn record_callback_frame_presence() {
    FRAME_DEPTH.with(|depth| {
        if depth.get() > 0 {
            CALLBACKS_INSIDE_FRAME.with(|c| c.set(c.get() + 1));
        }
    });
}

fn hook_count_start(_gc: u64, _entity: u64) {
    record_callback_frame_presence();
    START_COUNT.with(|c| c.set(c.get() + 1));
}

fn hook_count_update(_gc: u64, _entity: u64, _dt: f32) {
    record_callback_frame_presence();
    UPDATE_COUNT.with(|c| c.set(c.get() + 1));
}

fn hook_count_fixed(_gc: u64, _entity: u64, _dt: f32) {
    record_callback_frame_presence();
    FIXED_COUNT.with(|c| c.set(c.get() + 1));
}

fn hook_count_late(_gc: u64, _entity: u64, _dt: f32) {
    record_callback_frame_presence();
    LATE_COUNT.with(|c| c.set(c.get() + 1));
}

fn mock_on_enable(_gc: u64, _entity: u64) {
    record_callback_frame_presence();
    ENABLE_COUNT.with(|c| c.set(c.get() + 1));
    CONTROL_ORDER.with(|order| order.borrow_mut().push(ScriptDispatchControl::Enable));
}

fn mock_on_disable(_gc: u64, _entity: u64) {
    record_callback_frame_presence();
    DISABLE_COUNT.with(|c| c.set(c.get() + 1));
    CONTROL_ORDER.with(|order| order.borrow_mut().push(ScriptDispatchControl::Disable));
}

fn mock_on_destroy(_gc: u64, _entity: u64) {
    record_callback_frame_presence();
    DESTROY_COUNT.with(|c| c.set(c.get() + 1));
    CONTROL_ORDER.with(|order| order.borrow_mut().push(ScriptDispatchControl::Destroy));
}

fn mock_application_signal(control: ScriptDispatchControl, gc: u64) {
    record_callback_frame_presence();
    SIGNAL_CALLS.with(|calls| calls.borrow_mut().push((control, gc)));
}

fn mock_frame_begin() {
    FRAME_BEGIN_COUNT.with(|c| c.set(c.get() + 1));
    FRAME_DEPTH.with(|c| c.set(c.get() + 1));
}

fn mock_frame_end() {
    FRAME_END_COUNT.with(|c| c.set(c.get() + 1));
    FRAME_DEPTH.with(|c| c.set(c.get().saturating_sub(1)));
}

#[path = "application_signals.rs"]
mod application_signals;
#[path = "dispatch_callbacks.rs"]
mod dispatch_callbacks;
#[path = "dispatch_frames.rs"]
mod dispatch_frames;
#[path = "dispatch_scale.rs"]
mod dispatch_scale;
#[path = "execution_order.rs"]
mod execution_order;
#[path = "fatal.rs"]
mod fatal;
#[path = "fixtures.rs"]
mod fixtures;
#[path = "reentry.rs"]
mod reentry;
#[path = "storage.rs"]
mod storage;
#[path = "transactional.rs"]
mod transactional;
