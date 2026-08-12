//! End-to-end tests for the native attach router, driven against a real
//! `acacia-ecs` `World`.
//!
//! Each test hand-builds a manifest whose records carry the crate's *real*
//! production thunks (construct / drop / clone, the derive's
//! `field_deserialize_thunk`, and callback slots resolved by the same autoref
//! probes the `#[script]` derive uses), registers them through the host
//! registry, registers the script columns and the `PendingScriptFields` column
//! into a live world, stages authored fields on entities, and then runs
//! [`attach_pending_native_scripts`] - so the whole path (scan -> construct ->
//! deserialize -> insert -> consume -> callbacks) is exercised for real.

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Arc, Mutex};

use super::*;
use crate::__private::{AuthoredFieldError, AuthoredScriptFields, DeserializeFields, FieldValue};
use crate::abi::{ScriptManifest, ScriptRecord, SCRIPT_ABI_REVISION};
use crate::callbacks::{Awake, OnDestroy, OnDisable, OnEnable, Update};
use crate::ctx::ScriptCtx;
use crate::storage::register_script_components;
use crate::teardown::install_native_script_teardown_observer;
use acacia_ecs::world::ComponentHook;
use acacia_scripting_core::script_commands::{
    self, apply_core_commands, CoreCommand, DeferredCommandScope,
};

// ---- Harness ---------------------------------------------------------------

/// Build a [`ScriptRecord`] for a *concrete* script type, carrying the real
/// derive-side deserialize thunk plus the callback slots resolved by the same
/// autoref-specialization probes the `#[script]` derive emits.
///
/// This is deliberately a macro, not a generic `fn record<T>()`: the probe only
/// resolves a callback trait at a *concrete* type. Inside a generic function the
/// bound `T: Awake` is unknown, so every probe would fall back to `None` and no
/// callback would ever fire - exactly the trap the derive sidesteps by emitting
/// the probes at the monomorphized type.
macro_rules! record {
    ($ty:ty, $name:expr) => {{
        // The glob brings both the gated `…Slot` impls (on `Probe<T>`) and the
        // unconditional `…SlotFallback` impls (on `&Probe<T>`) into scope so
        // method resolution can pick between them, plus `make_record` /
        // `field_deserialize_thunk` / `EMPTY_ACCESS`.
        use crate::__private::*;
        let slots: [crate::abi::OptCallbackThunk; 8] = [
            (&Probe::<$ty>(::core::marker::PhantomData)).awake_slot(),
            (&Probe::<$ty>(::core::marker::PhantomData)).on_enable_slot(),
            (&Probe::<$ty>(::core::marker::PhantomData)).start_slot(),
            (&Probe::<$ty>(::core::marker::PhantomData)).update_slot(),
            (&Probe::<$ty>(::core::marker::PhantomData)).fixed_update_slot(),
            (&Probe::<$ty>(::core::marker::PhantomData)).late_update_slot(),
            (&Probe::<$ty>(::core::marker::PhantomData)).on_disable_slot(),
            (&Probe::<$ty>(::core::marker::PhantomData)).on_destroy_slot(),
        ];
        make_record::<$ty>(
            $name,
            field_deserialize_thunk::<$ty>,
            slots,
            [EMPTY_ACCESS; 5],
            EMPTY_FIELDS,
        )
    }};
}

/// Register `records` through the host registry (no cross-language seam).
fn registry_of(records: &[ScriptRecord]) -> NativeScriptRegistry {
    let manifest = ScriptManifest {
        abi_revision: SCRIPT_ABI_REVISION,
        record_count: records.len(),
        records: records.as_ptr(),
    };
    let mut registry = NativeScriptRegistry::new();
    // SAFETY: `records` outlives the call; every thunk and name pointer is valid.
    unsafe { registry.register_manifest(&manifest, None) }.expect("manifest must register");
    registry
}

/// A live world with `registry`'s script columns registered (unless
/// `register_columns` is false, to exercise the missing-column path) and the
/// `PendingScriptFields` column registered. Returns the world and the pending
/// column id (for reading back what the router consumed).
fn world_for(
    registry: &mut NativeScriptRegistry,
    register_columns: bool,
) -> (World, ComponentTypeId) {
    let mut world = World::new();
    if register_columns {
        register_script_components(&mut world, registry).expect("columns register");
    }
    let pending_id = PendingScriptFields::register(&mut world);
    (world, pending_id)
}

