//! Test fixture: a native plugin whose scripts read engine event streams.
//!
//! Same shape as the `script-plugin` fixture - it exports the plugin manifest
//! (`_acacia_manifest`) and registers its scripts into the linked-in record
//! slices - but its two scripts exist to exercise one thing: polling an event stream
//! from inside a real plugin dylib, on both script arms.
//!
//! * `Watcher` is exclusive (no declared access) and runs in the world-exclusive
//!   runner.
//! * `Listener` declares `event_read(JointBrokenEvent3D)` and runs as a declared
//!   parallel node over that view.
//! * `Bouncer` (exclusive) and `Bumper` (declared) are the gameplay pair: each
//!   polls the real contact stream and, when a contact names its own node,
//!   writes the response back into an engine component on that node.
//!
//! All four read through `cx.events::<E>()`. This crate is compiled as its own
//! cargo graph, so every `TypeId` it mints differs from the host's: a stream
//! looked up by the plugin's own id is always empty, no matter how many events
//! the host published. The reads below only reach real events because the host
//! resolves the stream by canonical name and hands back its own accessor. An
//! in-process test shares one graph with the host and cannot tell the two apart,
//! which is why this fixture exists.
//!
//! # Layout across two cargo graphs
//!
//! `Watcher` and `Listener` deliberately read the all-`Copy` events: a couple of
//! `Entity`s, an `f32` and a fieldless enum, whose layout the two compilations
//! agree on without depending on how any dependency's features unified.
//!
//! `CollisionEvent3D` is not in that class - it carries a
//! `SmallVec<[ContactPoint3D; 4]>` and `glam::Vec3`, and both of those crates
//! have features that change layout (`smallvec/union` swaps the inline
//! representation for a union; `glam/cuda` raises `Vec3`'s alignment). This
//! fixture is its own workspace with its own lock, so its resolve of those two
//! crates is independent of the host's and could in principle differ. Reading
//! the event anyway is what a real plugin does, so instead of avoiding it the
//! fixture publishes [`script_event_plugin_collision_layout`] - a fingerprint of
//! the sizes, alignments and field offsets *this* compilation sees - for the
//! host to compare against its own before it lets a script touch the stream. A
//! divergence is then a named test failure instead of silently reinterpreted
//! memory.

use std::mem::{align_of, offset_of, size_of};
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

use acacia_dylib::export_lib;
use acacia_physics3d::events::{
    CollisionEvent3D, ContactPoint3D, JointBrokenEvent3D, TriggerEvent3D, TriggerEventKind3D,
};
use acacia_physics3d::Rigidbody3D;
use acacia_script_rs::{script, ScriptCtx, Update};

/// "Nothing observed": no valid entity index, kind code or `f32` bit pattern
/// this fixture ever stores collides with it.
const NONE: u32 = u32::MAX;

/// The gravity scale a contact-responding script pins its own body to. No
/// default path produces it (`Rigidbody3D::default()` is `1.0`), so finding it
/// in the world proves the write came from the script.
const LANDED_GRAVITY_SCALE: f32 = 0.125;

// Process-global observations, shared across every load of this library in the
// process; `script_event_plugin_reset` zeroes them for a known baseline.
static UPDATE_COUNT: AtomicUsize = AtomicUsize::new(0);
static TRIGGER_COUNT: AtomicUsize = AtomicUsize::new(0);
static TRIGGER_ENTITY: AtomicU32 = AtomicU32::new(NONE);
static TRIGGER_KIND: AtomicU32 = AtomicU32::new(NONE);
static DECLARED_UPDATE_COUNT: AtomicUsize = AtomicUsize::new(0);
static JOINT_COUNT: AtomicUsize = AtomicUsize::new(0);
static JOINT_FORCE_BITS: AtomicU32 = AtomicU32::new(NONE);
static BOUNCER_HITS: AtomicUsize = AtomicUsize::new(0);
static BOUNCER_CONTACTS: AtomicUsize = AtomicUsize::new(0);
static BUMPER_HITS: AtomicUsize = AtomicUsize::new(0);
static BUMPER_CONTACTS: AtomicUsize = AtomicUsize::new(0);

