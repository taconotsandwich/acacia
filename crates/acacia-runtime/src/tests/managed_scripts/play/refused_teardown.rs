//! A failed setup or reload tears play down. While that teardown is refused the
//! scripts stay live, and the one that runs in the end puts the saved ones back.

use std::cell::{Cell, RefCell};
use std::panic::{AssertUnwindSafe, catch_unwind};

use acacia_app::App;
use acacia_core::Entity;
use acacia_ecs::World;
use acacia_script_cs::dispatch::ManagedPlayDispatcher;
use acacia_script_fields::PendingScriptFields;
use acacia_script_fields::field_map::{
    FieldBlobEntry, FieldEntry, FieldMapResource, reflection::seal_script_layout_fingerprint,
};
use acacia_scripting_core::managed_dispatch::ActiveManagedDispatchSerial;
use acacia_scripting_core::script_packet::{
    DispatchControlRecord, DispatchLifecycleEntry, PacketStatus, PacketView, ScriptDispatchControl,
};
use acacia_scripting_core::script_teardown::register_detach_hook;
use acacia_scripting_core::{
    CallbackMask, ManagedScriptStore, ScriptDispatchScope, ScriptDispatcher, ScriptTypeId, ScriptTypeMap,
    managed_component,
};

use super::session::{reset_generation_test_callbacks, set_begin_exit_status, set_exit_status, start_test_generation};
use crate::managed_scripts::play::reload::{
    capture_reload_retry_snapshot, collect_managed_reload_intents, detach_managed_scripts_for_reload,
    rollback_failed_managed_reload_preserving_retry, stage_managed_scripts_for_reload,
};
use crate::managed_scripts::play::{
    ManagedPlayError, ManagedScriptRetrySnapshot, abort_managed_play, activate_managed_play_generation,
    attach_managed_play, register_packaged_managed_play_shutdown, teardown_managed_play,
};
use crate::managed_scripts::test_support::{enter_managed_play_test, write_test_dispatch_response};
use crate::pending_scripts::script_type_id_from_name;
use crate::{ManagedPlayReloadError, ManagedPlayShutdownError, ManagedScriptDetachError};

pub(super) const ENABLED: &str = "Game.Enabled";
pub(super) const DISABLED: &str = "Game.Disabled";
pub(super) const WITHOUT_FACTORY: &str = "Game.WithoutFactory";

/// Each script a scene authors, with its `Speed` and its enabled flag.
pub(super) const AUTHORED: [(&str, i32, bool); 3] =
    [(ENABLED, 3, true), (DISABLED, 4, false), (WITHOUT_FACTORY, 5, false)];

const CALLBACKS: CallbackMask = CallbackMask(CallbackMask::CB_ON_DISABLE | CallbackMask::CB_DESTROY);

thread_local! {
    /// The scripts the C# side can make.
    static FACTORIES: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) };
    static ENTER_RESPONSE: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    static LAST_HANDLE: Cell<u64> = const { Cell::new(0) };
    /// What ended which script, in order.
    static ENDED: RefCell<Vec<(&'static str, u64)>> = const { RefCell::new(Vec::new()) };
}

fn type_id(script: &str) -> ScriptTypeId {
    ScriptTypeId::from_raw_unchecked(script_type_id_from_name(script))
}