/// Stage authored script fields on `entity`: each `(name, blob, enabled)` becomes
/// one authored entry in the entity's `PendingScriptFields`.
fn stage(world: &mut World, entity: Entity, scripts: &[(&str, &[u8], bool)]) {
    let mut pending = PendingScriptFields::default();
    for (name, blob, enabled) in scripts {
        let bytes = crate::test_support::authored_fields_blob(blob);
        pending.insert_authored_fields_with_enabled((*name).to_string(), bytes, *enabled);
    }
    world.add_component(entity, pending);
}

/// The names still pending on `entity` after a pass (empty if the component or
/// entity is gone). Order-independent membership is what the tests assert on.
fn pending_names(world: &World, entity: Entity, pending_id: ComponentTypeId) -> Vec<String> {
    let Some(ptr) = world.get_component_ptr_by_id(entity, pending_id) else {
        return Vec::new();
    };
    // SAFETY: `pending_id`'s column stores `PendingScriptFields`; `ptr` is live.
    let pending = unsafe { &*ptr.cast::<PendingScriptFields>() };
    pending.scripts.keys().cloned().collect()
}

/// Read the attached instance of `T` from `entity`'s script column `cid`.
///
/// # Safety
///
/// `cid` must be `T`'s script column and `entity` must carry it.
unsafe fn script<T>(world: &World, entity: Entity, cid: ComponentTypeId) -> &T {
    let ptr = world
        .get_component_ptr_by_id(entity, cid)
        .expect("attached instance present");
    // SAFETY: `cid`'s column stores `T`; `ptr` addresses a live instance.
    unsafe { &*ptr.cast::<T>() }
}

// ---- Fixture 1: a field-carrying, Awake+OnEnable script --------------------

static SENSOR_LOG: Mutex<Vec<(char, f32)>> = Mutex::new(Vec::new());

/// A script with two authored `#[field]`s (`speed`, `tag`) and one transient
/// member (`boot`, not a `#[field]`). Its `Awake`/`OnEnable` log the callback and
/// the *current* `speed`, so the test can prove callbacks run after deserialize.
#[derive(Default, Clone)]
struct Sensor {
    speed: f32,
    tag: String,
    boot: u32,
}

impl DeserializeFields for Sensor {
    fn acacia_deserialize_fields(
        &mut self,
        fields: &AuthoredScriptFields,
    ) -> Result<(), AuthoredFieldError> {
        if let Some(v) = <f32 as FieldValue>::read_authored(fields, "speed")? {
            self.speed = v;
        }
        if let Some(v) = <String as FieldValue>::read_authored(fields, "tag")? {
            self.tag = v;
        }
        Ok(())
    }
}

impl Awake for Sensor {
    fn awake(&mut self, _cx: &mut ScriptCtx) {
        SENSOR_LOG.lock().unwrap().push(('A', self.speed));
    }
}

impl OnEnable for Sensor {
    fn on_enable(&mut self, _cx: &mut ScriptCtx) {
        SENSOR_LOG.lock().unwrap().push(('E', self.speed));
    }
}

#[test]
fn native_attach_initializes_fields_consumes_name_and_fires_awake_then_on_enable() {
    SENSOR_LOG.lock().unwrap().clear();

    let records = [record!(Sensor, "test_game::Sensor")];
    let mut registry = registry_of(&records);
    let (mut world, pending_id) = world_for(&mut registry, true);
    let cid = registry
        .get(ScriptTypeId::from_name("test_game::Sensor"))
        .unwrap()
        .component_type_id()
        .unwrap();

    let entity = world.spawn();
    stage(
        &mut world,
        entity,
        &[("test_game::Sensor", b"speed = 7.5\ntag = \"hi\"\n", true)],
    );

    let report = attach_pending_native_scripts(&mut world, &registry);

    assert_eq!(report.attached, 1);
    assert!(report.failures.is_empty(), "{:?}", report.failures);

    // The authored fields landed; the transient member kept its Default.
    // SAFETY: `cid` is Sensor's column and `entity` carries it.
    let sensor = unsafe { script::<Sensor>(&world, entity, cid) };
    assert_eq!(sensor.speed, 7.5);
    assert_eq!(sensor.tag, "hi");
    assert_eq!(sensor.boot, 0, "a non-#[field] member stays Default");

    // Single-owner: the name is consumed from the pending map.
    assert!(
        pending_names(&world, entity, pending_id).is_empty(),
        "the attached name must be consumed"
    );

    // Awake then OnEnable, in that order, and both saw the *authored* speed -
    // proof the callbacks run after full deserialization.
    let log = SENSOR_LOG.lock().unwrap();
    assert_eq!(*log, vec![('A', 7.5), ('E', 7.5)]);
}