fn kind_code(kind: TriggerEventKind3D) -> u32 {
    match kind {
        TriggerEventKind3D::Enter => 0,
        TriggerEventKind3D::Stay => 1,
        TriggerEventKind3D::Exit => 2,
    }
}

/// An exclusive script (no declared access) that polls the trigger stream every
/// update and publishes what it saw.
#[script]
#[derive(Default, Clone)]
struct Watcher {
    /// Non-authored internal state, so the script is not a bare unit struct.
    seen: u32,
}

impl Update for Watcher {
    fn update(&mut self, cx: &mut ScriptCtx) {
        UPDATE_COUNT.fetch_add(1, Ordering::SeqCst);
        let events = cx.events::<TriggerEvent3D>();
        self.seen += events.len() as u32;
        TRIGGER_COUNT.store(events.len(), Ordering::SeqCst);
        match events.first() {
            Some(event) => {
                TRIGGER_ENTITY.store(event.entity_a.index(), Ordering::SeqCst);
                TRIGGER_KIND.store(kind_code(event.kind), Ordering::SeqCst);
            }
            None => {
                TRIGGER_ENTITY.store(NONE, Ordering::SeqCst);
                TRIGGER_KIND.store(NONE, Ordering::SeqCst);
            }
        }
    }
}

/// A declared script whose only declared axis is an event read: that alone has
/// to be enough to schedule it as a parallel node with a resolved access.
#[script(access(event_read(JointBrokenEvent3D)))]
#[derive(Default, Clone)]
struct Listener {
    seen: u32,
}

impl Update for Listener {
    fn update(&mut self, cx: &mut ScriptCtx) {
        DECLARED_UPDATE_COUNT.fetch_add(1, Ordering::SeqCst);
        let events = cx.events::<JointBrokenEvent3D>();
        self.seen += events.len() as u32;
        JOINT_COUNT.store(events.len(), Ordering::SeqCst);
        JOINT_FORCE_BITS.store(
            events
                .first()
                .map_or(NONE, |event| event.breaking_force.to_bits()),
            Ordering::SeqCst,
        );
    }
}

/// Poll the contact stream for events naming this script's own node and, if any
/// arrived, respond *in the world*: pin the body's gravity scale to
/// [`LANDED_GRAVITY_SCALE`] and park the number of contact points the batch
/// carried in `linear_damping`. Returns `(hits, contact points)`.
///
/// The damping write is what makes the response payload-derived: the count comes
/// out of each event's `SmallVec`, so a host that reads a plausible damping back
/// knows the variable-length part of the event survived the crossing, not just
/// the fixed header.
fn respond_to_contacts(cx: &mut ScriptCtx) -> (usize, usize) {
    let me = cx.entity();
    let mut hits = 0usize;
    let mut contacts = 0usize;
    for event in cx.events::<CollisionEvent3D>().iter() {
        if event.entity_a != me && event.entity_b != me {
            continue;
        }
        hits += 1;
        contacts += event.contact_points.len();
    }
    if hits == 0 {
        return (0, 0);
    }
    if let Some(body) = cx.get_mut::<Rigidbody3D>() {
        body.gravity_scale = LANDED_GRAVITY_SCALE;
        if contacts > 0 {
            body.linear_damping = contacts as f32;
        }
    }
    (hits, contacts)
}

/// The gameplay loop on the exclusive arm: a body that reacts to its own
/// contacts with no declared access at all.
#[script]
#[derive(Default, Clone)]
struct Bouncer {
    /// Contacts this instance has responded to, kept as script state.
    hits: u32,
}

