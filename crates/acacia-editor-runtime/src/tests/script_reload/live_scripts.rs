//! What a reload leaves of the scripts a game runs: a reload that fails while
//! they are live lets the game run on, and one that detached them leaves what
//! the next attach pass needs.

use std::cell::{Cell, RefCell};

use acacia_editor_play::{PlayModeBackend, PlaySessionStart};
use acacia_runtime::ManagedPlayScriptReloadReport;
use acacia_script_fields::field_map::reflection::{
    seal_field_map_metadata_layout_fingerprints, seal_script_layout_fingerprint,
};
use acacia_script_fields::field_map::{
    DYNAMIC_TAG_I32, FIELD_TAG_REFERENCE_RID, FieldBlobEntry, FieldEntry, FieldMapMetadata, FieldMapResource,
    ReferenceBinding, ReferenceContract, ReferenceContractId, ReferenceFieldRole, ReferenceImplementer,
    ReferenceTypeEntry, SerializedTypeOwnerKind,
};
use acacia_script_fields::reference_table::GCHandle;
use acacia_script_fields::{PendingScriptFieldOrigin, PendingScriptFields, ScriptReferenceTable};
use acacia_scripting_core::dispatch::ManagedPlayDispatcher;
use acacia_scripting_core::{
    CallbackMask, FfiEntity, ManagedScriptEntry, ScriptDispatcher, ScriptReloadMode, ScriptSlot, ScriptTypeId,
    ScriptTypeMap, managed_component,
};

use super::*;
use crate::RuntimePlayBackend;
use crate::session::ScriptingState;
use crate::test_support::{TestProjectDir, two_root_world};

const LIVE: &str = "Game.Enabled";
/// The id C# derives from the name of [`LIVE`]: its xxh64 with seed 0.
const LIVE_ID: u64 = 0x0643_63f9_7c5e_80f0;
const WITHOUT_FACTORY: &str = "Game.WithoutFactory";

type ManagedReload =
    fn(&mut acacia_app::App, &mut dyn FnMut(&mut World)) -> Result<ManagedPlayScriptReloadReport, String>;

thread_local! {
    static ENTER_RESPONSE: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    static LAST_HANDLE: Cell<u64> = const { Cell::new(0) };
}

fn next_handle() -> u64 {
    LAST_HANDLE.set(LAST_HANDLE.get() + 1);
    LAST_HANDLE.get()
}