// ---- Fixture 2: passthrough of unknown / C# names --------------------------

#[test]
fn unknown_and_csharp_names_are_left_untouched() {
    // A callback-free native script (its own type, so this test shares no global
    // state with the Sensor/Gate logging tests running in parallel).
    let records = [record!(Counter, "test_game::Counter")];
    let mut registry = registry_of(&records);
    let (mut world, pending_id) = world_for(&mut registry, true);

    // Entity A: a native script the router owns.
    let native = world.spawn();
    stage(
        &mut world,
        native,
        &[("test_game::Counter", b"n = 1\n", true)],
    );

    // Entity B: a name not in the native registry (a C# script, say). The router
    // must not touch it.
    let foreign = world.spawn();
    stage(&mut world, foreign, &[("MyGame.Enemy", b"hp = 3\n", true)]);

    let report = attach_pending_native_scripts(&mut world, &registry);

    assert_eq!(report.attached, 1, "only the native script attaches");
    assert!(report.failures.is_empty());

    assert!(pending_names(&world, native, pending_id).is_empty());
    assert_eq!(
        pending_names(&world, foreign, pending_id),
        vec!["MyGame.Enemy".to_string()],
        "a non-native name is left pending for the managed pass"
    );
}

// ---- Fixture 3: attach-callback gating -------------------------------------

static GATE_LOG: Mutex<Vec<(Entity, char)>> = Mutex::new(Vec::new());

/// A script that logs `Awake` and `OnEnable` per entity, to observe the gating:
/// `Awake` fires whenever the script implements it; `OnEnable` additionally
/// requires the script authored-enabled *and* the entity active in the hierarchy.
#[derive(Default, Clone)]
struct Gate;

impl DeserializeFields for Gate {
    fn acacia_deserialize_fields(
        &mut self,
        _fields: &AuthoredScriptFields,
    ) -> Result<(), AuthoredFieldError> {
        Ok(())
    }
}

impl Awake for Gate {
    fn awake(&mut self, cx: &mut ScriptCtx) {
        GATE_LOG.lock().unwrap().push((cx.entity(), 'A'));
    }
}

impl OnEnable for Gate {
    fn on_enable(&mut self, cx: &mut ScriptCtx) {
        GATE_LOG.lock().unwrap().push((cx.entity(), 'E'));
    }
}

#[test]
fn on_enable_is_gated_by_enabled_and_active_but_awake_is_not() {
    GATE_LOG.lock().unwrap().clear();

    let records = [record!(Gate, "test_game::Gate")];
    let mut registry = registry_of(&records);
    let (mut world, _pending_id) = world_for(&mut registry, true);

    // Enabled and active: both callbacks fire.
    let live = world.spawn();
    stage(&mut world, live, &[("test_game::Gate", b"", true)]);

    // Authored disabled: Awake fires, OnEnable does not.
    let disabled = world.spawn();
    stage(&mut world, disabled, &[("test_game::Gate", b"", false)]);

    // Inactive in the hierarchy: Awake fires, OnEnable does not.
    let inactive = world.spawn();
    stage(&mut world, inactive, &[("test_game::Gate", b"", true)]);
    world.set_active(inactive, false);
    assert!(!world.is_active_in_hierarchy(inactive));

    let report = attach_pending_native_scripts(&mut world, &registry);
    assert_eq!(report.attached, 3, "all three attach regardless of gating");

    let events = |e: Entity| -> Vec<char> {
        GATE_LOG
            .lock()
            .unwrap()
            .iter()
            .filter(|(who, _)| *who == e)
            .map(|(_, ev)| *ev)
            .collect()
    };
    assert_eq!(
        events(live),
        vec!['A', 'E'],
        "enabled+active: Awake then OnEnable"
    );
    assert_eq!(events(disabled), vec!['A'], "authored-disabled: Awake only");
    assert_eq!(
        events(inactive),
        vec!['A'],
        "inactive-in-hierarchy: Awake only"
    );
}

