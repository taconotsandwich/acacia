use acacia_ecs::{Resource, World};
use std::cell::Cell;
use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};
use std::sync::{Mutex, MutexGuard};

use crate::dispatch::ScriptDispatcher;
use crate::script_packet::{
    DispatchAttachmentEntry, DispatchCollisionEntry, DispatchContactPoint2D,
    DispatchContactPoint3D, DispatchControlRecord, DispatchLifecycleEntry, DispatchPhaseEntry,
    DispatchPhaseRecord, DispatchTriggerEntry, Opcode, PacketBuilder, PacketStatus, PacketView,
    RetirementIdentity, RevisionExhausted, ScriptDispatchControl, ScriptDispatchPhase,
    ScriptStorageEpoch, WireRange, WireRecord, MAX_COLLECTION_ELEMENTS, MAX_PACKET_BYTES,
    MAX_PHASE_ENTRIES, MAX_TEXT_BYTES, PACKET_HEADER_BYTES,
};

const MIN_REVERSE_CAPACITY: usize = PACKET_HEADER_BYTES + MAX_TEXT_BYTES;
pub const MAX_RETIREMENT_ENTRIES_PER_PACKET: usize = MAX_PHASE_ENTRIES;
const _: () = assert!(
    PACKET_HEADER_BYTES
        + DispatchControlRecord::SIZE
        + MAX_RETIREMENT_ENTRIES_PER_PACKET * RetirementIdentity::SIZE
        <= MAX_PACKET_BYTES
);
static REVERSE_DISPATCH_GATE: Mutex<()> = Mutex::new(());

thread_local! {
    static REVERSE_DISPATCH_ACTIVE: Cell<bool> = const { Cell::new(false) };
}

struct ReverseDispatchGate {
    guard: Option<MutexGuard<'static, ()>>,
}

impl ReverseDispatchGate {
    fn enter() -> Self {
        REVERSE_DISPATCH_ACTIVE.with(|active| {
            assert!(!active.get(), "managed reverse dispatch cannot reenter");
            active.set(true);
        });
        let guard = REVERSE_DISPATCH_GATE
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        Self { guard: Some(guard) }
    }
}

impl Drop for ReverseDispatchGate {
    fn drop(&mut self) {
        drop(self.guard.take());
        REVERSE_DISPATCH_ACTIVE.with(|active| active.set(false));
    }
}

#[derive(Debug)]
pub enum DispatchControlBatch {
    Empty(ScriptDispatchControl),
    EntityDestroyed {
        entity_bits: u64,
    },
    Lifecycle {
        control: ScriptDispatchControl,
        entries: Vec<DispatchLifecycleEntry>,
    },
    Attachments {
        entries: Vec<DispatchAttachmentEntry>,
    },
    RetireReferences {
        context_entity_bits: u64,
        entries: Vec<RetirementIdentity>,
    },
    Collision3D {
        entries: Vec<DispatchCollisionBatchEntry>,
        contacts: Vec<DispatchContactPoint3D>,
    },
    Trigger3D {
        entries: Vec<DispatchTriggerEntry>,
    },
    Collision2D {
        entries: Vec<DispatchCollisionBatchEntry>,
        contacts: Vec<DispatchContactPoint2D>,
    },
    Trigger2D {
        entries: Vec<DispatchTriggerEntry>,
    },
}

#[derive(Default)]
struct DeferredDispatchControls {
    controls: Vec<DispatchControlBatch>,
}

impl Resource for DeferredDispatchControls {}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DispatchCollisionBatchEntry {
    pub gc_handle: u64,
    pub entity_bits: u64,
    pub other_entity_bits: u64,
    pub contacts_count: u32,
    pub impulse0: f32,
    pub impulse1: f32,
    pub kind: u8,
}

#[derive(Default)]
pub struct ManagedDispatchState {
    request_serial: u64,
    dispatch_serial: u64,
    packet: Vec<u8>,
    crossing_count: u64,
    crossing_bytes: u64,
}

impl ManagedDispatchState {
    pub const fn crossing_count(&self) -> u64 {
        self.crossing_count
    }

    pub const fn crossing_bytes(&self) -> u64 {
        self.crossing_bytes
    }

    fn next_request_serial(&mut self) -> u64 {
        self.request_serial = self
            .request_serial
            .checked_add(1)
            .expect("managed dispatch request serial exhausted");
        self.request_serial
    }

    fn next_dispatch_serial(&mut self) -> u64 {
        self.dispatch_serial = self
            .dispatch_serial
            .checked_add(1)
            .expect("managed dispatch serial exhausted");
        self.dispatch_serial
    }

    fn ensure_capacity(&mut self, used_bytes: usize) {
        let required = used_bytes.max(MIN_REVERSE_CAPACITY);
        assert!(
            required <= MAX_PACKET_BYTES,
            "managed dispatch packet exceeds ABI limit"
        );
        self.packet.resize(required, 0);
    }
}

impl Resource for ManagedDispatchState {}

pub fn has_managed_dispatch_callback(world: &World) -> bool {
    world
        .get_resource::<ScriptDispatcher>()
        .and_then(|dispatcher| dispatcher.dispatch_packet)
        .is_some()
}

pub fn advance_reference_retirement_epoch(world: &mut World) -> Result<u64, RevisionExhausted> {
    if world.get_resource::<ScriptStorageEpoch>().is_none() {
        world.insert_resource(ScriptStorageEpoch::default());
    }
    world
        .resource_mut::<ScriptStorageEpoch>()
        .advance()
        .map(|revision| revision.get())
}

