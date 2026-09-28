//! The in-graph script and data types the boot-wiring tests install.
//!
//! A project's scripts are compiled into the same binary as the runtime, so the
//! fixtures are too: the `#[script]` and `#[data]` derives append their record
//! builders to this test binary's own registration slices, which is exactly what
//! [`wire_native_rust_scripts`](crate::rust_scripts::wire_native_rust_scripts)
//! walks. Nothing here is a plugin and nothing crosses an FFI boundary, so the
//! observations below are plain statics this process reads back directly.
//!
//! The slices are per-binary, not per-test, so every wiring call registers every
//! type below at once: a test authors only the scripts it asserts on and leaves
//! the rest registered but unattached. That also means a fixture's *declared*
//! access is resolved in every wiring test, which is what
//! [`register_declared_components`] is for.

use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard};

#[cfg(feature = "acacia-physics3d")]
use acacia_physics3d::events::CollisionEvent3D;
#[cfg(feature = "acacia-physics3d")]
use acacia_physics3d::Rigidbody3D;
use acacia_script_rs::{data, script, NodeRef, OnDestroy, ScriptCtx, TimeResource, Update};

/// The fixture identities, as the derives spell them: `<crate>::<Type>`.
pub(super) const TICKER: &str = "acacia_runtime::Ticker";
pub(super) const TRAIL: &str = "acacia_runtime::Trail";
pub(super) const SETTINGS: &str = "acacia_runtime::Settings";

/// Not a bit pattern any read of a live clock produces: it marks "the script
/// asked for `TimeResource` and the host handed back nothing".
pub(super) const MISSING_DELTA_BITS: u32 = u32::MAX;

static UPDATE_COUNT: AtomicUsize = AtomicUsize::new(0);
static DESTROY_COUNT: AtomicUsize = AtomicUsize::new(0);
static LAST_DELTA_BITS: AtomicU32 = AtomicU32::new(MISSING_DELTA_BITS);
static TICKER_SUMMARY: Mutex<String> = Mutex::new(String::new());
static TRAIL_SUMMARY: Mutex<String> = Mutex::new(String::new());

/// Serialize the tests that assert exact observation values against each other:
/// the fixtures' statics are process-global, so two tests ticking a `Ticker`
/// under cargo's parallel runner would otherwise share a counter.
pub(super) fn lock_fixtures() -> MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Return every observation to a known baseline.
pub(super) fn reset() {
    UPDATE_COUNT.store(0, Ordering::SeqCst);
    DESTROY_COUNT.store(0, Ordering::SeqCst);
    LAST_DELTA_BITS.store(MISSING_DELTA_BITS, Ordering::SeqCst);
    store(&TICKER_SUMMARY, String::new());
    store(&TRAIL_SUMMARY, String::new());
    PANICKER_ENTRIES.store(0, Ordering::SeqCst);
    SURVIVOR_COUNT.store(0, Ordering::SeqCst);
    #[cfg(feature = "acacia-physics3d")]
    {
        BOUNCER_HITS.store(0, Ordering::SeqCst);
        BOUNCER_CONTACTS.store(0, Ordering::SeqCst);
        BUMPER_HITS.store(0, Ordering::SeqCst);
        BUMPER_CONTACTS.store(0, Ordering::SeqCst);
    }
}

/// How many times `Ticker::update` has run.
pub(super) fn update_count() -> usize {
    UPDATE_COUNT.load(Ordering::SeqCst)
}

/// How many times `Ticker::on_destroy` has run.
pub(super) fn destroy_count() -> usize {
    DESTROY_COUNT.load(Ordering::SeqCst)
}

/// The `delta_time` `Ticker` last read out of the world's `TimeResource`, as
/// raw `f32` bits; [`MISSING_DELTA_BITS`] means the lookup found nothing.
pub(super) fn last_delta_bits() -> u32 {
    LAST_DELTA_BITS.load(Ordering::SeqCst)
}

/// What `Ticker::update` last saw in its own authored fields.
pub(super) fn ticker_summary() -> String {
    load(&TICKER_SUMMARY)
}

/// What `Trail::update` last saw in its own authored list fields.
pub(super) fn trail_summary() -> String {
    load(&TRAIL_SUMMARY)
}

fn store(slot: &Mutex<String>, value: String) {
    *slot.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = value;
}

fn load(slot: &Mutex<String>) -> String {
    slot.lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone()
}