// ---- Fixture 4: many scripts across many entities --------------------------

#[derive(Default, Clone)]
struct Counter {
    n: i32,
}

impl DeserializeFields for Counter {
    fn acacia_deserialize_fields(
        &mut self,
        fields: &AuthoredScriptFields,
    ) -> Result<(), AuthoredFieldError> {
        if let Some(v) = <i32 as FieldValue>::read_authored(fields, "n")? {
            self.n = v;
        }
        Ok(())
    }
}

#[derive(Default, Clone)]
struct Label {
    text: String,
}

impl DeserializeFields for Label {
    fn acacia_deserialize_fields(
        &mut self,
        fields: &AuthoredScriptFields,
    ) -> Result<(), AuthoredFieldError> {
        if let Some(v) = <String as FieldValue>::read_authored(fields, "text")? {
            self.text = v;
        }
        Ok(())
    }
}

#[test]
fn multiple_scripts_across_multiple_entities_all_attach() {
    let records = [
        record!(Counter, "test_game::Counter"),
        record!(Label, "test_game::Label"),
    ];
    let mut registry = registry_of(&records);
    let (mut world, pending_id) = world_for(&mut registry, true);

    let counter_cid = registry
        .get(ScriptTypeId::from_name("test_game::Counter"))
        .unwrap()
        .component_type_id()
        .unwrap();
    let label_cid = registry
        .get(ScriptTypeId::from_name("test_game::Label"))
        .unwrap()
        .component_type_id()
        .unwrap();

    // e0: both scripts. e1: just Counter. e2: just Label.
    let e0 = world.spawn();
    stage(
        &mut world,
        e0,
        &[
            ("test_game::Counter", b"n = 10\n", true),
            ("test_game::Label", b"text = \"zero\"\n", true),
        ],
    );
    let e1 = world.spawn();
    stage(&mut world, e1, &[("test_game::Counter", b"n = 11\n", true)]);
    let e2 = world.spawn();
    stage(
        &mut world,
        e2,
        &[("test_game::Label", b"text = \"two\"\n", true)],
    );

    let report = attach_pending_native_scripts(&mut world, &registry);
    assert_eq!(report.attached, 4);
    assert!(report.failures.is_empty());

    // SAFETY: each `cid` is the named script's column and each entity carries it.
    unsafe {
        assert_eq!(script::<Counter>(&world, e0, counter_cid).n, 10);
        assert_eq!(script::<Label>(&world, e0, label_cid).text, "zero");
        assert_eq!(script::<Counter>(&world, e1, counter_cid).n, 11);
        assert_eq!(script::<Label>(&world, e2, label_cid).text, "two");
    }

    // Every native name was consumed on every entity.
    for e in [e0, e1, e2] {
        assert!(
            pending_names(&world, e, pending_id).is_empty(),
            "{e:?} drained"
        );
    }
}

// ---- Fixture 5: missing column (mis-ordered boot) --------------------------

#[derive(Default, Clone)]
struct Orphan {
    _v: u32,
}

impl DeserializeFields for Orphan {
    fn acacia_deserialize_fields(
        &mut self,
        _fields: &AuthoredScriptFields,
    ) -> Result<(), AuthoredFieldError> {
        Ok(())
    }
}

impl Update for Orphan {
    fn update(&mut self, _cx: &mut ScriptCtx) {}
}

#[test]
fn missing_column_is_reported_and_leaves_name_pending() {
    let records = [record!(Orphan, "test_game::Orphan")];
    // Register the type but *not* its column: `component_type_id` stays `None`.
    let mut registry = registry_of(&records);
    let (mut world, pending_id) = world_for(&mut registry, false);

    let entity = world.spawn();
    stage(&mut world, entity, &[("test_game::Orphan", b"", true)]);

    let report = attach_pending_native_scripts(&mut world, &registry);

    assert_eq!(report.attached, 0);
    assert_eq!(report.failed(), 1);
    assert_eq!(report.failures[0].entity, entity);
    assert_eq!(report.failures[0].script, "test_game::Orphan");
    assert_eq!(
        report.failures[0].error,
        NativeAttachError::ColumnNotRegistered
    );

    // Left pending: a later pass (once the column exists) can still attach it.
    assert_eq!(
        pending_names(&world, entity, pending_id),
        vec!["test_game::Orphan".to_string()],
    );
}