/// Answers a play enter with a handle for each script that has a factory.
unsafe extern "C" fn enter(buf_ptr: *const u8, buf_len: i32, out_buf_ptr: *mut *mut u8, out_buf_len: *mut i32) -> i32 {
    // SAFETY: the attach pass passes its live request buffer and that buffer's length.
    let mut request = unsafe { std::slice::from_raw_parts(buf_ptr, buf_len as usize) };
    let mut take = |len: usize| request.split_off(..len).expect("a whole play enter record");
    let mut response = Vec::new();
    let mut created = 0;
    let mut read = 0;
    while read < buf_len as usize {
        let entity_bits = take(8);
        let name_len = u16::from_le_bytes(take(2).try_into().unwrap()) as usize;
        let name = std::str::from_utf8(take(name_len)).unwrap();
        let fields_len = u32::from_le_bytes(take(4).try_into().unwrap()) as usize;
        take(fields_len);
        read += 8 + 2 + name_len + 4 + fields_len;
        if !FACTORIES.with_borrow(|factories| factories.contains(&name)) {
            continue;
        }
        LAST_HANDLE.set(LAST_HANDLE.get() + 1);
        response.extend_from_slice(entity_bits);
        response.extend_from_slice(&type_id(name).value().to_le_bytes());
        response.extend_from_slice(&LAST_HANDLE.get().to_le_bytes());
        response.extend_from_slice(&CALLBACKS.0.to_le_bytes());
        response.extend_from_slice(&[0; 6]);
        created += 1;
    }
    ENTER_RESPONSE.with_borrow_mut(|held| {
        *held = response;
        // SAFETY: both out parameters are the attach pass's live locals. The pointer stays valid
        // until the next play enter on this thread replaces the buffer it points into.
        unsafe {
            out_buf_ptr.write(if created == 0 {
                std::ptr::null_mut()
            } else {
                held.as_mut_ptr()
            });
            out_buf_len.write(held.len() as i32);
        }
    });
    created
}

extern "C" fn keep_response(_response: *mut u8) {}

/// Accepts every request and records the `OnDisable` and `OnDestroy` calls.
///
/// # Safety
///
/// `packet_ptr` must point to `packet_len` writable bytes that hold a valid
/// request packet.
unsafe extern "C" fn record_ends(packet_ptr: *mut u8, packet_len: u32) -> u32 {
    // SAFETY: the caller passes `packet_len` writable bytes at `packet_ptr`.
    let packet = unsafe { std::slice::from_raw_parts_mut(packet_ptr, packet_len as usize) };
    let request = PacketView::decode_request(packet).expect("a valid request packet");
    let header = request.header();
    let controls = request
        .records::<DispatchControlRecord>(header.records_offset, header.record_count, "controls")
        .unwrap();
    for control in controls {
        let callback = match control.control {
            ScriptDispatchControl::Disable => "OnDisable",
            ScriptDispatchControl::Destroy => "OnDestroy",
            _ => continue,
        };
        let entries = request
            .records::<DispatchLifecycleEntry>(control.entries_offset, control.entry_count, "lifecycle entries")
            .unwrap();
        ENDED.with_borrow_mut(|ended| ended.extend(entries.iter().map(|entry| (callback, entry.script_type_id))));
    }
    write_test_dispatch_response(packet, header, PacketStatus::Ok, false, "")
}

/// The hook is registered for the whole process, so it also runs in the worlds
/// of other tests, which may hold no C# scripts.
fn record_detach_hook() {
    struct Package;
    register_detach_hook::<Package>(|world, entity, script_type, _| {
        let stored = world
            .get_resource::<ManagedScriptStore>()
            .is_some_and(|store| store.contains(entity, script_type));
        let hook = if stored {
            "detach hook"
        } else {
            "detach hook without storage"
        };
        ENDED.with_borrow_mut(|ended| ended.push((hook, script_type.value())));
    });
}

/// How a teardown that runs ends the scripts [`ENABLED`] and [`DISABLED`].
fn ended_once() -> Vec<(&'static str, u64)> {
    let enabled = type_id(ENABLED).value();
    let disabled = type_id(DISABLED).value();
    vec![
        ("OnDisable", enabled),
        ("OnDestroy", enabled),
        ("detach hook", enabled),
        ("OnDestroy", disabled),
        ("detach hook", disabled),
    ]
}

