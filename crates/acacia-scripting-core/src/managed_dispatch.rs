mod control;
mod control_packet;
mod phase;
mod response;

#[cfg(test)]
#[path = "tests/managed_dispatch/mod.rs"]
mod tests;

use acacia_ecs::{Resource, World};
use std::cell::Cell;
use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard};

use crate::dispatch::ScriptDispatcher;
use crate::script_mutation::advance_or_join_script_storage_mutation_publication;
use crate::script_packet::{
    DispatchAttachmentEntry, DispatchContactPoint2D, DispatchContactPoint3D,
    DispatchLifecycleEntry, DispatchTriggerEntry, RetirementIdentity, RevisionExhausted,
    ScriptDispatchControl, WireRecord, MAX_PACKET_BYTES, MAX_PHASE_ENTRIES, MAX_TEXT_BYTES,
    PACKET_HEADER_BYTES,
};

pub use control::{
    abort_deferred_controls, dispatch_controls, dispatch_controls_then,
    dispatch_controls_unflushed, dispatch_or_defer_controls, flush_deferred_controls,
};
pub use phase::{dispatch_phase, dispatch_phase_unflushed};

use response::{claim_storage_epoch, invoke};

const MIN_REVERSE_CAPACITY: usize = PACKET_HEADER_BYTES + MAX_TEXT_BYTES;
pub const MAX_RETIREMENT_ENTRIES_PER_PACKET: usize = MAX_PHASE_ENTRIES;
const MAX_DEFERRED_CONTROL_CALLS: usize = 1_024;
const _: () = {
    assert!(
        PACKET_HEADER_BYTES
            + crate::script_packet::DispatchControlRecord::SIZE
            + MAX_RETIREMENT_ENTRIES_PER_PACKET * RetirementIdentity::SIZE
            <= MAX_PACKET_BYTES
    );
};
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

#[derive(Clone, Debug)]
pub enum DispatchControlBatch {
    Method {
        target: DispatchMethodTarget,
        payload: Vec<u8>,
    },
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

#[derive(Clone, Copy, Debug)]
pub struct DispatchMethodTarget {
    pub gc_handle: u64,
    pub entity_bits: u64,
    pub script_type_id: u64,
    pub attachment_identity: u64,
    pub method_id: u64,
}

type DeferredControlCompletion = Box<dyn FnOnce(&mut World) + Send + Sync>;

struct DeferredManagedControlCall {
    controls: Vec<DispatchControlBatch>,
    completion: Option<DeferredControlCompletion>,
}

#[derive(Default)]
struct DeferredManagedControlCalls {
    calls: VecDeque<DeferredManagedControlCall>,
    draining: bool,
    accepted_calls: usize,
    accepted_work_items: usize,
    failure: Option<String>,
}

impl Resource for DeferredManagedControlCalls {}

#[derive(Debug)]
struct ManagedDispatchPoison {
    message: String,
}

impl Resource for ManagedDispatchPoison {}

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

pub fn is_managed_dispatch_poisoned(world: &World) -> bool {
    world.get_resource::<ManagedDispatchPoison>().is_some()
}

pub fn reset_managed_dispatch_after_play_exit(world: &mut World) {
    assert!(
        world
            .get_resource::<ActiveManagedDispatchSerial>()
            .is_none(),
        "cannot reset managed dispatch during an active crossing"
    );
    control::clear_deferred_control_calls(world);
    world.remove_resource::<ManagedDispatchPoison>();
    crate::script_fatal::clear();
}

pub fn bail_if_managed_dispatch_failed(world: &mut World) {
    if let Some(fatal) = crate::script_fatal::take() {
        poison_managed_dispatch(
            world,
            format!(
                "managed callback reported an engine-access fatal: {}",
                fatal.message
            ),
        );
        crate::script_fatal::report(fatal);
    }
    if let Some(poison) = world.get_resource::<ManagedDispatchPoison>() {
        crate::script_fatal::report(crate::script_fatal::EngineAccessFatal {
            violation: crate::script_fatal::EngineAccessViolation::Unknown,
            entity_bits: 0,
            script_type_id: 0,
            message: poison.message.clone(),
        });
    }
    crate::script_fatal::bail_if_fatal();
}

fn poison_managed_dispatch(world: &mut World, message: String) {
    if world.get_resource::<ManagedDispatchPoison>().is_none() {
        world.insert_resource(ManagedDispatchPoison { message });
    }
}

pub fn advance_reference_retirement_epoch(world: &mut World) -> Result<u64, RevisionExhausted> {
    advance_or_join_script_storage_mutation_publication(world).map(|revision| revision.get())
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

const fn align8(value: usize) -> usize {
    (value + 7) & !7
}