// ---- Fixture 6: deserialize failure ----------------------------------------

#[test]
fn deserialize_failure_consumes_name_and_reports_error() {
    let records = [record!(Counter, "test_game::Counter")];
    let mut registry = registry_of(&records);
    let (mut world, pending_id) = world_for(&mut registry, true);
    let cid = registry
        .get(ScriptTypeId::from_name("test_game::Counter"))
        .unwrap()
        .component_type_id()
        .unwrap();

    let entity = world.spawn();
    // `n` is an i32 field; a string value is a hard type mismatch.
    stage(
        &mut world,
        entity,
        &[("test_game::Counter", b"n = \"nope\"\n", true)],
    );

    let report = attach_pending_native_scripts(&mut world, &registry);

    assert_eq!(report.attached, 0);
    assert_eq!(report.failed(), 1);
    assert_eq!(report.failures[0].entity, entity);
    assert_eq!(
        report.failures[0].error,
        NativeAttachError::Deserialize(DeserializeStatus::FIELD_TYPE_MISMATCH),
    );

    // Nothing was inserted, and the name is consumed anyway (single-owner: the
    // managed pass must never re-attempt a name a native script claimed).
    assert!(
        !world.has_component_by_id(entity, cid),
        "no instance inserted"
    );
    assert!(
        pending_names(&world, entity, pending_id).is_empty(),
        "the claimed name is consumed even on failure"
    );
}

// ---- Fixture 7: zero-field, zero-callback holder ---------------------------

#[derive(Default, Clone)]
struct Bare;

impl DeserializeFields for Bare {
    fn acacia_deserialize_fields(
        &mut self,
        _fields: &AuthoredScriptFields,
    ) -> Result<(), AuthoredFieldError> {
        Ok(())
    }
}

#[test]
fn zero_field_zero_callback_script_attaches_cleanly() {
    let records = [record!(Bare, "test_game::Bare")];
    let mut registry = registry_of(&records);
    let (mut world, pending_id) = world_for(&mut registry, true);
    let cid = registry
        .get(ScriptTypeId::from_name("test_game::Bare"))
        .unwrap()
        .component_type_id()
        .unwrap();

    let entity = world.spawn();
    stage(&mut world, entity, &[("test_game::Bare", b"", true)]);

    let report = attach_pending_native_scripts(&mut world, &registry);

    assert_eq!(report.attached, 1);
    assert!(report.failures.is_empty());
    assert!(
        world.has_component_by_id(entity, cid),
        "the holder is attached"
    );
    assert!(pending_names(&world, entity, pending_id).is_empty());
}

// ---- Fixture 8: no pending column at all -----------------------------------

#[test]
fn no_pending_column_yields_empty_report() {
    let records = [record!(Bare, "test_game::Bare")];
    let mut registry = registry_of(&records);

    // A world with the script column but *no* `PendingScriptFields` column: the
    // loader never staged anything, so the pass is a clean no-op.
    let mut world = World::new();
    register_script_components(&mut world, &mut registry).expect("columns register");

    let report = attach_pending_native_scripts(&mut world, &registry);
    assert!(report.is_empty(), "no pending column -> nothing to do");
}

// ---- Fixture 9: an Awake that disables its own instance --------------------

static RECLUSE_LOG: Mutex<Vec<char>> = Mutex::new(Vec::new());

/// Disables itself from `Awake`, the one window between the authored flag being
/// seeded and the attach-time `OnEnable` gate being read.
#[derive(Default, Clone)]
struct Recluse;

impl DeserializeFields for Recluse {
    fn acacia_deserialize_fields(
        &mut self,
        _fields: &AuthoredScriptFields,
    ) -> Result<(), AuthoredFieldError> {
        Ok(())
    }
}

impl Awake for Recluse {
    fn awake(&mut self, cx: &mut ScriptCtx) {
        RECLUSE_LOG.lock().unwrap().push('A');
        cx.set_script_enabled(false);
    }
}

impl OnEnable for Recluse {
    fn on_enable(&mut self, _cx: &mut ScriptCtx) {
        RECLUSE_LOG.lock().unwrap().push('E');
    }
}

