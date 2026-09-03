//! End-to-end integration test for the `#[script]`, `#[data]`, and
//! `export_scripts!` macros.
//!
//! A realistic "plugin" of several scripts is declared with `#[script]`, the
//! `_acacia_scripts` symbol is emitted with `export_scripts!()`, and the
//! manifest that symbol returns is round-tripped through the real host-side
//! [`NativeScriptRegistry`]. Everything the macros are responsible for is
//! asserted against: derived names, callback masks matching
//! the implemented traits, automatic (linkme) registration, the construct/drop
//! thunks, per-callback dispatch, declared-access lists, and zero-callback
//! scripts.

use std::alloc::{alloc, dealloc, Layout};
use std::mem::{align_of, size_of};
use std::sync::atomic::{AtomicUsize, Ordering};

use acacia_ecs::{Entity, World, WorldAccess};
use acacia_script_rs::{
    combine, export_scripts, script, AccessAxis, Awake, Callback, FixedUpdate, LateUpdate,
    NativeScriptRegistry, NodeRef, OnApplicationFocusGained, OnApplicationFocusLost,
    OnApplicationQuit, OnDestroy, OnDisable, OnEnable, ScriptCtx, ScriptName, ScriptSeams, Start,
    Update,
};
use acacia_scripting_core::glam::Vec3;

// The `#[field]` contract - metadata, list stamping, the deserialize thunk, and
// baked defaults - is asserted in [`fields`]; that the expansion resolves its
// own support names rather than the author's is asserted in [`shadowing`].
mod data;
mod fields;
mod shadowing;

// --- The plugin: a spread of scripts exercising every macro responsibility. ---

/// Opts into all eleven lifecycle callbacks; each records a distinct bit so a
/// dispatched thunk proves it reached the *right* method. Bit `1 << i` matches
/// `Callback::ALL[i]`.
#[script]
#[derive(Default, Clone)]
struct Full {
    fired: u32,
}

impl Awake for Full {
    fn awake(&mut self, _cx: &mut ScriptCtx) {
        self.fired |= 1 << 0;
    }
}
impl OnEnable for Full {
    fn on_enable(&mut self, _cx: &mut ScriptCtx) {
        self.fired |= 1 << 1;
    }
}
impl Start for Full {
    fn start(&mut self, _cx: &mut ScriptCtx) {
        self.fired |= 1 << 2;
    }
}
impl Update for Full {
    fn update(&mut self, _cx: &mut ScriptCtx) {
        self.fired |= 1 << 3;
    }
}
impl FixedUpdate for Full {
    fn fixed_update(&mut self, _cx: &mut ScriptCtx) {
        self.fired |= 1 << 4;
    }
}
impl LateUpdate for Full {
    fn late_update(&mut self, _cx: &mut ScriptCtx) {
        self.fired |= 1 << 5;
    }
}
impl OnDisable for Full {
    fn on_disable(&mut self, _cx: &mut ScriptCtx) {
        self.fired |= 1 << 6;
    }
}
impl OnDestroy for Full {
    fn on_destroy(&mut self, _cx: &mut ScriptCtx) {
        self.fired |= 1 << 7;
    }
}
impl OnApplicationQuit for Full {
    fn on_application_quit(&mut self, _cx: &mut ScriptCtx) {
        self.fired |= 1 << 8;
    }
}
impl OnApplicationFocusGained for Full {
    fn on_application_focus_gained(&mut self, _cx: &mut ScriptCtx) {
        self.fired |= 1 << 9;
    }
}
impl OnApplicationFocusLost for Full {
    fn on_application_focus_lost(&mut self, _cx: &mut ScriptCtx) {
        self.fired |= 1 << 10;
    }
}

/// A partial script: only `Update` + `OnDestroy`, with an authored
/// `execution_order` the manifest must carry.
#[script(execution_order(-3))]
#[derive(Default, Clone)]
struct Mover {
    ticks: u32,
    destroyed: bool,
}