impl Update for Bouncer {
    fn update(&mut self, cx: &mut ScriptCtx) {
        let (hits, contacts) = respond_to_contacts(cx);
        self.hits += hits as u32;
        BOUNCER_HITS.fetch_add(hits, Ordering::SeqCst);
        BOUNCER_CONTACTS.fetch_add(contacts, Ordering::SeqCst);
    }
}

/// The same loop on the declared arm: the stream read and the component write
/// are both declared, so this runs as a parallel node whose `Access` the
/// scheduler serializes against any other writer of `Rigidbody3D`.
#[script(access(event_read(CollisionEvent3D), write(Rigidbody3D)))]
#[derive(Default, Clone)]
struct Bumper {
    hits: u32,
}

impl Update for Bumper {
    fn update(&mut self, cx: &mut ScriptCtx) {
        let (hits, contacts) = respond_to_contacts(cx);
        self.hits += hits as u32;
        BUMPER_HITS.fetch_add(hits, Ordering::SeqCst);
        BUMPER_CONTACTS.fetch_add(contacts, Ordering::SeqCst);
    }
}

/// FNV-1a over the layout facts the contact-reading scripts above reinterpret
/// byte-for-byte across the plugin boundary.
///
/// Deliberately duplicated on the host side rather than shared: the point is
/// that *two independent compilations* compute it from their own view of these
/// types, so a shared helper would defeat it.
const fn fingerprint(parts: &[usize]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mut part = 0;
    while part < parts.len() {
        let mut byte = 0;
        while byte < 8 {
            hash ^= ((parts[part] >> (byte * 8)) & 0xff) as u64;
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
            byte += 1;
        }
        part += 1;
    }
    hash
}

/// This compilation's layout for every type the contact scripts reinterpret
/// across the boundary: the event, its contact-point element, and the component
/// the response is written into.
#[unsafe(no_mangle)]
pub extern "C" fn script_event_plugin_collision_layout() -> u64 {
    fingerprint(&[
        size_of::<CollisionEvent3D>(),
        align_of::<CollisionEvent3D>(),
        offset_of!(CollisionEvent3D, entity_a),
        offset_of!(CollisionEvent3D, entity_b),
        offset_of!(CollisionEvent3D, kind),
        offset_of!(CollisionEvent3D, contact_points),
        offset_of!(CollisionEvent3D, total_normal_impulse),
        offset_of!(CollisionEvent3D, total_tangent_impulse),
        size_of::<ContactPoint3D>(),
        align_of::<ContactPoint3D>(),
        offset_of!(ContactPoint3D, position),
        offset_of!(ContactPoint3D, normal),
        offset_of!(ContactPoint3D, penetration),
        offset_of!(ContactPoint3D, impulse),
        size_of::<Rigidbody3D>(),
        align_of::<Rigidbody3D>(),
        offset_of!(Rigidbody3D, gravity_scale),
        offset_of!(Rigidbody3D, linear_damping),
    ])
}

/// The gravity scale a responding script writes, as raw `f32` bits, so the host
/// asserts against the fixture's own sentinel instead of a copied literal.
#[unsafe(no_mangle)]
pub extern "C" fn script_event_plugin_landed_gravity_bits() -> u32 {
    LANDED_GRAVITY_SCALE.to_bits()
}

/// Contacts the exclusive `Bouncer` has responded to.
#[unsafe(no_mangle)]
pub extern "C" fn script_event_plugin_bouncer_hits() -> usize {
    BOUNCER_HITS.load(Ordering::SeqCst)
}

/// Contact points the exclusive `Bouncer` read out of those events.
#[unsafe(no_mangle)]
pub extern "C" fn script_event_plugin_bouncer_contacts() -> usize {
    BOUNCER_CONTACTS.load(Ordering::SeqCst)
}

/// Contacts the declared `Bumper` has responded to.
#[unsafe(no_mangle)]
pub extern "C" fn script_event_plugin_bumper_hits() -> usize {
    BUMPER_HITS.load(Ordering::SeqCst)
}