#[test]
fn an_awake_that_disables_itself_suppresses_the_attach_on_enable() {
    RECLUSE_LOG.lock().unwrap().clear();

    let records = [record!(Recluse, "test_game::Recluse")];
    let mut registry = registry_of(&records);
    let (mut world, _pending_id) = world_for(&mut registry, true);
    let cid = registry
        .get(ScriptTypeId::from_name("test_game::Recluse"))
        .unwrap()
        .component_type_id()
        .unwrap();

    let entity = world.spawn();
    // Authored *enabled*: only the Awake-time toggle can gate the OnEnable.
    stage(&mut world, entity, &[("test_game::Recluse", b"", true)]);
    assert_eq!(
        attach_pending_native_scripts(&mut world, &registry).attached,
        1
    );

    assert_eq!(
        *RECLUSE_LOG.lock().unwrap(),
        vec!['A'],
        "the enabled bit is re-read after Awake, so OnEnable never fires"
    );
    let states = world
        .get_resource::<crate::lifecycle::NativeScriptStates>()
        .expect("attach seeded the lifecycle table");
    assert!(
        !states.is_enabled(entity, cid),
        "the Awake-time toggle survives seeding"
    );
    assert!(
        !states.is_lifecycle_active(entity, cid),
        "no unpaired OnDisable is owed at teardown"
    );
}

// ---- Fixture 10: structural commands stay deferred through attach ----------

static SELF_DESTRUCT_LOG: Mutex<Vec<char>> = Mutex::new(Vec::new());

#[derive(Default, Clone)]
struct SelfDestruct;

impl Drop for SelfDestruct {
    fn drop(&mut self) {
        SELF_DESTRUCT_LOG.lock().unwrap().push('R');
    }
}

impl DeserializeFields for SelfDestruct {
    fn acacia_deserialize_fields(
        &mut self,
        _fields: &AuthoredScriptFields,
    ) -> Result<(), AuthoredFieldError> {
        Ok(())
    }
}

impl Awake for SelfDestruct {
    fn awake(&mut self, cx: &mut ScriptCtx) {
        SELF_DESTRUCT_LOG.lock().unwrap().push('A');
        cx.destroy(cx.entity());
    }
}

impl OnEnable for SelfDestruct {
    fn on_enable(&mut self, _cx: &mut ScriptCtx) {
        SELF_DESTRUCT_LOG.lock().unwrap().push('E');
    }
}

impl OnDisable for SelfDestruct {
    fn on_disable(&mut self, _cx: &mut ScriptCtx) {
        SELF_DESTRUCT_LOG.lock().unwrap().push('D');
    }
}

impl OnDestroy for SelfDestruct {
    fn on_destroy(&mut self, _cx: &mut ScriptCtx) {
        SELF_DESTRUCT_LOG.lock().unwrap().push('X');
    }
}

#[test]
fn attach_defers_self_destruction_through_callbacks_and_teardown() {
    SELF_DESTRUCT_LOG.lock().unwrap().clear();

    let records = [record!(SelfDestruct, "test_game::SelfDestruct")];
    let mut registry = registry_of(&records);
    let (mut world, _pending_id) = world_for(&mut registry, true);
    let registry = Arc::new(registry);
    install_native_script_teardown_observer(&mut world, Arc::clone(&registry));
    let entity = world.spawn();
    stage(
        &mut world,
        entity,
        &[("test_game::SelfDestruct", b"", true)],
    );

    let report = attach_pending_native_scripts(&mut world, &registry);

    assert_eq!(report.attached, 1);
    assert_eq!(
        *SELF_DESTRUCT_LOG.lock().unwrap(),
        vec!['A', 'E', 'D', 'X', 'R'],
        "attach callbacks finish before teardown callbacks and the component drop"
    );
    assert!(
        !world.is_alive(entity),
        "the deferred destroy flushes after attach callbacks"
    );
}

#[derive(Default, Clone)]
struct NestedDestroy;

impl DeserializeFields for NestedDestroy {
    fn acacia_deserialize_fields(
        &mut self,
        _fields: &AuthoredScriptFields,
    ) -> Result<(), AuthoredFieldError> {
        Ok(())
    }
}

impl Awake for NestedDestroy {
    fn awake(&mut self, cx: &mut ScriptCtx) {
        cx.destroy(cx.entity());
    }
}