impl Update for Mover {
    fn update(&mut self, _cx: &mut ScriptCtx) {
        self.ticks += 1;
    }
}
impl OnDestroy for Mover {
    fn on_destroy(&mut self, _cx: &mut ScriptCtx) {
        self.destroyed = true;
    }
}

/// A zero-callback authored-data holder, with `#[field]` members that must be
/// accepted and stripped - including a reference field, to prove the derive
/// stamps reference kinds into the manifest.
#[script]
#[derive(Default, Clone)]
struct Holder {
    #[field]
    label: u32,
    #[field]
    name: String,
    #[field]
    target: NodeRef,
    // A plain (non-authored) member must be preserved untouched alongside the
    // `#[field]` ones.
    _internal: bool,
}

/// A zero-callback holder of `Vec<T>` `#[field]`s, one per element flavour the
/// collection rule admits: a fixed-width scalar, a heap-owning `String`, an
/// array-shaped glam vector, and a reference. Every one of these must be
/// accepted by the derive and stamped into the manifest as its *element* kind
/// plus the list flag.
#[script]
#[derive(Default, Clone)]
struct Collector {
    #[field]
    weights: Vec<f32>,
    #[field]
    tags: Vec<String>,
    #[field]
    waypoints: Vec<Vec3>,
    #[field]
    targets: Vec<NodeRef>,
    // A scalar alongside the lists, so the manifest has to keep the two apart.
    #[field]
    label: String,
}

/// The resource and event types the access-declaring scripts below name. The
/// derive bakes a layout claim per resource/event access entry, so those axes'
/// names must be real in-scope types (the component axes stay name-only:
/// `Position` and friends below have no type here).
struct Time {
    _elapsed: f64,
}
struct Score {
    _points: u64,
}
struct Bumped {
    _by: u32,
}
struct Scored {
    _amount: u32,
}

/// Declares access on every axis (and no callbacks).
#[script(access(
    read(Position, Velocity),
    write(Health),
    resource_read(Time),
    resource_write(Score),
    event_read(Bumped, Scored)
))]
#[derive(Default, Clone)]
struct Accessor {
    _hp: f32,
}

/// Declares only an event read - the axis on its own has to be enough to make a
/// script declared rather than exclusive.
#[script(access(event_read(Bumped)))]
#[derive(Default, Clone)]
struct Listener {
    _seen: u32,
}

static DROP_COUNT: AtomicUsize = AtomicUsize::new(0);

/// Bumps a global counter when dropped, so the construct/drop thunks can be
/// observed. `Clone` is required because its owner `Spy` is a `#[script]` (and
/// so must be `Clone`); cloning a spy makes an independent spy that drops once.
#[derive(Default, Clone)]
struct DropSpy;

impl Drop for DropSpy {
    fn drop(&mut self) {
        DROP_COUNT.fetch_add(1, Ordering::SeqCst);
    }
}

/// A zero-callback script whose sole field is a drop spy.
#[script]
#[derive(Default, Clone)]
struct Spy {
    _spy: DropSpy,
}

// Emit the `_acacia_scripts` symbol once, in the crate root.
export_scripts!();

// --- Harness ---------------------------------------------------------------

/// The number of `#[script]` types in this test binary - the ones declared
/// above plus the two name-shadowing scripts in [`shadowing`]. Registration is
/// per-binary, so every module's scripts land in the one manifest.
const SCRIPT_COUNT: usize = 9;

fn crate_name() -> &'static str {
    env!("CARGO_CRATE_NAME")
}

/// The derived `<crate>::<Type>` name for a type in this test crate.
fn derived(ty: &str) -> String {
    format!("{}::{}", crate_name(), ty)
}

fn id_of(name: &str) -> acacia_script_rs::ScriptTypeId {
    ScriptName::parse(name).expect("valid name").type_id()
}

/// Build a registry from the manifest the emitted ABI symbol returns.
fn load() -> NativeScriptRegistry {
    let mut registry = NativeScriptRegistry::new();
    // SAFETY: `_acacia_scripts` returns a pointer to a `'static` manifest
    // manifest emitted by `export_scripts!`; the pointer is non-null and valid.
    let manifest = unsafe { &*_acacia_scripts() };
    // SAFETY: the manifest and every pointer it carries are valid `'static`
    // plugin data produced by the macro machinery, which enforces
    // Send + Sync + 'static and emits exact layout and lifecycle glue for each
    // script type. The fixture remains loaded while the registry is used.
    unsafe { registry.register_manifest(manifest, None) }
        .expect("macro-produced manifest must register cleanly");
    registry
}

