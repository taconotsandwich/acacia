//! End-to-end integration test for the `#[script]` / `export_scripts!` macros.
//!
//! A realistic "plugin" of several scripts is declared with `#[script]`, the
//! `_acacia_scripts_v1` symbol is emitted with `export_scripts!()`, and the
//! manifest that symbol returns is round-tripped through the real host-side
//! [`NativeScriptRegistry`]. Everything the macros are responsible for is
//! asserted against: derived names, migration rename, callback masks matching
//! the implemented traits, automatic (linkme) registration, the construct/drop
//! thunks, per-callback dispatch, declared-access lists, and zero-callback
//! scripts.

use std::alloc::{alloc, dealloc, Layout};
use std::sync::atomic::{AtomicUsize, Ordering};

use acacia_ecs::{Entity, World};
use acacia_scripting_core::{encode_fields, AuthoredValue};
use acacia_script_rs::{
    combine, export_scripts, script, Awake, Callback, ComponentIds, FieldKind, FixedUpdate,
    LateUpdate, NativeScriptRegistry, NodeRef, OnDestroy, OnDisable, OnEnable, ScriptCtx,
    ScriptName, Start, Update,
};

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

/// A partial script: only `Update` + `OnDestroy`.
#[script]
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

/// A migration rename: the derived name is *replaced* by `legacy::Widget`.
#[script(rename = "legacy::Widget")]
#[derive(Default, Clone)]
struct Renamed {
    _value: i32,
}

/// Declares access on all four axes (and no callbacks).
#[script(access(
    read(Position, Velocity),
    write(Health),
    resource_read(Time),
    resource_write(Score)
))]
#[derive(Default, Clone)]
struct Accessor {
    _hp: f32,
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

// Emit the `_acacia_scripts_v1` symbol once, in the crate root.
export_scripts!();

// --- Harness ---------------------------------------------------------------

/// The number of `#[script]` types declared above.
const SCRIPT_COUNT: usize = 6;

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
    // SAFETY: `_acacia_scripts_v1` returns a pointer to a `'static`, ABI-`v1`
    // manifest emitted by `export_scripts!`; the pointer is non-null and valid.
    let manifest = unsafe { &*_acacia_scripts_v1() };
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
    let ids: &'static ComponentIds = Box::leak(Box::new(ComponentIds::new()));
    ScriptCtx::new(Entity::new(7, 1), 0.016, 0.02, 1.0, world, ids)
}

// --- Tests -----------------------------------------------------------------

#[test]
fn manifest_registers_every_script() {
    let registry = load();
    assert_eq!(registry.len(), SCRIPT_COUNT);
    for ty in ["Full", "Mover", "Holder", "Accessor", "Spy"] {
        assert!(
            registry.contains(id_of(&derived(ty))),
            "{ty} should be registered under its derived name"
        );
    }
    // The renamed script registers under its replacement name, not the derived.
    assert!(registry.contains(id_of("legacy::Widget")));
    assert!(!registry.contains(id_of(&derived("Renamed"))));
}

#[test]
fn names_are_derived_from_crate_and_ident() {
    let registry = load();
    let full = registry.get(id_of(&derived("Full"))).unwrap();
    assert_eq!(full.name().as_str(), derived("Full"));

    let widget = registry.get(id_of("legacy::Widget")).unwrap();
    assert_eq!(widget.name().as_str(), "legacy::Widget");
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
    // SAFETY: live instance; an empty (null, len 0) payload.
    let status =
        unsafe { (mover.deserialize())((&mut mv as *mut Mover).cast(), std::ptr::null(), 0) };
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
fn the_derive_emits_field_metadata_and_honest_defaults() {
    let registry = load();
    let holder = registry.get(id_of(&derived("Holder"))).unwrap();

    // Field metadata is emitted in declaration order, each with the right kind -
    // including the reference field's `NodeRef` kind. The non-`#[field]` member
    // (`_internal`) is absent.
    let fields = holder.fields();
    let named: Vec<(&str, FieldKind)> = fields.iter().map(|f| (f.name.as_str(), f.kind)).collect();
    assert_eq!(
        named,
        [
            ("label", FieldKind::U32),
            ("name", FieldKind::String),
            ("target", FieldKind::NodeRef),
        ]
    );

    // The default-field payload is the TOML of a `Default` instance's fields, so
    // the editor seeds each field's honest default: `label = 0`, `name = ""`,
    // and the unset reference as the empty string.
    let defaults = holder.default_fields_toml();
    let table: toml::Table = defaults.parse().expect("default payload is valid TOML");
    assert_eq!(table["label"].as_integer(), Some(0));
    assert_eq!(table["name"].as_str(), Some(""));
    assert_eq!(table["target"].as_str(), Some(""));

    // A field-less script emits no field metadata and an empty default payload.
    let mover = registry.get(id_of(&derived("Mover"))).unwrap();
    assert!(mover.fields().is_empty());
    assert_eq!(mover.default_fields_toml(), "");
}

#[test]
fn declared_access_lists_round_trip() {
    let registry = load();
    let accessor = registry.get(id_of(&derived("Accessor"))).unwrap();
    assert_eq!(accessor.component_reads(), ["Position", "Velocity"]);
    assert_eq!(accessor.component_writes(), ["Health"]);
    assert_eq!(accessor.resource_reads(), ["Time"]);
    assert_eq!(accessor.resource_writes(), ["Score"]);
    assert!(!accessor.is_exclusive());
}