/// Answers a play enter as C# does: with a new instance for each record of
/// [`LIVE`], and none for a script without a factory.
unsafe extern "C" fn enter(buf_ptr: *const u8, buf_len: i32, out_buf_ptr: *mut *mut u8, out_buf_len: *mut i32) -> i32 {
    // SAFETY: the attach pass passes its live request buffer and that buffer's length.
    let mut request = unsafe { std::slice::from_raw_parts(buf_ptr, buf_len as usize) };
    let mut response = Vec::new();
    let mut created = 0;
    while !request.is_empty() {
        let mut take = |len: usize| request.split_off(..len).expect("a whole play enter record");
        let entity_bits = take(8);
        let name_len = u16::from_le_bytes(take(2).try_into().unwrap());
        let name = take(name_len.into());
        let fields_len = u32::from_le_bytes(take(4).try_into().unwrap());
        take(fields_len as usize);
        if name != LIVE.as_bytes() {
            continue;
        }
        response.extend_from_slice(entity_bits);
        response.extend_from_slice(&LIVE_ID.to_le_bytes());
        response.extend_from_slice(&next_handle().to_le_bytes());
        response.extend_from_slice(&CallbackMask::NONE.0.to_le_bytes());
        response.extend_from_slice(&[0; 4]);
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

extern "C" fn done() -> i32 {
    0
}

extern "C" fn keep_response(_response: *mut u8) {}

unsafe extern "C" fn accept(packet_ptr: *mut u8, packet_len: u32) -> u32 {
    // SAFETY: the dispatcher passes its own packet buffer and that buffer's whole capacity, and
    // does not touch it during the call.
    crate::tests::accept_packet(unsafe { std::slice::from_raw_parts_mut(packet_ptr, packet_len as usize) })
}

/// Starts a game in which one node carries the live script [`LIVE`], with a
/// `Speed` of 7.
fn play(project: &TestProjectDir) -> (RuntimePlayBackend, Entity) {
    let world = two_root_world();
    let node = world.nodes[0].id;
    let mut backend = RuntimePlayBackend::new(&[]);
    let install = |app: &mut acacia_app::App| {
        crate::app_stack::install_scripting(app, false);
        let world = &mut app.world;
        world.resource_mut::<ScriptDispatcher>().dispatch_packet = Some(accept);
        world.insert_resource(ManagedPlayDispatcher {
            enter,
            begin_generation: done,
            begin_exit: done,
            exit: done,
            free: keep_response,
        });
        let live = ScriptTypeId::from_raw_unchecked(LIVE_ID);
        let layout = seal_script_layout_fingerprint(FieldBlobEntry {
            type_id: LIVE_ID,
            layout_fingerprint: 0,
            network_schema_id: 0,
            blob_size: 4,
            blob_alignment: 4,
            fields: vec![FieldEntry {
                former_names: Vec::new(),
                type_tag: DYNAMIC_TAG_I32,
                replication: Default::default(),
                ecs_offset: 0,
                name: "Speed".to_owned(),
            }],
            dynamic_fields: Vec::new(),
            default_blob: vec![0; 4],
            dynamic_defaults: Vec::new(),
        })
        .expect("the layout seals");
        let mut script_types = ScriptTypeMap::new();
        script_types.register(live, LIVE.to_owned(), layout.layout_fingerprint, CallbackMask::NONE);
        script_types.register_field_blob(live, 4, 4, 4);
        world.insert_resource(script_types);
        let mut field_map = FieldMapResource::from_entries(vec![layout]);
        field_map.register_name(LIVE.to_owned(), LIVE_ID);
        world.insert_resource(field_map);

        let entity = world.lookup_by_id(node).expect("the node is in the game");
        managed_component::attach(world, entity, live, true);
        let slot = ScriptSlot::new(GCHandle(next_handle()), FfiEntity::from(entity).0, CallbackMask::NONE);
        let mut store = world.resource_mut::<ManagedScriptStore>();
        store
            .insert(
                entity,
                live,
                ManagedScriptEntry::new(slot, 7i32.to_le_bytes().to_vec()),
                4,
            )
            .expect("the script attaches");
        store
            .set_lifecycle_active(entity, live, true)
            .expect("the script is attached");
        Ok(())
    };
    backend
        .enter_with(PlaySessionStart::new(&world, project.path()), install)
        .expect("the game starts");
    let entity = game(&backend).lookup_by_id(node).expect("the node is in the game");
    (backend, entity)
}

fn game(backend: &RuntimePlayBackend) -> &World {
    &backend.session.as_ref().expect("the game runs").app.world
}

fn game_mut(backend: &mut RuntimePlayBackend) -> &mut World {
    &mut backend.session.as_mut().expect("the game runs").app.world
}

/// Reloads the scripts of the running game, with `managed_reload` in place of
/// the managed runtime's part.
fn reload(backend: &mut RuntimePlayBackend, managed_reload: ManagedReload) -> Result<ScriptReloadResult, PlayError> {
    let session = backend.session.as_mut().expect("the game runs");
    session.set_managed_reload_for_tests(managed_reload);
    session.scripting = Some(ScriptingState::default());
    reload_scripts(session)
}

fn refuse(_: &mut acacia_app::App, _: &mut dyn FnMut(&mut World)) -> Result<ManagedPlayScriptReloadReport, String> {
    Err("a service does not stop".to_owned())
}

/// Fails as the managed runtime does once it detached the scripts: each waits
/// with its fields by name.
fn fail_after_the_detach(
    app: &mut acacia_app::App,
    _: &mut dyn FnMut(&mut World),
) -> Result<ManagedPlayScriptReloadReport, String> {
    let live = ScriptTypeId::from_raw_unchecked(LIVE_ID);
    let entity = app
        .world
        .resource::<ManagedScriptStore>()
        .iter()
        .map(|(entity, ..)| entity)
        .next()
        .expect("the game has a script");
    app.world.resource_mut::<ManagedScriptStore>().remove(entity, live);
    acacia_scripting_core::managed_component::remove(&mut app.world, entity, live);
    let field_types = app
        .world
        .resource::<FieldMapResource>()
        .live_field_types_for_script_name(LIVE)
        .expect("live script field types");
    let mut pending = PendingScriptFields::default();
    pending.insert_live_fields_with_enabled(LIVE.to_owned(), speed_fields(7), true, field_types);
    app.world.add_component(entity, pending);
    Err("the new assembly does not load".to_owned())
}

fn reattach(reattached_scripts: usize) -> Result<ManagedPlayScriptReloadReport, String> {
    Ok(ManagedPlayScriptReloadReport {
        mode: ScriptReloadMode::Full,
        patch_requested_without_deltas: false,
        detached_scripts: 1,
        reattached_scripts,
    })
}

fn handle(world: &World, entity: Entity) -> Option<u64> {
    world
        .resource::<ManagedScriptStore>()
        .get(entity, ScriptTypeId::from_raw_unchecked(LIVE_ID))
        .map(|entry| entry.slot().gc_handle)
}

type Record = (String, Vec<u8>, bool, PendingScriptFieldOrigin);

/// The records of the scripts that wait on `entity`, by name.
fn records(world: &World, entity: Entity) -> Vec<Record> {
    let Some(pending) = world.get_component::<PendingScriptFields>(entity) else {
        return Vec::new();
    };
    let mut records: Vec<_> = pending
        .scripts
        .iter()
        .map(|(name, bytes)| {
            let enabled = pending.is_enabled(name).expect("the record is there");
            let origin = pending.origin(name).expect("the record is there");
            (name.clone(), bytes.clone(), enabled, origin)
        })
        .collect();
    records.sort_by(|left, right| left.0.cmp(&right.0));
    records
}

fn speed_fields(speed: i64) -> Vec<u8> {
    let fields = acacia_binary::Table::from_iter([("Speed".to_owned(), acacia_binary::Value::Integer(speed))]);
    acacia_binary::binary_value::encode_table(&fields).unwrap()
}

fn author(world: &mut World, entity: Entity, script: &str, speed: i64) {
    let mut pending = world
        .get_component::<PendingScriptFields>(entity)
        .map(|pending| pending.clone())
        .unwrap_or_default();
    pending.insert_authored_fields_with_enabled(script.to_owned(), speed_fields(speed), false);
    world.add_component(entity, pending);
}

#[test]
fn a_reload_that_fails_while_the_scripts_are_live_lets_the_game_run_on() {
    let project = TestProjectDir::new();
    let (mut backend, entity) = play(&project);
    let live = handle(game(&backend), entity);

    let error = reload(&mut backend, refuse).unwrap_err();

    assert_eq!(
        error.to_string(),
        PlayError::backend("script reload failed: a service does not stop").to_string()
    );
    backend.step(2).expect("the game runs on");
    assert_eq!(handle(game(&backend), entity), live, "with the script it had");
    backend.exit().expect("the game stops");
}

#[test]
fn a_reload_that_fails_after_the_detach_leaves_the_scripts_for_the_next_attach() {
    let project = TestProjectDir::new();
    let (mut backend, entity) = play(&project);
    let old = handle(game(&backend), entity);

    reload(&mut backend, fail_after_the_detach).unwrap_err();

    assert_eq!(handle(game(&backend), entity), None);
    assert_eq!(
        records(game(&backend), entity),
        [(
            LIVE.to_owned(),
            speed_fields(7),
            true,
            PendingScriptFieldOrigin::AuthoredFields
        )]
    );

    backend.step(1).expect("the attach pass finds the script");
    let new = handle(game(&backend), entity);
    assert!(new.is_some_and(|new| new != 0) && new != old, "{old:?} {new:?}");
    let world = game(&backend);
    let store = world.resource::<ManagedScriptStore>();
    let script = store.get(entity, ScriptTypeId::from_raw_unchecked(LIVE_ID)).unwrap();
    assert_eq!(script.fixed_fields(), 7i32.to_le_bytes(), "with the fields it had");
    drop(store);
    backend.exit().expect("the game stops");
}

#[test]
fn a_failed_reload_leaves_the_records_that_were_there_before_it() {
    let project = TestProjectDir::new();
    let (mut backend, entity) = play(&project);
    author(game_mut(&mut backend), entity, WITHOUT_FACTORY, 5);
    let waiting = records(game(&backend), entity);

    reload(&mut backend, refuse).unwrap_err();

    assert_eq!(records(game(&backend), entity), waiting);
    backend.step(1).expect("a script without a factory waits on");
    assert_eq!(records(game(&backend), entity), waiting);

    author(game_mut(&mut backend), entity, LIVE, 3);
    let authored = records(game(&backend), entity);
    assert_eq!(authored.len(), 2);

    reload(&mut backend, refuse).unwrap_err();

    assert_eq!(records(game(&backend), entity), authored);
}

#[test]
fn a_reload_brings_back_the_live_scripts_and_leaves_a_waiting_one() {
    let project = TestProjectDir::new();
    let (mut backend, entity) = play(&project);
    author(game_mut(&mut backend), entity, WITHOUT_FACTORY, 5);
    let waiting = records(game(&backend), entity);

    let error = reload(&mut backend, |_, _| reattach(0)).unwrap_err();
    assert!(error.to_string().contains("reattached 0/1"), "{error}");

    reload(&mut backend, |_, _| reattach(1)).expect("the live script is back and the other one waits");
    assert_eq!(records(game(&backend), entity), waiting);
    backend.step(1).expect("the game runs on");
    assert_eq!(records(game(&backend), entity), waiting);
    backend.exit().expect("the game stops");
}

/// The references of [`WITHOUT_FACTORY`] from when its type was loaded: one
/// object, held by its field `Effect`.
fn references(entity: Entity) -> ScriptReferenceTable {
    const SCRIPT_ID: u64 = 1;
    const EFFECT_ID: u64 = 2;
    let layout = |type_id, fields: Vec<FieldEntry>| FieldBlobEntry {
        type_id,
        layout_fingerprint: 0,
        network_schema_id: 0,
        blob_size: 8 * fields.len() as u32,
        blob_alignment: 8,
        default_blob: vec![0; 8 * fields.len()],
        fields,
        dynamic_fields: Vec::new(),
        dynamic_defaults: Vec::new(),
    };
    let effect = FieldEntry {
        former_names: Vec::new(),
        type_tag: FIELD_TAG_REFERENCE_RID,
        replication: Default::default(),
        ecs_offset: 0,
        name: "Effect".to_owned(),
    };
    let metadata = seal_field_map_metadata_layout_fingerprints(FieldMapMetadata {
        script_types: vec![layout(SCRIPT_ID, vec![effect])],
        reference_types: vec![ReferenceTypeEntry {
            full_name: "Game.Burn".to_owned(),
            factory_eligible: true,
            field_blob: layout(EFFECT_ID, Vec::new()),
        }],
        reference_contracts: vec![ReferenceContract {
            declared_type: "Game.IEffect".to_owned(),
            implementers: vec![ReferenceImplementer {
                full_name: "Game.Burn".to_owned(),
                type_id: EFFECT_ID,
            }],
        }],
        reference_bindings: vec![ReferenceBinding {
            owner_kind: SerializedTypeOwnerKind::Script,
            owner_type_id: SCRIPT_ID,
            field_name: "Effect".to_owned(),
            role: ReferenceFieldRole::Fixed,
            contract_id: ReferenceContractId(0),
        }],
    })
    .expect("the metadata seals");
    let mut table = ScriptReferenceTable::new(FieldMapResource::from_metadata(metadata).reference_schema());
    table.bind_entity(entity).unwrap();
    table.create(EFFECT_ID).unwrap();
    table
}

/// Such a game cannot be saved: only the type of the script tells which of its
/// fields are references.
#[test]
fn a_reload_runs_while_a_waiting_script_holds_references() {
    let project = TestProjectDir::new();
    let (mut backend, entity) = play(&project);
    author(game_mut(&mut backend), entity, WITHOUT_FACTORY, 5);
    game_mut(&mut backend).add_component(entity, references(entity));

    reload(&mut backend, |_, _| reattach(1)).expect("the live script is back and the other one waits");

    backend.exit().expect("the game stops");
}

#[test]
fn a_reload_may_bring_a_script_the_game_did_not_have() {
    let project = TestProjectDir::new();
    let (mut backend, _) = play(&project);

    reload(&mut backend, |_, _| reattach(2)).expect("a script now requires another one");
    backend.exit().expect("the game stops");
}

#[test]
fn a_reload_brings_back_as_many_scripts_as_the_game_had() {
    let project = TestProjectDir::new();
    let (mut backend, _) = play(&project);

    let error = reload(&mut backend, |_, _| reattach(0)).unwrap_err();
    assert!(error.to_string().contains("reattached 0/1"), "{error}");

    reload(&mut backend, |_, _| reattach(1)).expect("the script is back");
    backend.exit().expect("the game stops");
}