#[test]
fn attach_inside_ambient_scope_retains_commands_for_outer_owner() {
    let records = [record!(NestedDestroy, "test_game::NestedDestroy")];
    let mut registry = registry_of(&records);
    let (mut world, _pending_id) = world_for(&mut registry, true);
    let entity = world.spawn();
    stage(
        &mut world,
        entity,
        &[("test_game::NestedDestroy", b"", true)],
    );

    // SAFETY: `world` remains live until `ambient` is consumed below.
    let ambient = unsafe { DeferredCommandScope::enter_raw(&mut world) };
    let report = attach_pending_native_scripts(&mut world, &registry);

    assert_eq!(report.attached, 1);
    assert!(script_commands::is_deferred());
    assert!(world.is_alive(entity), "the nested attach must not flush");
    let commands = ambient.commit_and_take();
    assert!(matches!(
        commands.as_slice(),
        [CoreCommand::DespawnRecursive(target)] if *target == entity
    ));
    apply_core_commands(&mut world, commands);
    assert!(!world.is_alive(entity));
}

#[derive(Default, Clone)]
struct QueueBeforeHookPanic;

impl DeserializeFields for QueueBeforeHookPanic {
    fn acacia_deserialize_fields(
        &mut self,
        _fields: &AuthoredScriptFields,
    ) -> Result<(), AuthoredFieldError> {
        Ok(())
    }
}

impl Awake for QueueBeforeHookPanic {
    fn awake(&mut self, cx: &mut ScriptCtx) {
        cx.destroy(cx.entity());
    }
}

#[derive(Default, Clone)]
struct PanickingAttachHook;

impl DeserializeFields for PanickingAttachHook {
    fn acacia_deserialize_fields(
        &mut self,
        _fields: &AuthoredScriptFields,
    ) -> Result<(), AuthoredFieldError> {
        Ok(())
    }
}

fn attach_that_panics_after_queueing() -> (World, NativeScriptRegistry) {
    let records = [
        record!(QueueBeforeHookPanic, "test_game::QueueBeforeHookPanic"),
        record!(PanickingAttachHook, "test_game::PanickingAttachHook"),
    ];
    let mut registry = registry_of(&records);
    let (mut world, _pending_id) = world_for(&mut registry, true);
    let panic_cid = registry
        .get(ScriptTypeId::from_name("test_game::PanickingAttachHook"))
        .unwrap()
        .component_type_id()
        .unwrap();
    world.on_add(
        panic_cid,
        ComponentHook {
            label: "panic_during_native_attach",
            callback: Arc::new(|_, _| panic!("injected attach hook panic")),
        },
    );
    let queues = world.spawn();
    stage(
        &mut world,
        queues,
        &[("test_game::QueueBeforeHookPanic", b"", true)],
    );
    let panics = world.spawn();
    stage(
        &mut world,
        panics,
        &[("test_game::PanickingAttachHook", b"", true)],
    );
    (world, registry)
}

#[test]
fn attach_unwind_discards_commands_and_closes_root_scope() {
    let (mut world, registry) = attach_that_panics_after_queueing();

    let result = catch_unwind(AssertUnwindSafe(|| {
        attach_pending_native_scripts(&mut world, &registry)
    }));

    assert!(result.is_err());
    assert!(!script_commands::is_deferred());
    assert!(script_commands::take_commands().is_empty());
}

#[test]
fn attach_unwind_preserves_ambient_command_prefix() {
    let (mut world, registry) = attach_that_panics_after_queueing();
    let prefix_target = world.spawn();
    // SAFETY: `world` remains live until `ambient` is consumed below.
    let ambient = unsafe { DeferredCommandScope::enter_raw(&mut world) };
    script_commands::push_command(CoreCommand::SetActive {
        entity: prefix_target,
        active: false,
    });

    let result = catch_unwind(AssertUnwindSafe(|| {
        attach_pending_native_scripts(&mut world, &registry)
    }));

    assert!(result.is_err());
    assert!(script_commands::is_deferred());
    let commands = ambient.commit_and_take();
    assert!(matches!(
        commands.as_slice(),
        [CoreCommand::SetActive { entity, active: false }] if *entity == prefix_target
    ));
    apply_core_commands(&mut world, commands);
    assert!(!world.is_active_in_hierarchy(prefix_target));
}