/// A script carrying one `#[field]` of each editor-relevant scalar flavour: a
/// number, a heap-owning `String`, and the authored node reference the host
/// extracts into its reference-field registry.
///
/// The declared `resource_read(TimeResource)` makes `Ticker` a *declared* script
/// - the host ticks it through a schedule node instead of the exclusive runner -
/// and bakes a layout claim the registration-time validation and the
/// resolve-time handshake both check. The `execution_order` is read back out of
/// the registry the same way.
#[script(execution_order(-8), access(resource_read(TimeResource)))]
#[derive(Default, Clone)]
struct Ticker {
    /// A plain scalar field.
    #[field]
    speed: u32,
    /// A heap-owning string field.
    #[field]
    label: String,
    /// A node reference field (authored node UUID).
    #[field]
    target: NodeRef,
    /// Non-`#[field]` internal state; bumped each update, absent from the record.
    ticks: u32,
}

impl Update for Ticker {
    fn update(&mut self, cx: &mut ScriptCtx) {
        self.ticks += 1;
        UPDATE_COUNT.fetch_add(1, Ordering::SeqCst);
        store(
            &TICKER_SUMMARY,
            format!(
                "{}|{}|{}|{}",
                self.speed,
                self.label,
                self.target.uuid(),
                self.ticks
            ),
        );
        // The declared resource read, through the host's name-keyed accessor.
        let bits = match cx.resource::<TimeResource>() {
            Some(time) => time.delta_time.to_bits(),
            None => MISSING_DELTA_BITS,
        };
        LAST_DELTA_BITS.store(bits, Ordering::SeqCst);
    }
}

impl OnDestroy for Ticker {
    fn on_destroy(&mut self, _cx: &mut ScriptCtx) {
        DESTROY_COUNT.fetch_add(1, Ordering::SeqCst);
    }
}

/// A script whose `#[field]`s are collections: a fixed-width element list, a
/// heap-owning `String` list, and a reference list. Declares no access, so it
/// rides the exclusive runner rather than a declared node.
///
/// `tags` starts non-empty on purpose. `Default` runs before authored values are
/// overlaid, so a test that authors `tags = []` and reads back an empty list has
/// proved an authored empty array is a value in its own right rather than a
/// missing field.
#[script]
#[derive(Clone)]
struct Trail {
    #[field]
    weights: Vec<f32>,
    #[field]
    tags: Vec<String>,
    #[field]
    targets: Vec<NodeRef>,
}

impl Default for Trail {
    fn default() -> Self {
        Self {
            weights: Vec::new(),
            tags: vec!["unauthored".to_owned()],
            targets: Vec::new(),
        }
    }
}

impl Update for Trail {
    fn update(&mut self, _cx: &mut ScriptCtx) {
        let targets = self
            .targets
            .iter()
            .map(|target| target.uuid().to_string())
            .collect::<Vec<_>>()
            .join(",");
        store(
            &TRAIL_SUMMARY,
            format!("{:?}|{:?}|{targets}", self.weights, self.tags),
        );
    }
}

/// A data type with no script behaviour beside it, so the data section of the
/// linked-in records is populated independently of the script section. Its one
/// authored field keeps the record shaped like a real data asset's.
#[data]
#[derive(Default, Clone)]
struct Settings {
    #[field]
    volume: f32,
}

/// The fault fixtures' identities.
pub(super) const PANICKER: &str = "acacia_runtime::Panicker";
pub(super) const SURVIVOR: &str = "acacia_runtime::Survivor";

static PANICKER_ENTRIES: AtomicUsize = AtomicUsize::new(0);
static SURVIVOR_COUNT: AtomicUsize = AtomicUsize::new(0);

/// How many times `Panicker::update` was entered, counted just before it panics.
pub(super) fn panicker_entries() -> usize {
    PANICKER_ENTRIES.load(Ordering::SeqCst)
}

/// How many times `Survivor::update` ran to completion.
pub(super) fn survivor_count() -> usize {
    SURVIVOR_COUNT.load(Ordering::SeqCst)
}

/// A script whose `Update` always panics.
///
/// `execution_order(-10)` puts it at the head of the pass, so anything ordered
/// behind it runs only if the panic was contained at this script's own entry
/// point instead of unwinding out of the runner.
#[script(execution_order(-10))]
#[derive(Default, Clone)]
struct Panicker {
    /// Non-authored internal state, so the script is not a bare unit struct.
    entries: u32,
}

impl Update for Panicker {
    fn update(&mut self, _cx: &mut ScriptCtx) {
        self.entries += 1;
        PANICKER_ENTRIES.fetch_add(1, Ordering::SeqCst);
        panic!("intentional Rust-script fixture panic");
    }
}

/// Ordered last on purpose: a pass that let [`Panicker`]'s panic escape could
/// never reach this script, so its counter is the "and the pass continues" half
/// of the fault contract.
#[script(execution_order(10))]
#[derive(Default, Clone)]
struct Survivor {
    /// Non-authored internal state, so the script is not a bare unit struct.
    runs: u32,
}