/// Contact points the declared `Bumper` read out of those events.
#[unsafe(no_mangle)]
pub extern "C" fn script_event_plugin_bumper_contacts() -> usize {
    BUMPER_CONTACTS.load(Ordering::SeqCst)
}

/// Number of `Watcher::update` calls so far.
#[unsafe(no_mangle)]
pub extern "C" fn script_event_plugin_update_count() -> usize {
    UPDATE_COUNT.load(Ordering::SeqCst)
}

/// How many `TriggerEvent3D`s the exclusive script saw on its last update.
#[unsafe(no_mangle)]
pub extern "C" fn script_event_plugin_trigger_count() -> usize {
    TRIGGER_COUNT.load(Ordering::SeqCst)
}

/// `entity_a`'s index on the first trigger event of the last update, or
/// `u32::MAX` when the stream was empty.
#[unsafe(no_mangle)]
pub extern "C" fn script_event_plugin_trigger_entity() -> u32 {
    TRIGGER_ENTITY.load(Ordering::SeqCst)
}

/// The first trigger event's kind as `0 = Enter`, `1 = Stay`, `2 = Exit`, or
/// `u32::MAX` when the stream was empty.
#[unsafe(no_mangle)]
pub extern "C" fn script_event_plugin_trigger_kind() -> u32 {
    TRIGGER_KIND.load(Ordering::SeqCst)
}

/// Number of `Listener::update` calls so far (the declared arm).
#[unsafe(no_mangle)]
pub extern "C" fn script_event_plugin_declared_update_count() -> usize {
    DECLARED_UPDATE_COUNT.load(Ordering::SeqCst)
}

/// How many `JointBrokenEvent3D`s the declared script saw on its last update.
#[unsafe(no_mangle)]
pub extern "C" fn script_event_plugin_joint_count() -> usize {
    JOINT_COUNT.load(Ordering::SeqCst)
}

/// The first joint event's `breaking_force` as raw `f32` bits, or `u32::MAX`
/// when the stream was empty.
#[unsafe(no_mangle)]
pub extern "C" fn script_event_plugin_joint_force_bits() -> u32 {
    JOINT_FORCE_BITS.load(Ordering::SeqCst)
}

/// Reset every observation so a test starts from a known baseline.
#[unsafe(no_mangle)]
pub extern "C" fn script_event_plugin_reset() {
    UPDATE_COUNT.store(0, Ordering::SeqCst);
    TRIGGER_COUNT.store(0, Ordering::SeqCst);
    TRIGGER_ENTITY.store(NONE, Ordering::SeqCst);
    TRIGGER_KIND.store(NONE, Ordering::SeqCst);
    DECLARED_UPDATE_COUNT.store(0, Ordering::SeqCst);
    JOINT_COUNT.store(0, Ordering::SeqCst);
    JOINT_FORCE_BITS.store(NONE, Ordering::SeqCst);
    BOUNCER_HITS.store(0, Ordering::SeqCst);
    BOUNCER_CONTACTS.store(0, Ordering::SeqCst);
    BUMPER_HITS.store(0, Ordering::SeqCst);
    BUMPER_CONTACTS.store(0, Ordering::SeqCst);
}

// The ordinary plugin manifest, so the acacia-dylib loader accepts this as a
// native plugin (it requires at least one export). The observation getters
// double as the exports.
export_lib! {
    name: "script_event_plugin",
    version: "0.1.0",
    exports: [
        script_event_plugin_update_count,
        script_event_plugin_trigger_count,
        script_event_plugin_trigger_entity,
        script_event_plugin_trigger_kind,
        script_event_plugin_declared_update_count,
        script_event_plugin_joint_count,
        script_event_plugin_joint_force_bits,
        script_event_plugin_collision_layout,
        script_event_plugin_landed_gravity_bits,
        script_event_plugin_bouncer_hits,
        script_event_plugin_bouncer_contacts,
        script_event_plugin_bumper_hits,
        script_event_plugin_bumper_contacts,
        script_event_plugin_reset,
    ],
}