fn ctx() -> ScriptCtx {
    // These thunk-dispatch tests never touch the world; back the context with
    // leaked storage so the raw pointers it holds stay valid for the test. The
    // capability is minted from a shared reference, which is the provenance the
    // context derives its instance pointer from.
    let world: &'static World = Box::leak(Box::new(World::new()));
    let seams: &'static ScriptSeams = Box::leak(Box::new(ScriptSeams::default()));
    ScriptCtx::new(
        Entity::new(7, 1),
        0.016,
        0.02,
        1.0,
        WorldAccess::from_shared(world),
        seams,
    )
}

// --- Tests -----------------------------------------------------------------

#[test]
fn manifest_registers_every_script() {
    let registry = load();
    assert_eq!(registry.len(), SCRIPT_COUNT);
    for ty in [
        "Full",
        "Mover",
        "Holder",
        "Collector",
        "Accessor",
        "Listener",
        "Spy",
        "Probe",
        "UpdateSlot",
    ] {
        assert!(
            registry.contains(id_of(&derived(ty))),
            "{ty} should be registered under its derived name"
        );
    }
}

#[test]
fn names_are_derived_from_crate_and_ident() {
    let registry = load();
    let full = registry.get(id_of(&derived("Full"))).unwrap();
    assert_eq!(full.name().as_str(), derived("Full"));
}

#[test]
fn masks_match_implemented_callbacks() {
    let registry = load();

    let full = registry.get(id_of(&derived("Full"))).unwrap();
    assert_eq!(
        full.callback_mask(),
        combine(Callback::ALL.iter().map(|cb| cb.mask_bit())),
        "Full implements every callback"
    );

    let mover = registry.get(id_of(&derived("Mover"))).unwrap();
    assert_eq!(
        mover.callback_mask(),
        combine([Callback::Update.mask_bit(), Callback::OnDestroy.mask_bit()]),
    );
    // Slots agree with the mask: present exactly where implemented.
    assert!(mover.callback(Callback::Update).is_some());
    assert!(mover.callback(Callback::OnDestroy).is_some());
    assert!(mover.callback(Callback::Awake).is_none());
    assert!(mover.callback(Callback::Start).is_none());
}

#[test]
fn zero_callback_script_is_legal() {
    let registry = load();
    let holder = registry.get(id_of(&derived("Holder"))).unwrap();
    assert_eq!(holder.callback_mask(), combine([]));
    for cb in Callback::ALL {
        assert!(holder.callback(cb).is_none());
    }
    // A holder declares no access, so it is an exclusive script.
    assert!(holder.is_exclusive());
}

#[test]
fn each_callback_thunk_dispatches_to_its_own_method() {
    let registry = load();
    let full = registry.get(id_of(&derived("Full"))).unwrap();
    let mut cx = ctx();

    for (i, cb) in Callback::ALL.iter().enumerate() {
        let mut inst = Full::default();
        let thunk = full.callback(*cb).expect("Full implements all callbacks");
        // SAFETY: `inst` is a live `Full`; `cx` is a live `ScriptCtx`.
        unsafe { thunk((&mut inst as *mut Full).cast(), &mut cx as *mut ScriptCtx) };
        assert_eq!(inst.fired, 1u32 << i, "{cb:?} thunk hit the wrong method");
    }
}

#[test]
fn update_thunk_has_the_expected_side_effect() {
    let registry = load();
    let mover = registry.get(id_of(&derived("Mover"))).unwrap();
    let mut inst = Mover::default();
    let mut cx = ctx();

    let update = mover.callback(Callback::Update).unwrap();
    // SAFETY: live instance and ctx.
    unsafe {
        update((&mut inst as *mut Mover).cast(), &mut cx as *mut ScriptCtx);
        update((&mut inst as *mut Mover).cast(), &mut cx as *mut ScriptCtx);
    }
    assert_eq!(inst.ticks, 2);
    assert!(!inst.destroyed);
}

