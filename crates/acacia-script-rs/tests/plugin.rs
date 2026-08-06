//! End-to-end integration test for the `#[script]` / `export_scripts!` macros.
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

use acacia_ecs::{Entity, World};
use acacia_script_rs::{
    combine, export_scripts, script, AccessAxis, Awake, Callback, FieldKind, FixedUpdate,
    LateUpdate, NativeScriptRegistry, NodeRef, OnDestroy, OnDisable, OnEnable, ScriptCtx,
    ScriptName, ScriptSeams, Start, Update,
};
use acacia_scripting_core::glam::Vec3;
use acacia_scripting_core::{encode_fields, AuthoredValue};

// --- The plugin: a spread of scripts exercising every macro responsibility. ---

/// Opts into all eight lifecycle callbacks; each records a distinct bit so a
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

/// The number of `#[script]` types declared above.
const SCRIPT_COUNT: usize = 7;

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
    // plugin data produced by the macro machinery.
    unsafe { registry.register_manifest(manifest, None) }
        .expect("macro-produced manifest must register cleanly");
    registry
}

fn ctx() -> ScriptCtx {
    // These thunk-dispatch tests never touch the world; back the context with
    // leaked storage so the raw pointers it holds stay valid for the test.
    let world: &'static mut World = Box::leak(Box::new(World::new()));
    let seams: &'static ScriptSeams = Box::leak(Box::new(ScriptSeams::default()));
    ScriptCtx::new(Entity::new(7, 1), 0.016, 0.02, 1.0, world, seams)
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
fn deserialize_thunk_applies_authored_fields() {
    let registry = load();

    // A no-`#[field]` script: an empty payload is OK and changes nothing.
    let mover = registry.get(id_of(&derived("Mover"))).unwrap();
    let mut mv = Mover::default();
    let empty = encode_fields(&[]);
    // SAFETY: live instance; `empty` is a canonical empty field-TLV payload and
    // is valid for its length.
    let status = unsafe {
        (mover.deserialize())((&mut mv as *mut Mover).cast(), empty.as_ptr(), empty.len())
    };
    assert!(status.is_ok());
    assert_eq!(mv.ticks, 0);

    // A script with `#[field]`s: the authored values are read onto the instance,
    // and the non-`#[field]` member is left at its Default. The runtime feeds the
    // thunk the TLV wire bytes the pack/staging path produces, not TOML text, so
    // the payload is authored as TLV here too.
    let holder = registry.get(id_of(&derived("Holder"))).unwrap();
    let payload = encode_fields(&[
        ("label".to_string(), AuthoredValue::Integer(7)),
        ("name".to_string(), AuthoredValue::Str("knob".to_string())),
    ]);
    let mut h = Holder::default();
    // SAFETY: live instance; `payload` is valid for its length.
    let status = unsafe {
        (holder.deserialize())(
            (&mut h as *mut Holder).cast(),
            payload.as_ptr(),
            payload.len(),
        )
    };
    assert!(status.is_ok());
    assert_eq!(h.label, 7);
    assert_eq!(h.name, "knob");
    assert!(h.target.is_unset(), "an unauthored reference stays unset");
    assert!(!h._internal, "a non-#[field] member stays Default");

    // A wrong-typed authored value (a string where `label: u32` is expected) is a
    // hard field-type mismatch, even though the TLV itself decodes cleanly.
    let bad = encode_fields(&[(
        "label".to_string(),
        AuthoredValue::Str("not a number".to_string()),
    )]);
    let mut h2 = Holder::default();
    // SAFETY: live instance; `bad` is valid for its length.
    let status =
        unsafe { (holder.deserialize())((&mut h2 as *mut Holder).cast(), bad.as_ptr(), bad.len()) };
    assert_eq!(
        status,
        acacia_script_rs::DeserializeStatus::FIELD_TYPE_MISMATCH
    );
}

#[test]
fn the_derive_emits_runtime_field_metadata() {
    let registry = load();
    let holder = registry.get(id_of(&derived("Holder"))).unwrap();

    // Field metadata is emitted in declaration order, each with the right kind -
    // including the reference field's `NodeRef` kind. The non-`#[field]` member
    // (`_internal`) is absent.
    let fields = holder.fields();
    let named: Vec<(&str, FieldKind, bool)> = fields
        .iter()
        .map(|f| (f.name.as_str(), f.kind, f.list))
        .collect();
    assert_eq!(
        named,
        [
            ("label", FieldKind::U32, false),
            ("name", FieldKind::String, false),
            ("target", FieldKind::NodeRef, false),
        ]
    );

    // A field-less script emits no field metadata. Missing authored values stay
    // absent so construction applies the script's real `Default` at runtime.
    let mover = registry.get(id_of(&derived("Mover"))).unwrap();
    assert!(mover.fields().is_empty());
}

#[test]
fn the_derive_stamps_list_fields_as_element_kind_plus_arity() {
    let registry = load();
    let collector = registry.get(id_of(&derived("Collector"))).unwrap();

    // Each `Vec<T>` carries `T`'s kind and the list flag; the scalar alongside
    // them carries the same kind with the flag clear, which is the whole point
    // of keeping element type and arity on separate axes.
    let named: Vec<(&str, FieldKind, bool)> = collector
        .fields()
        .iter()
        .map(|f| (f.name.as_str(), f.kind, f.list))
        .collect();
    assert_eq!(
        named,
        [
            ("weights", FieldKind::F32, true),
            ("tags", FieldKind::String, true),
            ("waypoints", FieldKind::Vec3, true),
            ("targets", FieldKind::NodeRef, true),
            ("label", FieldKind::String, false),
        ]
    );
}

#[test]
fn the_derive_deserializes_authored_lists() {
    let registry = load();
    let collector = registry.get(id_of(&derived("Collector"))).unwrap();

    let id = "0f7a1d64-5f0e-4c1f-9a3b-2b7c9f1d4e55";
    let payload = encode_fields(&[
        (
            "weights".to_string(),
            AuthoredValue::Array(vec![AuthoredValue::Float(1.5), AuthoredValue::Integer(2)]),
        ),
        (
            "tags".to_string(),
            AuthoredValue::Array(vec![
                AuthoredValue::Str("alpha".to_string()),
                AuthoredValue::Str("beta".to_string()),
            ]),
        ),
        (
            "waypoints".to_string(),
            AuthoredValue::Array(vec![AuthoredValue::Array(vec![
                AuthoredValue::Float(1.0),
                AuthoredValue::Float(2.0),
                AuthoredValue::Float(3.0),
            ])]),
        ),
        (
            "targets".to_string(),
            AuthoredValue::Array(vec![AuthoredValue::Str(id.to_string())]),
        ),
    ]);
    let mut c = Collector::default();
    // SAFETY: live instance; `payload` is valid for its length.
    let status = unsafe {
        (collector.deserialize())(
            (&mut c as *mut Collector).cast(),
            payload.as_ptr(),
            payload.len(),
        )
    };
    assert!(status.is_ok());
    assert_eq!(c.weights, [1.5, 2.0]);
    assert_eq!(c.tags, ["alpha", "beta"]);
    assert_eq!(c.waypoints, [Vec3::new(1.0, 2.0, 3.0)]);
    assert_eq!(c.targets.len(), 1);
    assert_eq!(c.targets[0].uuid().to_string(), id);
    // The scalar alongside the lists was not authored, so it stays at Default.
    assert!(c.label.is_empty());

    // An authored empty array is a value in its own right, and a bad element is
    // a hard mismatch reported against its index.
    let empty = encode_fields(&[("tags".to_string(), AuthoredValue::Array(Vec::new()))]);
    let mut c2 = Collector::default();
    // SAFETY: live instance; `empty` is valid for its length.
    let status = unsafe {
        (collector.deserialize())(
            (&mut c2 as *mut Collector).cast(),
            empty.as_ptr(),
            empty.len(),
        )
    };
    assert!(status.is_ok());
    assert!(c2.tags.is_empty());

    let bad = encode_fields(&[(
        "weights".to_string(),
        AuthoredValue::Array(vec![
            AuthoredValue::Float(1.0),
            AuthoredValue::Str("nope".to_string()),
        ]),
    )]);
    let mut c3 = Collector::default();
    // SAFETY: live instance; `bad` is valid for its length.
    let status = unsafe {
        (collector.deserialize())((&mut c3 as *mut Collector).cast(), bad.as_ptr(), bad.len())
    };
    assert_eq!(
        status,
        acacia_script_rs::DeserializeStatus::FIELD_TYPE_MISMATCH
    );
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
fn the_derive_bakes_default_values_into_the_manifest() {
    let registry = load();

    // Scalar and reference fields: the `Default` values, rendered through the
    // same encoding authored values use (a nil reference renders as "").
    let holder = registry.get(id_of(&derived("Holder"))).unwrap();
    let defaults: Vec<(&str, Option<&AuthoredValue>)> = holder
        .fields()
        .iter()
        .map(|f| (f.name.as_str(), f.default.as_ref()))
        .collect();
    assert_eq!(
        defaults,
        [
            ("label", Some(&AuthoredValue::Integer(0))),
            ("name", Some(&AuthoredValue::Str(String::new()))),
            ("target", Some(&AuthoredValue::Str(String::new()))),
        ]
    );

    // List fields default to empty arrays - a value in its own right, distinct
    // from an absent default.
    let collector = registry.get(id_of(&derived("Collector"))).unwrap();
    for field in collector.fields() {
        let expected = if field.list {
            AuthoredValue::Array(Vec::new())
        } else {
            AuthoredValue::Str(String::new())
        };
        assert_eq!(
            field.default.as_ref(),
            Some(&expected),
            "unexpected default for `{}`",
            field.name
        );
    }

    // A field-less script ships no defaults blob at all.
    let mover = registry.get(id_of(&derived("Mover"))).unwrap();
    assert!(mover.fields().is_empty());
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