/// Starts a play session whose C# side has a factory for each of `factories`.
pub(super) fn start_play(world: &mut World, factories: &[&'static str]) {
    start_test_generation(world);
    {
        let mut play = world.resource_mut::<ManagedPlayDispatcher>();
        play.enter = enter;
        play.free = keep_response;
    }
    world.resource_mut::<ScriptDispatcher>().dispatch_packet = Some(record_ends);
    world.insert_resource(ScriptDispatchScope::new(
        acacia_script_cs::systems::run_script_dispatch_scope_dyn,
    ));
    load_assembly(world, factories);
}

/// Gives the C# side a factory for each of `factories`, and for no other script.
pub(super) fn load_assembly(world: &mut World, factories: &[&'static str]) {
    let mut script_types = ScriptTypeMap::new();
    let mut layouts = Vec::new();
    for script in factories {
        let layout = seal_script_layout_fingerprint(FieldBlobEntry {
            type_id: type_id(script).value(),
            layout_fingerprint: 0,
            network_schema_id: 0,
            blob_size: 4,
            blob_alignment: 4,
            fields: vec![FieldEntry {
                former_names: Vec::new(),
                type_tag: acacia_script_fields::field_map::DYNAMIC_TAG_I32,
                replication: Default::default(),
                ecs_offset: 0,
                name: "Speed".to_owned(),
            }],
            dynamic_fields: Vec::new(),
            default_blob: vec![0; 4],
            dynamic_defaults: Vec::new(),
        })
        .expect("seal the script layout");
        script_types.register(
            type_id(script),
            (*script).to_owned(),
            layout.layout_fingerprint,
            CALLBACKS,
        );
        script_types.register_field_blob(type_id(script), 4, 4, 4);
        layouts.push(layout);
    }
    let mut field_map = FieldMapResource::from_entries(layouts);
    for script in factories {
        field_map.register_name((*script).to_owned(), type_id(script).value());
    }
    world.insert_resource(script_types);
    world.insert_resource(field_map);
    FACTORIES.set(factories.to_vec());
}

/// Spawns a node with the first `count` scripts of [`AUTHORED`].
pub(super) fn author_scripts(world: &mut World, count: usize) -> Entity {
    let mut pending = PendingScriptFields::default();
    for (script, speed, enabled) in &AUTHORED[..count] {
        let fields =
            acacia_binary::Table::from([("Speed".to_owned(), acacia_binary::Value::Integer(i64::from(*speed)))]);
        pending.insert_authored_fields_with_enabled(
            (*script).to_owned(),
            acacia_binary::binary_value::encode_table(&fields).unwrap(),
            *enabled,
        );
    }
    PendingScriptFields::register(world);
    let entity = world.spawn();
    world.add_component(entity, pending);
    entity
}

fn pending_scripts(world: &World, entity: Entity) -> Vec<String> {
    let mut names: Vec<_> = world
        .get_component::<PendingScriptFields>(entity)
        .map(|pending| pending.scripts.keys().cloned().collect())
        .unwrap_or_default();
    names.sort();
    names
}

pub(super) fn handle(world: &World, entity: Entity, script: &str) -> Option<u64> {
    world
        .resource::<ManagedScriptStore>()
        .get(entity, type_id(script))
        .map(|entry| entry.slot().gc_handle)
}

/// The `Speed` and the enabled flag the world holds for `script`.
pub(super) fn stored(world: &World, entity: Entity, script: &str) -> (i32, bool) {
    let store = world.resource::<ManagedScriptStore>();
    let entry = store.get(entity, type_id(script)).expect("the script has storage");
    (
        i32::from_le_bytes(entry.fixed_fields().try_into().unwrap()),
        managed_component::is_enabled(world, entity, type_id(script)),
    )
}

fn store(world: &mut World, entity: Entity, script: &str, speed: i32, enabled: bool) {
    world
        .resource_mut::<ManagedScriptStore>()
        .fixed_fields_mut(entity, type_id(script))
        .expect("the script has storage")
        .copy_from_slice(&speed.to_le_bytes());
    managed_component::set_enabled(world, entity, type_id(script), enabled).expect("the script is attached");
}

/// What the live scripts do to themselves while the teardown is refused.
fn play_on(world: &mut World, entity: Entity) {
    store(world, entity, ENABLED, 90, false);
    store(world, entity, DISABLED, 91, true);
}

/// Starts play with [`ENABLED`] and [`DISABLED`], lets the game change their
/// speeds to 7 and 8, and saves them as a reload does.
fn play_until_reload(world: &mut World) -> (Entity, ManagedScriptRetrySnapshot) {
    let entity = author_scripts(world, 2);
    start_play(world, &[ENABLED, DISABLED]);
    let report = crate::pending_scripts::attach_pending_managed_scripts_report(world);
    assert_eq!((report.attached, report.failed), (2, 0), "{:?}", report.failed_details);
    store(world, entity, ENABLED, 7, true);
    store(world, entity, DISABLED, 8, false);
    (entity, save_for_reload(world))
}

fn save_for_reload(world: &World) -> ManagedScriptRetrySnapshot {
    let live = collect_managed_reload_intents(world).expect("every live script can reload");
    capture_reload_retry_snapshot(world, &live).expect("the scripts' fields can be read")
}

/// Detaches [`DISABLED`] as a reload that stops halfway does. It waits for the
/// storage it had.
fn detach_disabled(world: &mut World) {
    let staged = stage_managed_scripts_for_reload(world).expect("the reload stages its scripts");
    let detached: Vec<_> = staged
        .into_iter()
        .filter(|script| script.script_type_name == DISABLED)
        .collect();
    let error = detach_managed_scripts_for_reload(world, &detached).expect_err("a script is still live");
    assert!(
        matches!(error, ManagedScriptDetachError::LiveSlotLeftBehind { .. }),
        "{error}"
    );
}

/// The rollback error of a reload that failed and tore play down.
fn fail_reload(world: &mut World, snapshot: &ManagedScriptRetrySnapshot) -> ManagedPlayError {
    let error = rollback_failed_managed_reload_preserving_retry(
        world,
        ManagedPlayReloadError::SerializeFailed { code: 7 },
        snapshot,
    );
    match error {
        ManagedPlayError::ReloadRollbackFailed { rollback, .. } => *rollback,
        error => panic!("the teardown must fail: {error}"),
    }
}

fn assert_scripts_are_live(world: &World, entity: Entity) {
    ENDED.with_borrow(|ended| assert!(ended.is_empty(), "no script has ended: {ended:?}"));
    for script in [ENABLED, DISABLED] {
        assert!(
            handle(world, entity, script).is_some_and(|handle| handle != 0),
            "{script} is live"
        );
    }
}

fn assert_scripts_wait(world: &World, entity: Entity) {
    assert_eq!(pending_scripts(world, entity), [DISABLED, ENABLED]);
    for script in [ENABLED, DISABLED] {
        assert_eq!(handle(world, entity, script), None, "{script} waits without storage");
    }
}

/// The saved scripts wait, and a new play starts with them.
fn assert_reload_is_undone(world: &mut World, entity: Entity) {
    assert_scripts_wait(world, entity);
    start_play(world, &[ENABLED, DISABLED]);
    let report = crate::pending_scripts::attach_pending_managed_scripts_report(world);
    assert_eq!((report.attached, report.failed), (2, 0), "{:?}", report.failed_details);
    assert_scripts_are_live(world, entity);
    assert_eq!(stored(world, entity, ENABLED), (7, true));
    assert_eq!(stored(world, entity, DISABLED), (8, false));
}

#[test]
fn a_failed_play_start_keeps_its_scripts_live_until_the_retried_teardown_ends_them() {
    record_detach_hook();
    for quits in [false, true] {
        let _managed_play_guard = enter_managed_play_test();
        reset_generation_test_callbacks();
        ENDED.take();
        let mut app = App::new();
        register_packaged_managed_play_shutdown(&mut app);
        let entity = author_scripts(&mut app.world, AUTHORED.len());
        start_play(&mut app.world, &[ENABLED, DISABLED, WITHOUT_FACTORY]);
        app.world
            .resource_mut::<ScriptTypeMap>()
            .set_required_components(type_id(WITHOUT_FACTORY), vec![type_id("Game.NotRegistered")]);
        set_begin_exit_status(43);

        let error = attach_managed_play(&mut app).expect_err("one script requires a type that is not there");

        assert!(
            error.to_string().contains("managed play cleanup also failed"),
            "the teardown is refused: {error}"
        );
        assert_scripts_are_live(&app.world, entity);
        assert_eq!(pending_scripts(&app.world, entity), [WITHOUT_FACTORY]);

        play_on(&mut app.world, entity);
        set_begin_exit_status(0);
        if quits {
            app.shutdown().expect("the teardown runs when the player quits");
        } else {
            assert!(abort_managed_play(&mut app.world).expect("the teardown runs on a retry"));
        }

        assert_eq!(ENDED.take(), ended_once());
        assert!(app.world.resource::<ManagedScriptStore>().is_empty());

        start_play(&mut app.world, &[ENABLED, DISABLED, WITHOUT_FACTORY]);
        attach_managed_play(&mut app).expect("every script has a factory");
        for (script, speed, enabled) in AUTHORED {
            assert_eq!(stored(&app.world, entity, script), (speed, enabled), "{script}");
        }
        teardown_managed_play(&mut app.world).expect("play ends");
    }
}

#[test]
fn a_failed_reload_keeps_its_scripts_live_until_the_retried_teardown_ends_them() {
    record_detach_hook();
    let _managed_play_guard = enter_managed_play_test();
    reset_generation_test_callbacks();
    ENDED.take();
    let mut world = World::new();
    let (entity, snapshot) = play_until_reload(&mut world);
    set_begin_exit_status(43);

    let refused = fail_reload(&mut world, &snapshot);

    assert!(
        matches!(
            refused,
            ManagedPlayError::BeginShutdown(ManagedPlayShutdownError::BeginExitFailed { code: 43 })
        ),
        "{refused}"
    );
    assert_scripts_are_live(&world, entity);
    assert!(pending_scripts(&world, entity).is_empty());

    play_on(&mut world, entity);
    set_begin_exit_status(0);
    assert_eq!(
        teardown_managed_play(&mut world).expect("the teardown runs on a retry"),
        2
    );

    assert_eq!(ENDED.take(), ended_once());
    assert_reload_is_undone(&mut world, entity);
    teardown_managed_play(&mut world).expect("play ends");
}

#[test]
fn a_reload_refused_halfway_through_its_detach_leaves_only_the_detached_script_to_attach() {
    let _managed_play_guard = enter_managed_play_test();
    reset_generation_test_callbacks();
    let mut world = World::new();
    let (entity, snapshot) = play_until_reload(&mut world);
    detach_disabled(&mut world);
    let live = handle(&world, entity, ENABLED);
    set_begin_exit_status(43);

    fail_reload(&mut world, &snapshot);

    assert_eq!(pending_scripts(&world, entity), [DISABLED]);

    ENDED.take();
    let report = crate::pending_scripts::attach_pending_managed_scripts_report(&mut world);
    assert_eq!((report.attached, report.failed), (1, 0), "{:?}", report.failed_details);
    assert_scripts_are_live(&world, entity);
    assert_eq!(handle(&world, entity, ENABLED), live);
    assert_eq!(stored(&world, entity, DISABLED), (8, false));

    set_begin_exit_status(0);
    teardown_managed_play(&mut world).expect("play ends");
}

#[test]
fn a_reload_saves_a_script_that_waits_for_its_storage() {
    let _managed_play_guard = enter_managed_play_test();
    reset_generation_test_callbacks();
    let mut world = World::new();
    let (entity, _) = play_until_reload(&mut world);
    detach_disabled(&mut world);

    let snapshot = save_for_reload(&world);
    let error = rollback_failed_managed_reload_preserving_retry(
        &mut world,
        ManagedPlayReloadError::SerializeFailed { code: 7 },
        &snapshot,
    );

    assert!(matches!(error, ManagedPlayError::ReloadStage(_)), "{error}");
    ENDED.take();
    assert_reload_is_undone(&mut world, entity);
    teardown_managed_play(&mut world).expect("play ends");
}

#[test]
fn a_refused_rollback_leaves_a_record_the_reload_did_not_make() {
    let _managed_play_guard = enter_managed_play_test();
    reset_generation_test_callbacks();
    let mut world = World::new();
    let (entity, snapshot) = play_until_reload(&mut world);
    let mut authored = PendingScriptFields::default();
    authored.insert_authored_fields_with_enabled(ENABLED.to_owned(), vec![1, 2, 3], false);
    world.add_component(entity, authored);
    set_begin_exit_status(43);

    fail_reload(&mut world, &snapshot);

    let pending = world.get_component::<PendingScriptFields>(entity).unwrap();
    assert_eq!(pending.scripts.len(), 1);
    assert_eq!(pending.scripts[ENABLED], [1, 2, 3]);
    assert_eq!(pending.is_enabled(ENABLED), Some(false));
    drop(pending);
    assert_scripts_are_live(&world, entity);

    set_begin_exit_status(0);
    teardown_managed_play(&mut world).expect("play ends");
}

#[test]
fn a_teardown_refused_inside_a_dispatch_keeps_the_scripts_live() {
    record_detach_hook();
    let _managed_play_guard = enter_managed_play_test();
    reset_generation_test_callbacks();
    acacia_scripting_core::script_fatal::clear();
    ENDED.take();
    let mut world = World::new();
    let (entity, snapshot) = play_until_reload(&mut world);
    let fatal = catch_unwind(AssertUnwindSafe(|| {
        crate::managed_scripts::run_registered_script_dispatch_scope(&mut world, |_| {
            acacia_scripting_core::script_fatal::report(acacia_scripting_core::script_fatal::EngineAccessFatal {
                violation: acacia_scripting_core::script_fatal::EngineAccessViolation::NoActiveWorld,
                entity_bits: super::entity_bits(entity),
                script_type_id: type_id(ENABLED).value(),
                message: "a fatal that poisons the dispatch".to_owned(),
            });
        })
    }));
    assert!(fatal.is_err());
    world.insert_resource(ActiveManagedDispatchSerial::new(1).unwrap());

    let refused = fail_reload(&mut world, &snapshot);

    assert!(
        matches!(refused, ManagedPlayError::PoisonedTeardownDuringActiveDispatch),
        "{refused}"
    );
    assert_scripts_are_live(&world, entity);

    world.remove_resource::<ActiveManagedDispatchSerial>();
    assert_eq!(
        teardown_managed_play(&mut world).expect("the teardown runs on a retry"),
        2
    );

    assert_eq!(
        ENDED.take(),
        [DISABLED, ENABLED].map(|script| ("detach hook", type_id(script).value())),
        "a poisoned host takes no callback, and its scripts go in the order they were attached"
    );
    assert_reload_is_undone(&mut world, entity);
    teardown_managed_play(&mut world).expect("play ends");
}

#[test]
fn a_teardown_that_fails_after_it_ended_the_scripts_puts_the_saved_ones_back() {
    record_detach_hook();
    let _managed_play_guard = enter_managed_play_test();
    reset_generation_test_callbacks();
    ENDED.take();
    let mut world = World::new();
    let (entity, snapshot) = play_until_reload(&mut world);
    set_exit_status(37);

    let failed = fail_reload(&mut world, &snapshot);

    assert!(
        matches!(
            failed,
            ManagedPlayError::ShutdownSequence(ManagedPlayShutdownError::ExitFailed { code: 37 })
        ),
        "{failed}"
    );
    assert_eq!(ENDED.take(), ended_once());
    assert_scripts_wait(&world, entity);

    set_exit_status(0);
    teardown_managed_play(&mut world).expect("the teardown runs on a retry");

    assert!(ENDED.with_borrow(Vec::is_empty), "a waiting script has nothing to end");
    assert_reload_is_undone(&mut world, entity);
    teardown_managed_play(&mut world).expect("play ends");
}

#[test]
fn a_reload_that_succeeds_drops_what_an_earlier_failure_saved() {
    let _managed_play_guard = enter_managed_play_test();
    reset_generation_test_callbacks();
    let mut world = World::new();
    let (entity, snapshot) = play_until_reload(&mut world);
    set_begin_exit_status(43);
    fail_reload(&mut world, &snapshot);
    set_begin_exit_status(0);

    acacia_script_cs::ffi::world_ptr::enter_world(&mut world, activate_managed_play_generation)
        .expect("no world is bound")
        .expect("the next reload starts its generation");
    assert_eq!(teardown_managed_play(&mut world).expect("play ends"), 2);

    assert!(world.resource::<ManagedScriptStore>().is_empty());
    assert!(pending_scripts(&world, entity).is_empty());
}