#[test]
fn construct_and_drop_thunks_round_trip() {
    let registry = load();
    let spy = registry.get(id_of(&derived("Spy"))).unwrap();
    let layout = Layout::from_size_align(spy.size(), spy.align()).unwrap();
    assert_eq!(spy.size(), std::mem::size_of::<Spy>());
    assert_eq!(spy.align(), std::mem::align_of::<Spy>());

    DROP_COUNT.store(0, Ordering::SeqCst);
    // SAFETY: `buf` is allocated with the script's own size/align; the construct
    // thunk initializes it, the drop thunk tears it down, then it is freed.
    unsafe {
        let buf = alloc(layout);
        assert!(!buf.is_null());
        (spy.construct())(buf.cast());
        assert_eq!(
            DROP_COUNT.load(Ordering::SeqCst),
            0,
            "not dropped after construct"
        );
        (spy.drop_in_place())(buf.cast());
        assert_eq!(DROP_COUNT.load(Ordering::SeqCst), 1, "dropped exactly once");
        dealloc(buf, layout);
    }
}

#[test]
fn declared_access_lists_round_trip() {
    let registry = load();
    let accessor = registry.get(id_of(&derived("Accessor"))).unwrap();
    assert_eq!(accessor.component_reads(), ["Position", "Velocity"]);
    assert_eq!(accessor.component_writes(), ["Health"]);
    assert_eq!(accessor.resource_reads(), ["Time"]);
    assert_eq!(accessor.resource_writes(), ["Score"]);
    assert_eq!(accessor.event_reads(), ["Bumped", "Scored"]);
    assert!(!accessor.is_exclusive());
}

/// An event read alone is a declaration, so it alone makes a script declared -
/// the derive must carry the axis into the record for the host to see it.
#[test]
fn an_event_read_alone_makes_a_script_declared() {
    let registry = load();
    let listener = registry.get(id_of(&derived("Listener"))).unwrap();
    assert_eq!(listener.event_reads(), ["Bumped"]);
    assert!(listener.component_reads().is_empty());
    assert!(listener.resource_reads().is_empty());
    assert!(!listener.is_exclusive());
}

#[test]
fn execution_order_rides_the_manifest() {
    let registry = load();
    let mover = registry.get(id_of(&derived("Mover"))).unwrap();
    assert_eq!(mover.execution_order(), -3);
    // Unannotated scripts default to 0.
    let full = registry.get(id_of(&derived("Full"))).unwrap();
    assert_eq!(full.execution_order(), 0);
}

#[test]
fn resource_and_event_access_bakes_layout_claims() {
    let registry = load();
    let accessor = registry.get(id_of(&derived("Accessor"))).unwrap();
    let claims: Vec<(&str, AccessAxis, usize, usize)> = accessor
        .layout_claims()
        .iter()
        .map(|c| (c.name.as_str(), c.axis, c.size, c.align))
        .collect();
    // One claim per resource/event entry, carrying this compilation graph's
    // layout for the named type; the component axes carry none (a component
    // name may be a sibling script's name, which is not a resolvable path).
    assert_eq!(
        claims,
        [
            (
                "Time",
                AccessAxis::ResourceRead,
                size_of::<Time>(),
                align_of::<Time>()
            ),
            (
                "Score",
                AccessAxis::ResourceWrite,
                size_of::<Score>(),
                align_of::<Score>()
            ),
            (
                "Bumped",
                AccessAxis::EventRead,
                size_of::<Bumped>(),
                align_of::<Bumped>()
            ),
            (
                "Scored",
                AccessAxis::EventRead,
                size_of::<Scored>(),
                align_of::<Scored>()
            ),
        ]
    );

    // A claim-less script's table is empty, not absent-with-garbage.
    let full = registry.get(id_of(&derived("Full"))).unwrap();
    assert!(full.layout_claims().is_empty());
}