impl Update for Survivor {
    fn update(&mut self, _cx: &mut ScriptCtx) {
        self.runs += 1;
        SURVIVOR_COUNT.fetch_add(1, Ordering::SeqCst);
    }
}

/// The gravity scale a contact-responding script pins its own body to. No
/// default path produces it - `Rigidbody3D::default()` is `1.0` - so finding it
/// in the world proves a script wrote it.
#[cfg(feature = "acacia-physics3d")]
pub(super) const LANDED_GRAVITY_SCALE: f32 = 0.125;

/// The contact-responding fixtures' identities.
#[cfg(feature = "acacia-physics3d")]
pub(super) const BOUNCER: &str = "acacia_runtime::Bouncer";
#[cfg(feature = "acacia-physics3d")]
pub(super) const BUMPER: &str = "acacia_runtime::Bumper";

#[cfg(feature = "acacia-physics3d")]
static BOUNCER_HITS: AtomicUsize = AtomicUsize::new(0);
#[cfg(feature = "acacia-physics3d")]
static BOUNCER_CONTACTS: AtomicUsize = AtomicUsize::new(0);
#[cfg(feature = "acacia-physics3d")]
static BUMPER_HITS: AtomicUsize = AtomicUsize::new(0);
#[cfg(feature = "acacia-physics3d")]
static BUMPER_CONTACTS: AtomicUsize = AtomicUsize::new(0);

/// Contact events `Bouncer` responded to, and the contact points they carried.
#[cfg(feature = "acacia-physics3d")]
pub(super) fn bouncer_hits() -> usize {
    BOUNCER_HITS.load(Ordering::SeqCst)
}

#[cfg(feature = "acacia-physics3d")]
pub(super) fn bouncer_contacts() -> usize {
    BOUNCER_CONTACTS.load(Ordering::SeqCst)
}

/// The same, for the declared arm.
#[cfg(feature = "acacia-physics3d")]
pub(super) fn bumper_hits() -> usize {
    BUMPER_HITS.load(Ordering::SeqCst)
}

#[cfg(feature = "acacia-physics3d")]
pub(super) fn bumper_contacts() -> usize {
    BUMPER_CONTACTS.load(Ordering::SeqCst)
}

/// React to this instance's own contacts: pin the body's gravity scale to
/// [`LANDED_GRAVITY_SCALE`] and park the number of contact points the batch
/// carried in `linear_damping`. Returns `(hits, contact points)`.
///
/// The damping write is what makes the response payload-derived: the count comes
/// out of each event's `SmallVec`, so a plausible damping read back host-side
/// means the variable-length part of the event reached the script, not just the
/// fixed header.
#[cfg(feature = "acacia-physics3d")]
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
#[cfg(feature = "acacia-physics3d")]
#[script]
#[derive(Default, Clone)]
struct Bouncer {
    /// Contacts this instance has responded to, kept as script state.
    hits: u32,
}

#[cfg(feature = "acacia-physics3d")]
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
#[cfg(feature = "acacia-physics3d")]
#[script(access(event_read(CollisionEvent3D), write(Rigidbody3D)))]
#[derive(Default, Clone)]
struct Bumper {
    hits: u32,
}

#[cfg(feature = "acacia-physics3d")]
impl Update for Bumper {
    fn update(&mut self, cx: &mut ScriptCtx) {
        let (hits, contacts) = respond_to_contacts(cx);
        self.hits += hits as u32;
        BUMPER_HITS.fetch_add(hits, Ordering::SeqCst);
        BUMPER_CONTACTS.fetch_add(contacts, Ordering::SeqCst);
    }
}

/// Register the engine components this binary's fixtures declare access to.
///
/// The record slices belong to the binary rather than to a test, so *every*
/// wiring call resolves *every* linked fixture's declared access - including
/// `Bumper`'s `write(Rigidbody3D)`, in tests that build no physics world at all.
/// An unresolved component name is a hard wiring error, so those worlds need the
/// column. This is the same registration `PhysicsPlugin3D` performs and
/// `register_component` is idempotent, so a test that adds the plugin is
/// unaffected either way.
#[cfg(feature = "acacia-physics3d")]
pub(super) fn register_declared_components(world: &mut acacia_ecs::World) {
    world.register_enableable_component::<Rigidbody3D>("Rigidbody3D");
}

/// Without the physics package no fixture declares a component, so there is
/// nothing to register.
#[cfg(not(feature = "acacia-physics3d"))]
pub(super) fn register_declared_components(_world: &mut acacia_ecs::World) {}