pub fn dispatch_reference_retirements(
    world: &mut World,
    context_entity_bits: u64,
    entries: &[RetirementIdentity],
) -> bool {
    if entries.is_empty() {
        return true;
    }
    if !has_managed_dispatch_callback(world) {
        return false;
    }
    for chunk in entries.chunks(MAX_RETIREMENT_ENTRIES_PER_PACKET) {
        if !dispatch_controls(
            world,
            &[DispatchControlBatch::RetireReferences {
                context_entity_bits,
                entries: chunk.to_vec(),
            }],
        ) {
            return false;
        }
    }
    true
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ActiveManagedDispatchSerial(u64);

impl ActiveManagedDispatchSerial {
    pub const fn new(serial: u64) -> Option<Self> {
        if serial == 0 {
            None
        } else {
            Some(Self(serial))
        }
    }

    pub const fn get(self) -> u64 {
        self.0
    }
}

impl Resource for ActiveManagedDispatchSerial {}

#[derive(Clone, Copy)]
pub struct ManagedDispatchTransactionCleanup {
    callback: fn(&mut World, u64),
}

impl ManagedDispatchTransactionCleanup {
    pub const fn new(callback: fn(&mut World, u64)) -> Self {
        Self { callback }
    }
}

impl Resource for ManagedDispatchTransactionCleanup {}

struct ActiveDispatchScope {
    world: *mut World,
    serial: u64,
    cleanup: Option<fn(&mut World, u64)>,
}

impl ActiveDispatchScope {
    fn enter(world: &mut World, serial: u64) -> Self {
        assert_ne!(serial, 0, "managed dispatch serial zero is reserved");
        assert!(
            world
                .get_resource::<ActiveManagedDispatchSerial>()
                .is_none(),
            "managed dispatch cannot nest"
        );
        let cleanup = world
            .get_resource::<ManagedDispatchTransactionCleanup>()
            .map(|hook| hook.callback);
        world.insert_resource(ActiveManagedDispatchSerial(serial));
        Self {
            world,
            serial,
            cleanup,
        }
    }
}

impl Drop for ActiveDispatchScope {
    fn drop(&mut self) {
        let world = unsafe { &mut *self.world };
        if let Some(cleanup) = self.cleanup {
            cleanup(world, self.serial);
        }
        let active = world
            .remove_resource::<ActiveManagedDispatchSerial>()
            .expect("active managed dispatch serial disappeared during callback");
        assert_eq!(active.get(), self.serial);
    }
}

pub fn dispatch_phase(
    world: &mut World,
    phase: ScriptDispatchPhase,
    delta_seconds: f32,
    entries: &[DispatchPhaseEntry],
) -> bool {
    assert!(entries.len() <= MAX_PHASE_ENTRIES);
    let Some(callback) = world
        .get_resource::<ScriptDispatcher>()
        .and_then(|dispatcher| dispatcher.dispatch_packet)
    else {
        return false;
    };
    let dispatch_gate = ReverseDispatchGate::enter();
    let storage_epoch = claim_storage_epoch(world);
    let mut state = world
        .remove_resource::<ManagedDispatchState>()
        .unwrap_or_default();
    let used_bytes = align8(
        PACKET_HEADER_BYTES
            .checked_add(DispatchPhaseRecord::SIZE)
            .expect("phase packet size overflow"),
    )
    .checked_add(
        entries
            .len()
            .checked_mul(DispatchPhaseEntry::SIZE)
            .expect("phase entry bytes overflow"),
    )
    .expect("phase packet size overflow");
    state.ensure_capacity(used_bytes);
    let request_id = state.next_request_serial();
    let dispatch_serial = state.next_dispatch_serial();
    let entries_offset = if entries.is_empty() {
        0
    } else {
        align8(PACKET_HEADER_BYTES + DispatchPhaseRecord::SIZE) as u32
    };
    let phase_record = DispatchPhaseRecord {
        phase,
        flags: 0,
        entries_offset,
        entry_count: u32::try_from(entries.len()).expect("phase entry count exceeds u32"),
        dispatch_serial,
        delta_seconds,
    };
    phase_record
        .validate_entries(entries)
        .expect("native constructed an invalid dispatch phase");
    let request_header = {
        let mut builder = PacketBuilder::new(&mut state.packet, Opcode::DispatchPhase, request_id)
            .expect("failed to allocate dispatch phase packet");
        let top = builder
            .append_records(&[phase_record], "dispatch phase")
            .expect("failed to encode dispatch phase");
        builder
            .set_top_level_records(top, 1)
            .expect("failed to set dispatch phase record");
        let encoded_entries = builder
            .append_records(entries, "dispatch phase entries")
            .expect("failed to encode dispatch phase entries");
        assert_eq!(encoded_entries.offset(), entries_offset);
        if !entries.is_empty() {
            builder.set_byte_payload(
                WireRange::bytes(
                    entries_offset,
                    u32::try_from(entries.len() * DispatchPhaseEntry::SIZE)
                        .expect("phase entry bytes exceed u32"),
                    "dispatch phase tail",
                )
                .expect("invalid dispatch phase tail"),
            );
        }
        builder.header_mut().storage_epoch = storage_epoch;
        let used = builder
            .finish()
            .expect("failed to finish dispatch phase packet");
        assert_eq!(used, used_bytes);
        PacketView::decode_request(&state.packet)
            .expect("native dispatch phase request is invalid")
            .header()
    };
    let _active_dispatch = ActiveDispatchScope::enter(world, dispatch_serial);
    let result = catch_unwind(AssertUnwindSafe(|| {
        invoke(callback, &mut state, request_header, storage_epoch)
    }));
    drop(_active_dispatch);
    world.insert_resource(state);
    drop(dispatch_gate);
    if let Err(payload) = result {
        world.remove_resource::<DeferredDispatchControls>();
        resume_unwind(payload);
    }
    flush_deferred_dispatch_controls(world);
    true
}

pub fn dispatch_controls(world: &mut World, controls: &[DispatchControlBatch]) -> bool {
    let dispatched = dispatch_controls_once(world, controls);
    if dispatched {
        flush_deferred_dispatch_controls(world);
    }
    dispatched
}

pub fn dispatch_or_defer_controls(world: &mut World, controls: Vec<DispatchControlBatch>) -> bool {
    if controls.is_empty() {
        return false;
    }
    if world
        .get_resource::<ActiveManagedDispatchSerial>()
        .is_some()
    {
        if let Some(deferred) = world.get_resource_mut::<DeferredDispatchControls>() {
            deferred.controls.extend(controls);
        } else {
            world.insert_resource(DeferredDispatchControls { controls });
        }
        return true;
    }
    dispatch_controls(world, &controls)
}

fn flush_deferred_dispatch_controls(world: &mut World) {
    loop {
        let Some(deferred) = world.remove_resource::<DeferredDispatchControls>() else {
            return;
        };
        if deferred.controls.is_empty() {
            return;
        }
        for controls in deferred.controls.chunks(MAX_PHASE_ENTRIES) {
            if !dispatch_controls_once(world, controls) {
                world.remove_resource::<DeferredDispatchControls>();
                return;
            }
        }
    }
}

fn dispatch_controls_once(world: &mut World, controls: &[DispatchControlBatch]) -> bool {
    if controls.is_empty() {
        return false;
    }
    assert!(controls.len() <= MAX_PHASE_ENTRIES);
    let Some(callback) = world
        .get_resource::<ScriptDispatcher>()
        .and_then(|dispatcher| dispatcher.dispatch_packet)
    else {
        return false;
    };
    let dispatch_gate = ReverseDispatchGate::enter();
    let storage_epoch = claim_storage_epoch(world);
    let mut state = world
        .remove_resource::<ManagedDispatchState>()
        .unwrap_or_default();
    let dispatch_serial = state.next_dispatch_serial();
    let mut cursor = align8(
        PACKET_HEADER_BYTES
            .checked_add(
                controls
                    .len()
                    .checked_mul(DispatchControlRecord::SIZE)
                    .expect("control record bytes overflow"),
            )
            .expect("control packet size overflow"),
    );
    let mut records = Vec::with_capacity(controls.len());
    for control in controls {
        let (kind, count, entry_size, contact_size, contact_count, context_entity_bits) =
            match control {
                DispatchControlBatch::Empty(kind) => {
                    assert!(matches!(
                        kind,
                        ScriptDispatchControl::BeginFrame
                            | ScriptDispatchControl::EndFrame
                            | ScriptDispatchControl::PumpEvents
                    ));
                    (*kind, 0, 0, 0, 0, 0)
                }
                DispatchControlBatch::EntityDestroyed { entity_bits } => {
                    assert_ne!(*entity_bits, 0);
                    (
                        ScriptDispatchControl::EntityDestroyed,
                        0,
                        0,
                        0,
                        0,
                        *entity_bits,
                    )
                }
                DispatchControlBatch::Lifecycle { control, entries } => {
                    assert!(matches!(
                        control,
                        ScriptDispatchControl::Awake
                            | ScriptDispatchControl::Enable
                            | ScriptDispatchControl::Disable
                            | ScriptDispatchControl::Destroy
                    ));
                    assert!(!entries.is_empty());
                    (
                        *control,
                        entries.len(),
                        DispatchLifecycleEntry::SIZE,
                        0,
                        0,
                        0,
                    )
                }
                DispatchControlBatch::Attachments { entries } => {
                    assert!(!entries.is_empty());
                    (
                        ScriptDispatchControl::BindAttachment,
                        entries.len(),
                        DispatchAttachmentEntry::SIZE,
                        0,
                        0,
                        0,
                    )
                }
                DispatchControlBatch::RetireReferences {
                    context_entity_bits,
                    entries,
                } => {
                    assert!(!entries.is_empty());
                    (
                        ScriptDispatchControl::RetireReferences,
                        entries.len(),
                        RetirementIdentity::SIZE,
                        0,
                        0,
                        *context_entity_bits,
                    )
                }
                DispatchControlBatch::Collision3D { entries, contacts } => {
                    validate_collision_batch(entries, contacts.len(), true);
                    (
                        ScriptDispatchControl::Collision3D,
                        entries.len(),
                        DispatchCollisionEntry::SIZE,
                        DispatchContactPoint3D::SIZE,
                        contacts.len(),
                        0,
                    )
                }
                DispatchControlBatch::Trigger3D { entries } => {
                    assert!(!entries.is_empty());
                    (
                        ScriptDispatchControl::Trigger3D,
                        entries.len(),
                        DispatchTriggerEntry::SIZE,
                        0,
                        0,
                        0,
                    )
                }
                DispatchControlBatch::Collision2D { entries, contacts } => {
                    validate_collision_batch(entries, contacts.len(), false);
                    (
                        ScriptDispatchControl::Collision2D,
                        entries.len(),
                        DispatchCollisionEntry::SIZE,
                        DispatchContactPoint2D::SIZE,
                        contacts.len(),
                        0,
                    )
                }
                DispatchControlBatch::Trigger2D { entries } => {
                    assert!(!entries.is_empty());
                    (
                        ScriptDispatchControl::Trigger2D,
                        entries.len(),
                        DispatchTriggerEntry::SIZE,
                        0,
                        0,
                        0,
                    )
                }
            };
        assert!(count <= MAX_PHASE_ENTRIES);
        let entries_offset = if count == 0 { 0 } else { cursor as u32 };
        if count != 0 {
            cursor = align8(
                cursor
                    .checked_add(
                        count
                            .checked_mul(entry_size)
                            .expect("control entry bytes overflow"),
                    )
                    .expect("control packet size overflow"),
            );
            cursor = align8(
                cursor
                    .checked_add(
                        contact_count
                            .checked_mul(contact_size)
                            .expect("dispatch contact bytes overflow"),
                    )
                    .expect("control packet size overflow"),
            );
        }
        records.push(DispatchControlRecord {
            control: kind,
            flags: 0,
            entries_offset,
            entry_count: u32::try_from(count).expect("control entry count exceeds u32"),
            dispatch_serial,
            context_entity_bits,
        });
    }
    let used_bytes = if records.iter().any(|record| record.entry_count != 0) {
        cursor
    } else {
        PACKET_HEADER_BYTES + controls.len() * DispatchControlRecord::SIZE
    };
    state.ensure_capacity(used_bytes);
    let request_id = state.next_request_serial();
    let request_header = {
        let mut builder =
            PacketBuilder::new(&mut state.packet, Opcode::DispatchControl, request_id)
                .expect("failed to allocate dispatch control packet");
        let top = builder
            .append_records(&records, "dispatch controls")
            .expect("failed to encode dispatch controls");
        builder
            .set_top_level_records(
                top,
                u32::try_from(records.len()).expect("control record count exceeds u32"),
            )
            .expect("failed to set dispatch control records");
        for (control, record) in controls.iter().zip(&records) {
            match control {
                DispatchControlBatch::Empty(_) | DispatchControlBatch::EntityDestroyed { .. } => {
                    continue
                }
                DispatchControlBatch::Lifecycle { entries, .. } => {
                    let encoded = builder
                        .append_records(entries, "dispatch lifecycle entries")
                        .expect("failed to encode lifecycle entries");
                    assert_record_range(encoded, record, DispatchLifecycleEntry::SIZE);
                }
                DispatchControlBatch::Attachments { entries } => {
                    let encoded = builder
                        .append_records(entries, "dispatch attachment entries")
                        .expect("failed to encode attachment entries");
                    assert_record_range(encoded, record, DispatchAttachmentEntry::SIZE);
                }
                DispatchControlBatch::RetireReferences { entries, .. } => {
                    let encoded = builder
                        .append_records(entries, "dispatch retirement entries")
                        .expect("failed to encode retirement entries");
                    assert_record_range(encoded, record, RetirementIdentity::SIZE);
                }
                DispatchControlBatch::Collision3D { entries, contacts } => {
                    let contacts_offset = align8(
                        record.entries_offset as usize
                            + entries.len() * DispatchCollisionEntry::SIZE,
                    );
                    let wire_entries = collision_wire_entries(
                        entries,
                        contacts_offset,
                        DispatchContactPoint3D::SIZE,
                    );
                    let encoded = builder
                        .append_records(&wire_entries, "dispatch 3D collision entries")
                        .expect("failed to encode 3D collision entries");
                    assert_record_range(encoded, record, DispatchCollisionEntry::SIZE);
                    if !contacts.is_empty() {
                        let encoded_contacts = builder
                            .append_records(contacts, "dispatch 3D contacts")
                            .expect("failed to encode 3D contacts");
                        assert_eq!(encoded_contacts.offset() as usize, contacts_offset);
                    }
                }
                DispatchControlBatch::Trigger3D { entries } => {
                    let encoded = builder
                        .append_records(entries, "dispatch 3D trigger entries")
                        .expect("failed to encode 3D trigger entries");
                    assert_record_range(encoded, record, DispatchTriggerEntry::SIZE);
                }
                DispatchControlBatch::Collision2D { entries, contacts } => {
                    let contacts_offset = align8(
                        record.entries_offset as usize
                            + entries.len() * DispatchCollisionEntry::SIZE,
                    );
                    let wire_entries = collision_wire_entries(
                        entries,
                        contacts_offset,
                        DispatchContactPoint2D::SIZE,
                    );
                    let encoded = builder
                        .append_records(&wire_entries, "dispatch 2D collision entries")
                        .expect("failed to encode 2D collision entries");
                    assert_record_range(encoded, record, DispatchCollisionEntry::SIZE);
                    if !contacts.is_empty() {
                        let encoded_contacts = builder
                            .append_records(contacts, "dispatch 2D contacts")
                            .expect("failed to encode 2D contacts");
                        assert_eq!(encoded_contacts.offset() as usize, contacts_offset);
                    }
                }
                DispatchControlBatch::Trigger2D { entries } => {
                    let encoded = builder
                        .append_records(entries, "dispatch 2D trigger entries")
                        .expect("failed to encode 2D trigger entries");
                    assert_record_range(encoded, record, DispatchTriggerEntry::SIZE);
                }
            }
        }
        let tail_start = align8(PACKET_HEADER_BYTES + records.len() * DispatchControlRecord::SIZE);
        if used_bytes > tail_start {
            builder.set_byte_payload(
                WireRange::bytes(
                    u32::try_from(tail_start).expect("control tail offset exceeds u32"),
                    u32::try_from(used_bytes - tail_start).expect("control tail bytes exceed u32"),
                    "dispatch control tail",
                )
                .expect("invalid dispatch control tail"),
            );
        }
        builder.header_mut().storage_epoch = storage_epoch;
        let used = builder
            .finish()
            .expect("failed to finish dispatch control packet");
        assert_eq!(used, used_bytes);
        PacketView::decode_request(&state.packet)
            .expect("native dispatch control request is invalid")
            .header()
    };
    let _active_dispatch = ActiveDispatchScope::enter(world, dispatch_serial);
    let result = catch_unwind(AssertUnwindSafe(|| {
        invoke(callback, &mut state, request_header, storage_epoch)
    }));
    drop(_active_dispatch);
    world.insert_resource(state);
    drop(dispatch_gate);
    if let Err(payload) = result {
        world.remove_resource::<DeferredDispatchControls>();
        resume_unwind(payload);
    }
    true
}

fn validate_collision_batch(
    entries: &[DispatchCollisionBatchEntry],
    contacts_len: usize,
    require_zero_impulse1: bool,
) {
    assert!(!entries.is_empty());
    assert!(entries.len() <= MAX_PHASE_ENTRIES);
    assert!(contacts_len <= MAX_COLLECTION_ELEMENTS);
    let expected_contacts = entries.iter().fold(0usize, |total, entry| {
        if require_zero_impulse1 {
            assert_eq!(entry.impulse1.to_bits(), 0);
        }
        total
            .checked_add(entry.contacts_count as usize)
            .expect("dispatch collision contact count overflow")
    });
    assert_eq!(expected_contacts, contacts_len);
}

fn collision_wire_entries(
    entries: &[DispatchCollisionBatchEntry],
    contacts_offset: usize,
    contact_size: usize,
) -> Vec<DispatchCollisionEntry> {
    let mut cursor = contacts_offset;
    entries
        .iter()
        .map(|entry| {
            let offset = if entry.contacts_count == 0 {
                0
            } else {
                u32::try_from(cursor).expect("dispatch contact offset exceeds u32")
            };
            cursor = cursor
                .checked_add(entry.contacts_count as usize * contact_size)
                .expect("dispatch contact range overflow");
            DispatchCollisionEntry {
                gc_handle: entry.gc_handle,
                entity_bits: entry.entity_bits,
                other_entity_bits: entry.other_entity_bits,
                contacts_offset: offset,
                contacts_count: entry.contacts_count,
                impulse0: entry.impulse0,
                impulse1: entry.impulse1,
                kind: entry.kind,
            }
        })
        .collect()
}

fn assert_record_range(range: WireRange, record: &DispatchControlRecord, record_size: usize) {
    assert_eq!(range.offset(), record.entries_offset);
    assert_eq!(
        range.length() as usize,
        record.entry_count as usize * record_size
    );
}

fn invoke(
    callback: crate::dispatch::ManagedScriptDispatchPacketFn,
    state: &mut ManagedDispatchState,
    request: crate::script_packet::PacketHeader,
    storage_epoch: u64,
) {
    state.crossing_count = state
        .crossing_count
        .checked_add(1)
        .expect("managed dispatch crossing count overflow");
    state.crossing_bytes = state
        .crossing_bytes
        .checked_add(state.packet.len() as u64)
        .expect("managed dispatch byte count overflow");
    let returned = unsafe { callback(state.packet.as_mut_ptr(), state.packet.len() as u32) };
    let response = PacketView::decode_response(&state.packet)
        .unwrap_or_else(|error| panic!("managed dispatch returned a malformed packet: {error}"));
    let header = response.header();
    if returned != u32::from(header.status) {
        panic!(
            "managed dispatch return {returned} disagrees with response status {}",
            u32::from(header.status)
        );
    }
    if header.opcode != request.opcode
        || header.request_id != request.request_id
        || header.transaction_id != 0
        || header.storage_epoch != storage_epoch
    {
        panic!("managed dispatch response identity does not match its request");
    }
    if header.status == PacketStatus::Ok {
        response
            .validate_empty_body()
            .expect("successful managed dispatch response must be header-only");
        crate::script_fatal::bail_if_fatal();
        return;
    }
    let detail = response
        .utf8(
            header.payload_offset,
            header.payload_length,
            "managed dispatch error",
        )
        .unwrap_or("managed dispatch returned invalid UTF-8 detail");
    panic!("managed dispatch failed with {:?}: {detail}", header.status);
}

fn claim_storage_epoch(world: &mut World) -> u64 {
    match world
        .get_resource_mut::<ScriptStorageEpoch>()
        .expect("managed dispatch requires ScriptStorageEpoch")
        .claim_for_dispatch()
    {
        Ok(epoch) => epoch.get(),
        Err(error) => {
            let message =
                format!("script storage epoch exhausted before managed dispatch: {error}");
            crate::script_fatal::report(crate::script_fatal::EngineAccessFatal {
                violation: crate::script_fatal::EngineAccessViolation::Unknown,
                entity_bits: 0,
                script_type_id: 0,
                message: message.clone(),
            });
            panic!("{message}");
        }
    }
}

const fn align8(value: usize) -> usize {
    (value + 7) & !7
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::panic::{catch_unwind, AssertUnwindSafe};

    use super::*;
    use crate::script_packet::{
        PacketHeader, PACKET_FLAG_FATAL, PACKET_FLAG_RESPONSE, PHASE_ENTRY_FLAG_INVOKE,
    };

    #[derive(Default)]
    struct Capture {
        capacities: Vec<usize>,
        headers: Vec<PacketHeader>,
        phases: Vec<(DispatchPhaseRecord, Vec<DispatchPhaseEntry>)>,
        controls: Vec<Vec<DispatchControlRecord>>,
        collision_3d: Vec<(Vec<DispatchCollisionEntry>, Vec<DispatchContactPoint3D>)>,
        collision_2d: Vec<(Vec<DispatchCollisionEntry>, Vec<DispatchContactPoint2D>)>,
        triggers: Vec<(ScriptDispatchControl, Vec<DispatchTriggerEntry>)>,
        retirements: Vec<(u64, Vec<RetirementIdentity>)>,
    }

    thread_local! {
        static CAPTURE: RefCell<Capture> = RefCell::new(Capture::default());
        static FATAL_RESPONSE: Cell<bool> = const { Cell::new(false) };
        static CLEANED_SERIAL: Cell<u64> = const { Cell::new(0) };
    }

    static CONCURRENT_EPOCHS: std::sync::Mutex<Vec<u64>> = std::sync::Mutex::new(Vec::new());

    unsafe extern "C" fn mock_dispatch(packet_ptr: *mut u8, packet_len: u32) -> u32 {
        let packet = unsafe { std::slice::from_raw_parts_mut(packet_ptr, packet_len as usize) };
        let request = {
            let view = PacketView::decode_request(packet).expect("valid reverse request");
            let header = view.header();
            if header.opcode == Opcode::DispatchPhase {
                let phase = view
                    .records::<DispatchPhaseRecord>(
                        header.records_offset,
                        header.record_count,
                        "phase",
                    )
                    .expect("phase record")[0];
                let entries = view
                    .records::<DispatchPhaseEntry>(
                        phase.entries_offset,
                        phase.entry_count,
                        "phase entries",
                    )
                    .expect("phase entries");
                CAPTURE.with(|capture| capture.borrow_mut().phases.push((phase, entries)));
            } else if header.opcode == Opcode::DispatchControl {
                let controls = view
                    .records::<DispatchControlRecord>(
                        header.records_offset,
                        header.record_count,
                        "controls",
                    )
                    .expect("control records");
                for control in &controls {
                    match control.control {
                        ScriptDispatchControl::Collision3D => {
                            let entries = view
                                .records::<DispatchCollisionEntry>(
                                    control.entries_offset,
                                    control.entry_count,
                                    "3D collision entries",
                                )
                                .expect("3D collision entries");
                            let contacts = entries
                                .iter()
                                .flat_map(|entry| {
                                    view.records::<DispatchContactPoint3D>(
                                        entry.contacts_offset,
                                        entry.contacts_count,
                                        "3D contacts",
                                    )
                                    .expect("3D contacts")
                                })
                                .collect();
                            CAPTURE.with(|capture| {
                                capture.borrow_mut().collision_3d.push((entries, contacts));
                            });
                        }
                        ScriptDispatchControl::Collision2D => {
                            let entries = view
                                .records::<DispatchCollisionEntry>(
                                    control.entries_offset,
                                    control.entry_count,
                                    "2D collision entries",
                                )
                                .expect("2D collision entries");
                            let contacts = entries
                                .iter()
                                .flat_map(|entry| {
                                    view.records::<DispatchContactPoint2D>(
                                        entry.contacts_offset,
                                        entry.contacts_count,
                                        "2D contacts",
                                    )
                                    .expect("2D contacts")
                                })
                                .collect();
                            CAPTURE.with(|capture| {
                                capture.borrow_mut().collision_2d.push((entries, contacts));
                            });
                        }
                        ScriptDispatchControl::Trigger3D | ScriptDispatchControl::Trigger2D => {
                            let entries = view
                                .records::<DispatchTriggerEntry>(
                                    control.entries_offset,
                                    control.entry_count,
                                    "trigger entries",
                                )
                                .expect("trigger entries");
                            CAPTURE.with(|capture| {
                                capture
                                    .borrow_mut()
                                    .triggers
                                    .push((control.control, entries));
                            });
                        }
                        ScriptDispatchControl::RetireReferences => {
                            let entries = view
                                .records::<RetirementIdentity>(
                                    control.entries_offset,
                                    control.entry_count,
                                    "retirement entries",
                                )
                                .expect("retirement entries");
                            CAPTURE.with(|capture| {
                                capture
                                    .borrow_mut()
                                    .retirements
                                    .push((control.context_entity_bits, entries));
                            });
                        }
                        _ => {}
                    }
                }
                CAPTURE.with(|capture| capture.borrow_mut().controls.push(controls));
            }
            header
        };
        CAPTURE.with(|capture| {
            let mut capture = capture.borrow_mut();
            capture.capacities.push(packet.len());
            capture.headers.push(request);
        });

        let fatal = FATAL_RESPONSE.with(Cell::get);
        packet.fill(0);
        if fatal {
            let detail = b"fatal managed test response";
            packet[PACKET_HEADER_BYTES..PACKET_HEADER_BYTES + detail.len()].copy_from_slice(detail);
            let used = u32::try_from(PACKET_HEADER_BYTES + detail.len()).unwrap();
            PacketHeader {
                opcode: request.opcode,
                flags: PACKET_FLAG_RESPONSE | PACKET_FLAG_FATAL,
                status: PacketStatus::FatalManaged,
                used_bytes: used,
                required_bytes: used,
                record_count: 0,
                records_offset: 0,
                payload_offset: PACKET_HEADER_BYTES as u32,
                payload_length: detail.len() as u32,
                request_id: request.request_id,
                transaction_id: 0,
                storage_epoch: request.storage_epoch,
            }
            .encode(packet)
            .unwrap();
            return u32::from(PacketStatus::FatalManaged);
        }

        write_ok_response(packet, request)
    }

    fn write_ok_response(packet: &mut [u8], request: PacketHeader) -> u32 {
        packet.fill(0);
        PacketHeader {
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
        }
        .encode(packet)
        .unwrap();
        u32::from(PacketStatus::Ok)
    }

    unsafe extern "C" fn concurrent_dispatch(packet_ptr: *mut u8, packet_len: u32) -> u32 {
        let packet = unsafe { std::slice::from_raw_parts_mut(packet_ptr, packet_len as usize) };
        let request = PacketView::decode_request(packet)
            .expect("valid concurrent reverse request")
            .header();
        CONCURRENT_EPOCHS
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(request.storage_epoch);
        write_ok_response(packet, request)
    }

    fn world() -> World {
        CAPTURE.with(|capture| *capture.borrow_mut() = Capture::default());
        FATAL_RESPONSE.with(|fatal| fatal.set(false));
        CLEANED_SERIAL.with(|serial| serial.set(0));
        let mut world = World::new();
        world.insert_resource(ScriptDispatcher {
            dispatch_packet: Some(mock_dispatch),
        });
        world.insert_resource(ScriptStorageEpoch::default());
        world.insert_resource(ManagedDispatchState::default());
        world.insert_resource(ManagedDispatchTransactionCleanup::new(|world, serial| {
            assert_eq!(
                world.resource::<ActiveManagedDispatchSerial>().get(),
                serial
            );
            CLEANED_SERIAL.with(|cleaned| cleaned.set(serial));
        }));
        world
    }

    fn phase_entry(index: u64) -> DispatchPhaseEntry {
        DispatchPhaseEntry {
            gc_handle: index + 1,
            entity_bits: index + 101,
            script_type_id: index + 201,
            flags: PHASE_ENTRY_FLAG_INVOKE,
        }
    }

    fn contact_3d(seed: f32) -> DispatchContactPoint3D {
        DispatchContactPoint3D {
            position_x: seed,
            position_y: seed + 1.0,
            position_z: seed + 2.0,
            normal_x: seed + 3.0,
            normal_y: seed + 4.0,
            normal_z: seed + 5.0,
            penetration: seed + 6.0,
            impulse: seed + 7.0,
        }
    }

    fn contact_2d(seed: f32) -> DispatchContactPoint2D {
        DispatchContactPoint2D {
            position_x: seed,
            position_y: seed + 1.0,
            normal_x: seed + 2.0,
            normal_y: seed + 3.0,
            penetration: seed + 4.0,
            impulse: seed + 5.0,
        }
    }

    fn retirement(index: usize) -> RetirementIdentity {
        let identity = index as u64 + 1;
        RetirementIdentity {
            table_owner_id: 1,
            reference_id: identity,
            concrete_type_id: 2,
            layout_id: 3,
            gc_handle: identity,
            reason: 4,
        }
    }

    #[test]
    fn phase_request_uses_one_crossing_and_whole_tail_payload() {
        let mut world = world();
        let entries = vec![phase_entry(0), phase_entry(1)];

        assert!(dispatch_phase(
            &mut world,
            ScriptDispatchPhase::Update,
            0.25,
            &entries,
        ));

        let state = world.resource::<ManagedDispatchState>();
        assert_eq!(state.crossing_count(), 1);
        assert!(world
            .get_resource::<ActiveManagedDispatchSerial>()
            .is_none());
        CLEANED_SERIAL.with(|serial| assert_ne!(serial.get(), 0));
        CAPTURE.with(|capture| {
            let capture = capture.borrow();
            assert_eq!(capture.headers.len(), 1);
            assert_eq!(capture.headers[0].payload_offset, 96);
            assert_eq!(capture.headers[0].payload_length, 64);
            assert_eq!(capture.phases[0].1, entries);
            assert_eq!(capture.phases[0].0.delta_seconds, 0.25);
        });
    }

    #[test]
    fn controls_in_one_callback_share_one_active_serial() {
        let mut world = world();
        dispatch_controls(
            &mut world,
            &[
                DispatchControlBatch::Empty(ScriptDispatchControl::BeginFrame),
                DispatchControlBatch::Empty(ScriptDispatchControl::PumpEvents),
                DispatchControlBatch::Empty(ScriptDispatchControl::EndFrame),
            ],
        );

        CAPTURE.with(|capture| {
            let capture = capture.borrow();
            let controls = &capture.controls[0];
            assert_eq!(controls.len(), 3);
            assert!(controls
                .iter()
                .all(|control| control.dispatch_serial == controls[0].dispatch_serial));
            CLEANED_SERIAL.with(|serial| assert_eq!(serial.get(), controls[0].dispatch_serial));
        });
        assert!(world
            .get_resource::<ActiveManagedDispatchSerial>()
            .is_none());
    }

    #[test]
    fn entity_destroyed_control_carries_entity_context_without_entries() {
        let mut world = world();
        assert!(dispatch_controls(
            &mut world,
            &[DispatchControlBatch::EntityDestroyed {
                entity_bits: 0x0000_0002_0000_0001,
            }],
        ));

        CAPTURE.with(|capture| {
            let capture = capture.borrow();
            let control = capture.controls[0][0];
            assert_eq!(control.control, ScriptDispatchControl::EntityDestroyed);
            assert_eq!(control.entries_offset, 0);
            assert_eq!(control.entry_count, 0);
            assert_eq!(control.context_entity_bits, 0x0000_0002_0000_0001);
            CLEANED_SERIAL.with(|serial| assert_eq!(serial.get(), control.dispatch_serial));
        });
    }

    #[test]
    fn retirement_dispatch_chunks_exactly_at_the_entry_limit() {
        let exact = (0..MAX_RETIREMENT_ENTRIES_PER_PACKET)
            .map(retirement)
            .collect::<Vec<_>>();
        let mut exact_world = world();
        assert!(dispatch_reference_retirements(&mut exact_world, 17, &exact));
        assert_eq!(
            exact_world
                .resource::<ManagedDispatchState>()
                .crossing_count(),
            1
        );
        CAPTURE.with(|capture| {
            let capture = capture.borrow();
            assert_eq!(capture.retirements.len(), 1);
            assert_eq!(capture.retirements[0].0, 17);
            assert_eq!(capture.retirements[0].1, exact);
            assert_eq!(capture.headers[0].record_count, 1);
            assert_eq!(
                capture.headers[0].used_bytes as usize,
                PACKET_HEADER_BYTES
                    + DispatchControlRecord::SIZE
                    + exact.len() * RetirementIdentity::SIZE
            );
        });

        let overflow = (0..=MAX_RETIREMENT_ENTRIES_PER_PACKET)
            .map(retirement)
            .collect::<Vec<_>>();
        let mut overflow_world = world();
        assert!(dispatch_reference_retirements(
            &mut overflow_world,
            23,
            &overflow,
        ));
        assert_eq!(
            overflow_world
                .resource::<ManagedDispatchState>()
                .crossing_count(),
            2
        );
        CAPTURE.with(|capture| {
            let capture = capture.borrow();
            assert_eq!(capture.retirements.len(), 2);
            assert_eq!(capture.retirements[0].0, 23);
            assert_eq!(capture.retirements[1].0, 23);
            assert_eq!(capture.headers.len(), 2);
            assert_ne!(capture.headers[0].storage_epoch, 0);
            assert!(capture.headers[1].storage_epoch >= capture.headers[0].storage_epoch);
            assert_eq!(
                capture.retirements[0].1.len(),
                MAX_RETIREMENT_ENTRIES_PER_PACKET
            );
            assert_eq!(capture.retirements[1].1.len(), 1);
            let captured = capture
                .retirements
                .iter()
                .flat_map(|(_, entries)| entries.iter().copied())
                .collect::<Vec<_>>();
            assert_eq!(captured, overflow);
        });
    }

    #[test]
    fn physics_controls_pack_zero_and_nonzero_contacts_canonically_in_one_crossing() {
        let mut world = world();
        let contacts_3d = vec![contact_3d(1.0), contact_3d(10.0)];
        let contacts_2d = vec![contact_2d(20.0), contact_2d(30.0)];
        let trigger_3d = vec![
            DispatchTriggerEntry {
                gc_handle: 21,
                entity_bits: 22,
                other_entity_bits: 23,
                kind: 0,
            },
            DispatchTriggerEntry {
                gc_handle: 24,
                entity_bits: 25,
                other_entity_bits: 26,
                kind: 2,
            },
        ];
        let trigger_2d = vec![DispatchTriggerEntry {
            gc_handle: 31,
            entity_bits: 32,
            other_entity_bits: 33,
            kind: 1,
        }];

        dispatch_controls(
            &mut world,
            &[
                DispatchControlBatch::Collision3D {
                    entries: vec![
                        DispatchCollisionBatchEntry {
                            gc_handle: 1,
                            entity_bits: 2,
                            other_entity_bits: 3,
                            contacts_count: 0,
                            impulse0: 4.0,
                            impulse1: 0.0,
                            kind: 0,
                        },
                        DispatchCollisionBatchEntry {
                            gc_handle: 5,
                            entity_bits: 6,
                            other_entity_bits: 7,
                            contacts_count: 2,
                            impulse0: 8.0,
                            impulse1: 0.0,
                            kind: 2,
                        },
                    ],
                    contacts: contacts_3d.clone(),
                },
                DispatchControlBatch::Collision2D {
                    entries: vec![
                        DispatchCollisionBatchEntry {
                            gc_handle: 11,
                            entity_bits: 12,
                            other_entity_bits: 13,
                            contacts_count: 1,
                            impulse0: 14.0,
                            impulse1: 15.0,
                            kind: 1,
                        },
                        DispatchCollisionBatchEntry {
                            gc_handle: 16,
                            entity_bits: 17,
                            other_entity_bits: 18,
                            contacts_count: 1,
                            impulse0: 19.0,
                            impulse1: 20.0,
                            kind: 2,
                        },
                    ],
                    contacts: contacts_2d.clone(),
                },
                DispatchControlBatch::Trigger3D {
                    entries: trigger_3d.clone(),
                },
                DispatchControlBatch::Trigger2D {
                    entries: trigger_2d.clone(),
                },
            ],
        );

        assert_eq!(world.resource::<ManagedDispatchState>().crossing_count(), 1);
        CAPTURE.with(|capture| {
            let capture = capture.borrow();
            assert_eq!(capture.headers[0].payload_offset, 192);
            assert_eq!(capture.headers[0].payload_length, 400);
            assert_eq!(capture.controls[0][0].entries_offset, 192);
            assert_eq!(capture.controls[0][1].entries_offset, 352);
            assert_eq!(capture.controls[0][2].entries_offset, 496);
            assert_eq!(capture.controls[0][3].entries_offset, 560);

            let (entries_3d, captured_contacts_3d) = &capture.collision_3d[0];
            assert_eq!(entries_3d[0].contacts_offset, 0);
            assert_eq!(entries_3d[0].contacts_count, 0);
            assert_eq!(entries_3d[1].contacts_offset, 288);
            assert_eq!(entries_3d[1].contacts_count, 2);
            assert_eq!(entries_3d[0].impulse1.to_bits(), 0);
            assert_eq!(entries_3d[1].impulse1.to_bits(), 0);
            assert_eq!(captured_contacts_3d, &contacts_3d);

            let (entries_2d, captured_contacts_2d) = &capture.collision_2d[0];
            assert_eq!(entries_2d[0].contacts_offset, 448);
            assert_eq!(entries_2d[1].contacts_offset, 472);
            assert_eq!(
                (entries_2d[0].impulse0, entries_2d[0].impulse1),
                (14.0, 15.0)
            );
            assert_eq!(
                (entries_2d[1].impulse0, entries_2d[1].impulse1),
                (19.0, 20.0)
            );
            assert_eq!(captured_contacts_2d, &contacts_2d);

            assert_eq!(
                capture.triggers,
                vec![
                    (ScriptDispatchControl::Trigger3D, trigger_3d),
                    (ScriptDispatchControl::Trigger2D, trigger_2d),
                ]
            );
            let serial = capture.controls[0][0].dispatch_serial;
            assert!(capture.controls[0]
                .iter()
                .all(|control| control.dispatch_serial == serial));
        });
    }

    #[test]
    fn concurrent_world_callbacks_observe_strictly_increasing_epochs() {
        use std::sync::{Arc, Barrier};

        CONCURRENT_EPOCHS
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clear();
        let barrier = Arc::new(Barrier::new(9));
        let threads = (0..8)
            .map(|_| {
                let barrier = Arc::clone(&barrier);
                std::thread::spawn(move || {
                    barrier.wait();
                    let mut world = World::new();
                    world.insert_resource(ScriptDispatcher {
                        dispatch_packet: Some(concurrent_dispatch),
                    });
                    world.insert_resource(ScriptStorageEpoch::default());
                    world.insert_resource(ManagedDispatchState::default());
                    dispatch_phase(
                        &mut world,
                        ScriptDispatchPhase::Update,
                        0.0,
                        &[phase_entry(0)],
                    );
                })
            })
            .collect::<Vec<_>>();
        barrier.wait();
        for thread in threads {
            thread.join().unwrap();
        }

        let epochs = CONCURRENT_EPOCHS
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        assert_eq!(epochs.len(), 8);
        assert!(epochs.windows(2).all(|pair| pair[0] < pair[1]));
    }

    #[test]
    fn small_packet_after_large_packet_crosses_only_small_capacity() {
        let mut world = world();
        let entries = (0..512).map(phase_entry).collect::<Vec<_>>();
        dispatch_phase(&mut world, ScriptDispatchPhase::Update, 0.0, &entries);
        let after_large = world.resource::<ManagedDispatchState>().crossing_bytes();

        dispatch_phase(&mut world, ScriptDispatchPhase::LateUpdate, 0.0, &[]);

        let state = world.resource::<ManagedDispatchState>();
        assert_eq!(state.crossing_count(), 2);
        assert_eq!(
            state.crossing_bytes() - after_large,
            MIN_REVERSE_CAPACITY as u64
        );
        CAPTURE.with(|capture| {
            let capture = capture.borrow();
            assert!(capture.capacities[0] > MIN_REVERSE_CAPACITY);
            assert_eq!(capture.capacities[1], MIN_REVERSE_CAPACITY);
        });
    }

    #[test]
    fn caught_fatal_preserves_state_and_next_dispatch_advances_serials() {
        let mut world = world();
        FATAL_RESPONSE.with(|fatal| fatal.set(true));

        let result = catch_unwind(AssertUnwindSafe(|| {
            dispatch_phase(
                &mut world,
                ScriptDispatchPhase::Update,
                0.0,
                &[phase_entry(0)],
            );
        }));

        assert!(result.is_err());
        CAPTURE.with(|capture| assert_eq!(capture.borrow().headers.len(), 1));
        assert!(world
            .get_resource::<ActiveManagedDispatchSerial>()
            .is_none());
        CLEANED_SERIAL.with(|serial| assert_ne!(serial.get(), 0));
        assert_eq!(world.resource::<ManagedDispatchState>().crossing_count(), 1);

        FATAL_RESPONSE.with(|fatal| fatal.set(false));
        dispatch_phase(
            &mut world,
            ScriptDispatchPhase::Update,
            0.0,
            &[phase_entry(1)],
        );

        assert_eq!(world.resource::<ManagedDispatchState>().crossing_count(), 2);
        CAPTURE.with(|capture| {
            let capture = capture.borrow();
            assert_eq!(
                capture
                    .headers
                    .iter()
                    .map(|header| header.request_id)
                    .collect::<Vec<_>>(),
                vec![1, 2]
            );
            assert_eq!(
                capture
                    .phases
                    .iter()
                    .map(|(phase, _)| phase.dispatch_serial)
                    .collect::<Vec<_>>(),
                vec![1, 2]
            );
        });
        assert!(world
            .get_resource::<ActiveManagedDispatchSerial>()
            .is_none());
    }
}
