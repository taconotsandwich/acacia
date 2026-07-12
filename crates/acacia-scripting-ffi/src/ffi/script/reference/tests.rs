use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;

use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::world::World;
use acacia_scripting_core::dispatch::ScriptDispatcher;
use acacia_scripting_core::ffi::world_ptr::enter_world_ptr;
use acacia_scripting_core::field_map::{
    DynamicFieldDefault, DynamicFieldEntry, DynamicFieldKind, DynamicReferenceRole, FieldBlobEntry,
    FieldEntry, FieldMapMetadata, FieldMapResource, ReferenceBinding, ReferenceContract,
    ReferenceContractId, ReferenceFieldRole, ReferenceImplementer, ReferenceTypeEntry,
    SerializedTypeOwnerKind, DYNAMIC_TAG_F32, FIELD_TAG_REFERENCE_RID,
};
use acacia_scripting_core::{
    CallbackMask, DynamicFieldValue, DynamicScriptFields, FfiEntity, FfiScriptReferenceView,
    GCHandle, ScriptReferenceTable, ScriptSlot, ScriptTypeId, ScriptTypeMap, StatusCode,
};

use super::*;

const SCRIPT: u64 = 0x5100;
const SCRIPT_ALIAS: u64 = 0x5101;
const TYPE_A: u64 = 0xa100;
const TYPE_A_ALIAS: u64 = 0xa101;
const TYPE_B: u64 = 0xb200;
const TYPE_C: u64 = 0xc300;

static LIFECYCLE_TEST_LOCK: Mutex<()> = Mutex::new(());
static LIFECYCLE_RECORDS: Mutex<Vec<FfiScriptReferenceCollected>> = Mutex::new(Vec::new());
static LIFECYCLE_RESOLVE_STATUS: AtomicU32 = AtomicU32::new(u32::MAX);

unsafe extern "C" fn capture_collected_references(
    entity: FfiEntity,
    entries: *const FfiScriptReferenceCollected,
    count: i32,
) -> StatusCode {
    if count < 0 || (count > 0 && entries.is_null()) {
        return StatusCode::InvalidArgument;
    }
    let entries = if count == 0 {
        &[][..]
    } else {
        unsafe { std::slice::from_raw_parts(entries, count as usize) }
    };
    if let Some(first) = entries.first() {
        let mut revision = 0;
        let status = unsafe {
            acacia_script_reference_get_table_revision(entity, first.table_owner_id, &mut revision)
        };
        LIFECYCLE_RESOLVE_STATUS.store(status as u32, Ordering::SeqCst);
    }
    LIFECYCLE_RECORDS.lock().unwrap().extend_from_slice(entries);
    StatusCode::Ok
}

unsafe extern "C" fn reject_collected_references(
    _entity: FfiEntity,
    _entries: *const FfiScriptReferenceCollected,
    _count: i32,
) -> StatusCode {
    StatusCode::InternalError
}

fn install_reference_lifecycle_dispatcher(world: &mut World) {
    let mut dispatcher = ScriptDispatcher::new();
    dispatcher.on_references_collected = Some(capture_collected_references);
    world.insert_resource(dispatcher);
    crate::systems::install_script_teardown_observer(world);
}

struct Fixture {
    world: World,
    entity: Entity,
    source: ReferenceId,
    target: ReferenceId,
    rejected: ReferenceId,
    owner: u64,
    source_layout: u64,
    target_layout: u64,
}

fn field_blob(
    type_id: u64,
    aliases: Vec<u64>,
    blob_size: u32,
    blob_alignment: u32,
    fields: Vec<FieldEntry>,
    dynamic_fields: Vec<DynamicFieldEntry>,
    default_blob: Vec<u8>,
    dynamic_defaults: Vec<DynamicFieldDefault>,
) -> FieldBlobEntry {
    FieldBlobEntry {
        type_id,
        type_aliases: aliases,
        blob_size,
        blob_alignment,
        fields,
        dynamic_fields,
        default_blob,
        dynamic_defaults,
    }
}

fn metadata() -> FieldMapMetadata {
    let targets = DynamicFieldEntry {
        kind: DynamicFieldKind::Array,
        element_tag: FIELD_TAG_REFERENCE_RID,
        key_tag: 0,
        value_tag: 0,
        name: "Targets".to_owned(),
        aliases: Vec::new(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
    };
    let script = field_blob(
        SCRIPT,
        vec![SCRIPT_ALIAS],
        8,
        8,
        vec![FieldEntry {
            type_tag: FIELD_TAG_REFERENCE_RID,
            ecs_offset: 0,
            name: "Target".to_owned(),
            aliases: Vec::new(),
        }],
        vec![targets.clone()],
        vec![0; 8],
        vec![DynamicFieldDefault {
            name: "Targets".to_owned(),
            bytes: 0i32.to_le_bytes().to_vec(),
        }],
    );
    let reference_a = ReferenceTypeEntry {
        full_name: "Game.ReferenceA".to_owned(),
        factory_eligible: true,
        field_blob: field_blob(
            TYPE_A,
            vec![TYPE_A_ALIAS],
            8,
            8,
            vec![FieldEntry {
                type_tag: FIELD_TAG_REFERENCE_RID,
                ecs_offset: 0,
                name: "Next".to_owned(),
                aliases: Vec::new(),
            }],
            vec![targets],
            vec![0; 8],
            vec![DynamicFieldDefault {
                name: "Targets".to_owned(),
                bytes: 0i32.to_le_bytes().to_vec(),
            }],
        ),
    };
    let reference_b = ReferenceTypeEntry {
        full_name: "Game.ReferenceB".to_owned(),
        factory_eligible: true,
        field_blob: field_blob(
            TYPE_B,
            Vec::new(),
            4,
            4,
            vec![FieldEntry {
                type_tag: DYNAMIC_TAG_F32,
                ecs_offset: 0,
                name: "Value".to_owned(),
                aliases: Vec::new(),
            }],
            Vec::new(),
            1.0f32.to_le_bytes().to_vec(),
            Vec::new(),
        ),
    };
    let reference_c = ReferenceTypeEntry {
        full_name: "Game.ReferenceC".to_owned(),
        factory_eligible: true,
        field_blob: field_blob(
            TYPE_C,
            Vec::new(),
            4,
            4,
            vec![FieldEntry {
                type_tag: DYNAMIC_TAG_F32,
                ecs_offset: 0,
                name: "Value".to_owned(),
                aliases: Vec::new(),
            }],
            Vec::new(),
            2.0f32.to_le_bytes().to_vec(),
            Vec::new(),
        ),
    };
    let allowed = ReferenceContract {
        declared_type: "Game.ReferenceB".to_owned(),
        implementers: vec![ReferenceImplementer {
            full_name: "Game.ReferenceB".to_owned(),
            type_id: TYPE_B,
        }],
    };
    let bindings = vec![
        ReferenceBinding {
            owner_kind: SerializedTypeOwnerKind::Script,
            owner_type_id: SCRIPT,
            field_name: "Target".to_owned(),
            role: ReferenceFieldRole::Fixed,
            contract_id: ReferenceContractId(0),
        },
        ReferenceBinding {
            owner_kind: SerializedTypeOwnerKind::Script,
            owner_type_id: SCRIPT,
            field_name: "Targets".to_owned(),
            role: ReferenceFieldRole::Dynamic {
                role: DynamicReferenceRole::Element,
                aggregate_path: None,
            },
            contract_id: ReferenceContractId(0),
        },
        ReferenceBinding {
            owner_kind: SerializedTypeOwnerKind::Reference,
            owner_type_id: TYPE_A,
            field_name: "Next".to_owned(),
            role: ReferenceFieldRole::Fixed,
            contract_id: ReferenceContractId(0),
        },
        ReferenceBinding {
            owner_kind: SerializedTypeOwnerKind::Reference,
            owner_type_id: TYPE_A,
            field_name: "Targets".to_owned(),
            role: ReferenceFieldRole::Dynamic {
                role: DynamicReferenceRole::Element,
                aggregate_path: None,
            },
            contract_id: ReferenceContractId(0),
        },
    ];
    FieldMapMetadata {
        script_types: vec![script],
        reference_types: vec![reference_a, reference_b, reference_c],
        reference_contracts: vec![allowed],
        reference_bindings: bindings,
    }
}

fn setup_fixture() -> Fixture {
    let mut world = World::new();
    ScriptReferenceTable::register(&mut world);
    world.register_clonable_component::<ScriptSlot>("ScriptSlot");
    let entity = world.spawn();
    let slot_component = ComponentTypeId::of::<ScriptSlot>();
    let mut type_map = ScriptTypeMap::new();
    type_map.register(
        ScriptTypeId(SCRIPT),
        "Game.Script".to_owned(),
        CallbackMask::NONE,
        slot_component,
    );
    world.insert_resource(type_map);
    assert_eq!(
        super::super::fields::register_field_blob_layout(&mut world, ScriptTypeId(SCRIPT), 8, 8,),
        StatusCode::Ok
    );
    let blob_component = world
        .resource::<ScriptTypeMap>()
        .field_blob_component_id(ScriptTypeId(SCRIPT))
        .unwrap();
    let initial_blob = [0u8; 8];
    unsafe {
        world
            .add_component_by_id(
                entity,
                blob_component,
                initial_blob.as_ptr(),
                initial_blob.len(),
            )
            .unwrap();
    }
    world.add_component(
        entity,
        ScriptSlot::new(GCHandle(7), FfiEntity::from(entity).0, CallbackMask::NONE),
    );

    let field_map = FieldMapResource::from_metadata(metadata());
    let schema = field_map.reference_schema();
    world.insert_resource(field_map);
    let mut table = ScriptReferenceTable::new(schema);
    table.bind_entity(entity).unwrap();
    let source = table.create(TYPE_A).unwrap();
    let target = table.create(TYPE_B).unwrap();
    let rejected = table.create(TYPE_C).unwrap();
    let owner = table.owner().get();
    let source_layout = table.get(source).unwrap().layout_id().get();
    let target_layout = table.get(target).unwrap().layout_id().get();
    world.add_component(entity, table);
    Fixture {
        world,
        entity,
        source,
        target,
        rejected,
        owner,
        source_layout,
        target_layout,
    }
}

fn clone_only_world(fixture: &Fixture) -> (World, Entity) {
    let mut world = World::new();
    ScriptReferenceTable::register(&mut world);
    let entity = world.spawn();
    let mut table = fixture
        .world
        .get_component::<ScriptReferenceTable>(fixture.entity)
        .unwrap()
        .clone();
    table.bind_entity(entity).unwrap();
    world.add_component(entity, table);
    (world, entity)
}

unsafe fn resolve(
    fixture: &Fixture,
    owner_kind: u8,
    owner_type_id: u64,
    source_owner: u64,
    source_rid: u64,
    field_name: &str,
    role: u8,
    target_rid: u64,
    out: &mut FfiScriptReferenceView,
) -> StatusCode {
    unsafe {
        acacia_script_reference_resolve(
            FfiEntity::from(fixture.entity),
            owner_kind,
            owner_type_id,
            source_owner,
            source_rid,
            field_name.as_ptr(),
            field_name.len() as i32,
            role,
            std::ptr::null(),
            0,
            target_rid,
            out,
        )
    }
}

fn collection(ids: &[u64]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(4 + ids.len() * 8);
    bytes.extend_from_slice(&(ids.len() as i32).to_le_bytes());
    for id in ids {
        bytes.extend_from_slice(&id.to_le_bytes());
    }
    bytes
}

#[test]
fn null_resolve_without_table_is_a_zero_view_noop() {
    let mut world = World::new();
    let entity = world.spawn();
    let _guard = enter_world_ptr(&mut world as *mut World).unwrap();
    let mut view = FfiScriptReferenceView {
        table_owner_id: 1,
        reference_id: 1,
        concrete_type_id: 1,
        layout_id: 1,
        gc_handle: 1,
        canonical_type_name_ptr: std::ptr::dangling(),
        canonical_type_name_len: 1,
    };
    let field = "Target";
    let status = unsafe {
        acacia_script_reference_resolve(
            FfiEntity::from(entity),
            OWNER_KIND_SCRIPT,
            SCRIPT,
            0,
            0,
            field.as_ptr(),
            field.len() as i32,
            ROLE_FIXED,
            std::ptr::null(),
            0,
            0,
            &mut view,
        )
    };
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(view, empty_reference_view());
    assert!(world
        .get_component::<ScriptReferenceTable>(entity)
        .is_none());
}

#[test]
fn valid_script_resolve_returns_exact_view_name_and_layout() {
    let mut fixture = setup_fixture();
    let _guard = enter_world_ptr(&mut fixture.world as *mut World).unwrap();
    let mut view = empty_reference_view();
    assert_eq!(
        unsafe {
            resolve(
                &fixture,
                OWNER_KIND_SCRIPT,
                SCRIPT,
                0,
                0,
                "Target",
                ROLE_FIXED,
                fixture.target.get(),
                &mut view,
            )
        },
        StatusCode::Ok
    );
    assert_eq!(view.table_owner_id, fixture.owner);
    assert_eq!(view.reference_id, fixture.target.get());
    assert_eq!(view.concrete_type_id, TYPE_B);
    assert_eq!(view.layout_id, fixture.target_layout);
    assert_eq!(view.gc_handle, 0);
    let name = unsafe {
        std::str::from_utf8_unchecked(std::slice::from_raw_parts(
            view.canonical_type_name_ptr,
            view.canonical_type_name_len as usize,
        ))
    };
    assert_eq!(name, "Game.ReferenceB");
}

#[test]
fn nonnull_resolve_requires_an_existing_table_and_never_creates_one() {
    let mut fixture = setup_fixture();
    assert!(fixture
        .world
        .remove_component::<ScriptReferenceTable>(fixture.entity));
    let _guard = enter_world_ptr(&mut fixture.world as *mut World).unwrap();
    let mut view = empty_reference_view();
    assert_eq!(
        unsafe {
            resolve(
                &fixture,
                OWNER_KIND_SCRIPT,
                SCRIPT,
                0,
                0,
                "Target",
                ROLE_FIXED,
                fixture.target.get(),
                &mut view,
            )
        },
        StatusCode::ReferenceNotFound
    );
    assert_eq!(view, empty_reference_view());
    assert!(fixture
        .world
        .get_component::<ScriptReferenceTable>(fixture.entity)
        .is_none());
}

#[test]
fn resolve_rejects_wrong_role_contract_source_and_missing_target() {
    let mut fixture = setup_fixture();
    let _guard = enter_world_ptr(&mut fixture.world as *mut World).unwrap();
    let mut view = empty_reference_view();
    assert_eq!(
        unsafe {
            resolve(
                &fixture,
                OWNER_KIND_SCRIPT,
                SCRIPT,
                0,
                0,
                "Target",
                ROLE_DYNAMIC_ELEMENT,
                fixture.target.get(),
                &mut view,
            )
        },
        StatusCode::ReferenceContractMismatch
    );
    assert_eq!(
        unsafe {
            resolve(
                &fixture,
                OWNER_KIND_SCRIPT,
                SCRIPT,
                0,
                0,
                "Target",
                ROLE_FIXED,
                fixture.rejected.get(),
                &mut view,
            )
        },
        StatusCode::ReferenceContractMismatch
    );
    assert_eq!(
        unsafe {
            resolve(
                &fixture,
                OWNER_KIND_REFERENCE,
                TYPE_A,
                fixture.owner + 1,
                fixture.source.get(),
                "Next",
                ROLE_FIXED,
                fixture.target.get(),
                &mut view,
            )
        },
        StatusCode::ReferenceOwnerMismatch
    );
    assert_eq!(
        unsafe {
            resolve(
                &fixture,
                OWNER_KIND_REFERENCE,
                TYPE_B,
                fixture.owner,
                fixture.source.get(),
                "Next",
                ROLE_FIXED,
                fixture.target.get(),
                &mut view,
            )
        },
        StatusCode::ReferenceTypeMismatch
    );
    assert_eq!(
        unsafe {
            resolve(
                &fixture,
                OWNER_KIND_REFERENCE,
                TYPE_A,
                fixture.owner,
                900,
                "Next",
                ROLE_FIXED,
                fixture.target.get(),
                &mut view,
            )
        },
        StatusCode::ReferenceNotFound
    );
    assert_eq!(
        unsafe {
            resolve(
                &fixture,
                OWNER_KIND_SCRIPT,
                SCRIPT,
                0,
                0,
                "Target",
                ROLE_FIXED,
                901,
                &mut view,
            )
        },
        StatusCode::ReferenceNotFound
    );
    assert_eq!(view, empty_reference_view());
}

#[test]
fn script_source_must_remain_attached() {
    let mut fixture = setup_fixture();
    assert!(fixture.world.remove_component::<ScriptSlot>(fixture.entity));
    let _guard = enter_world_ptr(&mut fixture.world as *mut World).unwrap();
    let mut view = empty_reference_view();
    assert_eq!(
        unsafe {
            resolve(
                &fixture,
                OWNER_KIND_SCRIPT,
                SCRIPT,
                0,
                0,
                "Target",
                ROLE_FIXED,
                fixture.target.get(),
                &mut view,
            )
        },
        StatusCode::ScriptNotFound
    );
}

#[test]
fn canonical_and_alias_owner_ids_resolve_the_same_contract() {
    let mut fixture = setup_fixture();
    let _guard = enter_world_ptr(&mut fixture.world as *mut World).unwrap();
    for script_type in [SCRIPT, SCRIPT_ALIAS] {
        let mut view = empty_reference_view();
        assert_eq!(
            unsafe {
                resolve(
                    &fixture,
                    OWNER_KIND_SCRIPT,
                    script_type,
                    0,
                    0,
                    "Target",
                    ROLE_FIXED,
                    fixture.target.get(),
                    &mut view,
                )
            },
            StatusCode::Ok
        );
    }
    for reference_type in [TYPE_A, TYPE_A_ALIAS] {
        let mut view = empty_reference_view();
        assert_eq!(
            unsafe {
                resolve(
                    &fixture,
                    OWNER_KIND_REFERENCE,
                    reference_type,
                    fixture.owner,
                    fixture.source.get(),
                    "Next",
                    ROLE_FIXED,
                    fixture.target.get(),
                    &mut view,
                )
            },
            StatusCode::Ok
        );
    }
}

#[test]
fn gc_handle_install_is_exact_and_returns_the_winner() {
    let mut fixture = setup_fixture();
    let _guard = enter_world_ptr(&mut fixture.world as *mut World).unwrap();
    let mut winner = 99;
    assert_eq!(
        unsafe {
            acacia_script_reference_try_install_gc_handle(
                FfiEntity::from(fixture.entity),
                fixture.owner,
                fixture.target.get(),
                TYPE_B,
                fixture.target_layout,
                41,
                &mut winner,
            )
        },
        StatusCode::Ok
    );
    assert_eq!(winner, 41);
    assert_eq!(
        unsafe {
            acacia_script_reference_try_install_gc_handle(
                FfiEntity::from(fixture.entity),
                fixture.owner,
                fixture.target.get(),
                TYPE_B,
                fixture.target_layout,
                42,
                &mut winner,
            )
        },
        StatusCode::Ok
    );
    assert_eq!(winner, 41);
    assert_eq!(
        unsafe {
            acacia_script_reference_try_install_gc_handle(
                FfiEntity::from(fixture.entity),
                fixture.owner,
                fixture.target.get(),
                TYPE_B,
                fixture.target_layout + 1,
                43,
                &mut winner,
            )
        },
        StatusCode::ReferenceLayoutMismatch
    );
    assert_eq!(winner, 0);
    assert_eq!(
        unsafe {
            acacia_script_reference_try_install_gc_handle(
                FfiEntity::from(fixture.entity),
                fixture.owner,
                fixture.target.get(),
                TYPE_C,
                fixture.target_layout,
                43,
                &mut winner,
            )
        },
        StatusCode::ReferenceTypeMismatch
    );
    assert_eq!(winner, 0);
}

#[test]
fn writable_blob_view_revision_is_unchanged_by_rejected_reference_write() {
    let mut fixture = setup_fixture();
    let _guard = enter_world_ptr(&mut fixture.world as *mut World).unwrap();
    let mut view = empty_blob_view();
    assert_eq!(
        unsafe {
            acacia_script_reference_get_blob_ptr(
                FfiEntity::from(fixture.entity),
                fixture.owner,
                fixture.target.get(),
                TYPE_B,
                fixture.target_layout,
                &mut view,
            )
        },
        StatusCode::Ok
    );
    assert_eq!(view.len, 4);
    assert!(!view.base.is_null());
    unsafe { view.base.write(9) };
    assert_eq!(
        fixture
            .world
            .get_component::<ScriptReferenceTable>(fixture.entity)
            .unwrap()
            .get(fixture.target)
            .unwrap()
            .fixed()[0],
        9
    );

    let before = view.revision;
    let bytes = collection(&[fixture.target.get()]);
    let field = "Targets";
    assert_eq!(
        unsafe {
            acacia_script_reference_set_dynamic_field(
                FfiEntity::from(fixture.entity),
                fixture.owner,
                fixture.source.get(),
                TYPE_A,
                fixture.source_layout,
                field.as_ptr(),
                field.len() as i32,
                bytes.as_ptr(),
                bytes.len() as i32,
            )
        },
        StatusCode::InvalidArgument
    );
    let mut after = 0;
    assert_eq!(
        unsafe {
            acacia_script_reference_get_table_revision(
                FfiEntity::from(fixture.entity),
                fixture.owner,
                &mut after,
            )
        },
        StatusCode::Ok
    );
    assert_eq!(after, before);
}

#[test]
fn generic_dynamic_set_rejects_reference_fields_without_mutating_edges() {
    let mut fixture = setup_fixture();
    let _guard = enter_world_ptr(&mut fixture.world as *mut World).unwrap();
    let field = "Targets";
    let valid = collection(&[fixture.target.get()]);
    assert_eq!(
        unsafe {
            acacia_script_reference_set_dynamic_field(
                FfiEntity::from(fixture.entity),
                fixture.owner,
                fixture.source.get(),
                TYPE_A,
                fixture.source_layout,
                field.as_ptr(),
                field.len() as i32,
                valid.as_ptr(),
                valid.len() as i32,
            )
        },
        StatusCode::InvalidArgument
    );
    let table = fixture
        .world
        .get_component::<ScriptReferenceTable>(fixture.entity)
        .unwrap();
    let entry = table.get(fixture.source).unwrap();
    let live_targets = entry
        .links()
        .iter()
        .map(|link| link.target())
        .filter(|target| !target.is_null())
        .collect::<Vec<_>>();
    assert!(live_targets.is_empty());
    let revision = table.revision();

    let invalid = collection(&[fixture.rejected.get()]);
    assert_eq!(
        unsafe {
            acacia_script_reference_set_dynamic_field(
                FfiEntity::from(fixture.entity),
                fixture.owner,
                fixture.source.get(),
                TYPE_A,
                fixture.source_layout,
                field.as_ptr(),
                field.len() as i32,
                invalid.as_ptr(),
                invalid.len() as i32,
            )
        },
        StatusCode::InvalidArgument
    );
    let table = fixture
        .world
        .get_component::<ScriptReferenceTable>(fixture.entity)
        .unwrap();
    assert_eq!(table.revision(), revision);
    assert_eq!(
        table
            .get(fixture.source)
            .unwrap()
            .dynamic()
            .get(field)
            .unwrap(),
        &collection(&[])
    );

    let mut required = -1;
    assert_eq!(
        unsafe {
            acacia_script_reference_get_dynamic_field(
                FfiEntity::from(fixture.entity),
                fixture.owner,
                fixture.source.get(),
                TYPE_A,
                fixture.source_layout,
                field.as_ptr(),
                field.len() as i32,
                std::ptr::null_mut(),
                0,
                &mut required,
            )
        },
        StatusCode::Ok
    );
    assert_eq!(required as usize, collection(&[]).len());
    let mut output = vec![0; required as usize];
    assert_eq!(
        unsafe {
            acacia_script_reference_get_dynamic_field(
                FfiEntity::from(fixture.entity),
                fixture.owner,
                fixture.source.get(),
                TYPE_A,
                fixture.source_layout,
                field.as_ptr(),
                field.len() as i32,
                output.as_mut_ptr(),
                output.len() as i32,
                &mut required,
            )
        },
        StatusCode::Ok
    );
    assert_eq!(output, collection(&[]));
}

#[test]
fn registered_component_clone_gets_fresh_owner_and_zero_handles() {
    let fixture = setup_fixture();
    let (mut source_world, entity) = clone_only_world(&fixture);
    source_world
        .get_component_mut::<ScriptReferenceTable>(entity)
        .unwrap()
        .try_install_gc_handle(fixture.target, GCHandle(88))
        .unwrap();
    let original_owner = source_world
        .get_component::<ScriptReferenceTable>(entity)
        .unwrap();
    let original_owner = original_owner.owner().get();
    let mut cloned_world = source_world.snapshot();
    let cloned_table = cloned_world
        .get_component::<ScriptReferenceTable>(entity)
        .unwrap();
    let cloned_owner = cloned_table.owner().get();
    assert_ne!(cloned_owner, original_owner);
    assert_eq!(cloned_table.entity(), None);
    assert_eq!(
        cloned_table.get(fixture.target).unwrap().gc_handle(),
        GCHandle(0)
    );

    let _guard = enter_world_ptr(&mut cloned_world as *mut World).unwrap();
    let mut revision = u64::MAX;
    assert_eq!(
        unsafe {
            acacia_script_reference_get_table_revision(
                FfiEntity::from(entity),
                cloned_owner,
                &mut revision,
            )
        },
        StatusCode::Ok
    );
    assert_eq!(revision, 0);
    assert_eq!(
        cloned_world
            .get_component::<ScriptReferenceTable>(entity)
            .unwrap()
            .entity(),
        Some(entity)
    );
    assert_eq!(
        unsafe {
            acacia_script_reference_get_table_revision(
                FfiEntity::from(entity),
                original_owner,
                &mut revision,
            )
        },
        StatusCode::ReferenceOwnerMismatch
    );
    assert_eq!(revision, 0);
}

fn script_target(world: &World, entity: Entity) -> u64 {
    let component_id = world
        .resource::<ScriptTypeMap>()
        .field_blob_component_id(ScriptTypeId(SCRIPT))
        .unwrap();
    let mut bytes = [0u8; 8];
    assert_eq!(
        unsafe {
            world.get_component_bytes_by_id(entity, component_id, bytes.as_mut_ptr(), bytes.len())
        },
        Some(bytes.len())
    );
    u64::from_le_bytes(bytes)
}

#[test]
fn script_mutation_field_snapshot_is_alias_aware_and_uses_dynamic_defaults() {
    let mut fixture = setup_fixture();
    assert!(fixture
        .world
        .get_component::<DynamicScriptFields>(fixture.entity)
        .is_none());
    let field = b"Targets";
    let mut required = -1;
    let _guard = enter_world_ptr(&mut fixture.world as *mut World).unwrap();
    assert_eq!(
        unsafe {
            acacia_script_reference_get_script_mutation_field(
                FfiEntity::from(fixture.entity),
                SCRIPT_ALIAS,
                field.as_ptr(),
                field.len() as i32,
                std::ptr::null_mut(),
                0,
                &mut required,
            )
        },
        StatusCode::Ok
    );
    assert_eq!(required, 4);
    let mut bytes = vec![0xff; required as usize];
    assert_eq!(
        unsafe {
            acacia_script_reference_get_script_mutation_field(
                FfiEntity::from(fixture.entity),
                SCRIPT,
                field.as_ptr(),
                field.len() as i32,
                bytes.as_mut_ptr(),
                bytes.len() as i32,
                &mut required,
            )
        },
        StatusCode::Ok
    );
    assert_eq!(bytes, collection(&[]));
    assert!(fixture
        .world
        .get_component::<DynamicScriptFields>(fixture.entity)
        .is_none());

    let fixed = b"Target";
    let mut fixed_bytes = [0xff; 8];
    assert_eq!(
        unsafe {
            acacia_script_reference_get_script_mutation_field(
                FfiEntity::from(fixture.entity),
                SCRIPT,
                fixed.as_ptr(),
                fixed.len() as i32,
                fixed_bytes.as_mut_ptr(),
                fixed_bytes.len() as i32,
                &mut required,
            )
        },
        StatusCode::Ok
    );
    assert_eq!(required, 8);
    assert_eq!(fixed_bytes, [0; 8]);
}

#[test]
fn generalized_mutation_adopts_and_exact_rollback_takes_handle() {
    let mut fixture = setup_fixture();
    let name = b"Target";
    let expected = 0u64.to_le_bytes();
    let replacement = 1u64.to_le_bytes();
    let patch = FfiScriptReferenceMutationPatch {
        name_ptr: name.as_ptr(),
        name_len: name.len() as i32,
        expected_ptr: expected.as_ptr(),
        expected_len: expected.len() as i32,
        replacement_ptr: replacement.as_ptr(),
        replacement_len: replacement.len() as i32,
    };
    let fixed = 12.0f32.to_le_bytes();
    let node = FfiScriptReferenceAdoptNode {
        concrete_type_id: TYPE_B,
        fixed_ptr: fixed.as_ptr(),
        fixed_len: fixed.len() as i32,
        dynamic_field_start: 0,
        dynamic_field_count: 0,
    };
    let mut adopted = [empty_adopted()];
    let mut adopted_count = -1;
    let mut token = empty_mutation_token();
    let _guard = enter_world_ptr(&mut fixture.world as *mut World).unwrap();
    assert_eq!(
        unsafe {
            acacia_script_reference_apply_mutation(
                FfiEntity::from(fixture.entity),
                OWNER_KIND_SCRIPT,
                SCRIPT,
                0,
                0,
                &patch,
                1,
                &node,
                1,
                std::ptr::null(),
                0,
                0,
                adopted.as_mut_ptr(),
                1,
                &mut adopted_count,
                &mut token,
            )
        },
        StatusCode::Ok
    );
    assert_eq!(adopted_count, 1);
    assert_eq!(token.node_count, 1);
    assert_eq!(token.first_reference_id, adopted[0].reference_id);
    assert_eq!(token.flags, 0);
    assert_eq!(token.reserved, 0);
    assert_eq!(
        script_target(&fixture.world, fixture.entity),
        adopted[0].reference_id
    );
    fixture
        .world
        .get_component_mut::<ScriptReferenceTable>(fixture.entity)
        .unwrap()
        .try_install_gc_handle(
            ReferenceId::new(adopted[0].reference_id).unwrap(),
            GCHandle(0x1234),
        )
        .unwrap();

    let mut collected_count = -1;
    assert_eq!(
        unsafe {
            acacia_script_reference_rollback_mutation(
                FfiEntity::from(fixture.entity),
                OWNER_KIND_SCRIPT,
                SCRIPT,
                0,
                0,
                &patch,
                1,
                &token,
                std::ptr::null_mut(),
                0,
                &mut collected_count,
            )
        },
        StatusCode::Ok
    );
    assert_eq!(collected_count, 1);
    assert_eq!(
        script_target(&fixture.world, fixture.entity),
        adopted[0].reference_id
    );

    let mut malformed = token;
    malformed.reserved = 1;
    let mut collected = [empty_collected()];
    assert_eq!(
        unsafe {
            acacia_script_reference_rollback_mutation(
                FfiEntity::from(fixture.entity),
                OWNER_KIND_SCRIPT,
                SCRIPT,
                0,
                0,
                &patch,
                1,
                &malformed,
                collected.as_mut_ptr(),
                1,
                &mut collected_count,
            )
        },
        StatusCode::InvalidArgument
    );
    assert_eq!(
        script_target(&fixture.world, fixture.entity),
        adopted[0].reference_id
    );

    assert_eq!(
        unsafe {
            acacia_script_reference_rollback_mutation(
                FfiEntity::from(fixture.entity),
                OWNER_KIND_SCRIPT,
                SCRIPT,
                0,
                0,
                &patch,
                1,
                &token,
                collected.as_mut_ptr(),
                1,
                &mut collected_count,
            )
        },
        StatusCode::Ok
    );
    assert_eq!(script_target(&fixture.world, fixture.entity), 0);
    assert_eq!(collected[0].reference_id, adopted[0].reference_id);
    assert_eq!(collected[0].gc_handle, 0x1234);
}

#[test]
fn zero_node_mutation_never_attaches_and_explicitly_rolls_back_without_table() {
    let mut fixture = setup_fixture();
    assert!(fixture
        .world
        .remove_component::<ScriptReferenceTable>(fixture.entity));
    let name = b"Target";
    let null = 0u64.to_le_bytes();
    let patch = FfiScriptReferenceMutationPatch {
        name_ptr: name.as_ptr(),
        name_len: name.len() as i32,
        expected_ptr: null.as_ptr(),
        expected_len: null.len() as i32,
        replacement_ptr: null.as_ptr(),
        replacement_len: null.len() as i32,
    };
    let mut count = -1;
    let mut token = empty_mutation_token();
    let _guard = enter_world_ptr(&mut fixture.world as *mut World).unwrap();
    assert_eq!(
        unsafe {
            acacia_script_reference_apply_mutation(
                FfiEntity::from(fixture.entity),
                OWNER_KIND_SCRIPT,
                SCRIPT,
                0,
                0,
                &patch,
                1,
                std::ptr::null(),
                0,
                std::ptr::null(),
                0,
                0,
                std::ptr::null_mut(),
                0,
                &mut count,
                &mut token,
            )
        },
        StatusCode::Ok
    );
    assert_eq!(count, 0);
    assert_eq!(token.node_count, 0);
    assert_eq!(token.first_reference_id, 0);
    assert_eq!(token.flags, MUTATION_FLAG_NO_TABLE);
    assert!(token.post_revision > 0);
    assert!(fixture
        .world
        .get_component::<ScriptReferenceTable>(fixture.entity)
        .is_none());
    let mut revision = u64::MAX;
    assert_eq!(
        unsafe {
            acacia_script_reference_get_table_revision(
                FfiEntity::from(fixture.entity),
                token.table_owner_id,
                &mut revision,
            )
        },
        StatusCode::ReferenceNotFound
    );
    let mut dummy = empty_collected();
    for flags in [
        MUTATION_FLAG_CREATED_TABLE | MUTATION_FLAG_NO_TABLE,
        1 << 31,
    ] {
        let mut malformed = token;
        malformed.flags = flags;
        assert_eq!(
            unsafe {
                acacia_script_reference_rollback_mutation(
                    FfiEntity::from(fixture.entity),
                    OWNER_KIND_SCRIPT,
                    SCRIPT,
                    0,
                    0,
                    &patch,
                    1,
                    &malformed,
                    &mut dummy,
                    0,
                    &mut count,
                )
            },
            StatusCode::InvalidArgument
        );
    }

    assert_eq!(
        unsafe {
            acacia_script_reference_rollback_mutation(
                FfiEntity::from(fixture.entity),
                OWNER_KIND_SCRIPT,
                SCRIPT,
                0,
                0,
                &patch,
                1,
                &token,
                std::ptr::null_mut(),
                0,
                &mut count,
            )
        },
        StatusCode::Ok
    );
    assert_eq!(count, 0);
    assert!(fixture
        .world
        .get_component::<ScriptReferenceTable>(fixture.entity)
        .is_none());
    assert_eq!(
        unsafe {
            acacia_script_reference_rollback_mutation(
                FfiEntity::from(fixture.entity),
                OWNER_KIND_SCRIPT,
                SCRIPT,
                0,
                0,
                &patch,
                1,
                &token,
                &mut dummy,
                0,
                &mut count,
            )
        },
        StatusCode::Ok
    );
    assert!(fixture
        .world
        .get_component::<ScriptReferenceTable>(fixture.entity)
        .is_none());
    assert_eq!(script_target(&fixture.world, fixture.entity), 0);
}

#[test]
fn zero_node_reference_owner_mutation_is_exact_and_reversible() {
    let mut fixture = setup_fixture();
    let name = b"Value";
    let expected = 1.0f32.to_le_bytes();
    let replacement = 9.0f32.to_le_bytes();
    let patch = FfiScriptReferenceMutationPatch {
        name_ptr: name.as_ptr(),
        name_len: name.len() as i32,
        expected_ptr: expected.as_ptr(),
        expected_len: expected.len() as i32,
        replacement_ptr: replacement.as_ptr(),
        replacement_len: replacement.len() as i32,
    };
    let mut count = -1;
    let mut token = empty_mutation_token();
    let _guard = enter_world_ptr(&mut fixture.world as *mut World).unwrap();
    assert_eq!(
        unsafe {
            acacia_script_reference_apply_mutation(
                FfiEntity::from(fixture.entity),
                OWNER_KIND_REFERENCE,
                TYPE_B,
                fixture.owner,
                fixture.target.get(),
                &patch,
                1,
                std::ptr::null(),
                0,
                std::ptr::null(),
                0,
                0,
                std::ptr::null_mut(),
                0,
                &mut count,
                &mut token,
            )
        },
        StatusCode::Ok
    );
    assert_eq!(
        fixture
            .world
            .get_component::<ScriptReferenceTable>(fixture.entity)
            .unwrap()
            .get(fixture.target)
            .unwrap()
            .fixed(),
        &replacement
    );
    let mut dummy = empty_collected();
    assert_eq!(
        unsafe {
            acacia_script_reference_rollback_mutation(
                FfiEntity::from(fixture.entity),
                OWNER_KIND_REFERENCE,
                TYPE_B,
                fixture.owner,
                fixture.target.get(),
                &patch,
                1,
                &token,
                &mut dummy,
                0,
                &mut count,
            )
        },
        StatusCode::Ok
    );
    assert_eq!(
        fixture
            .world
            .get_component::<ScriptReferenceTable>(fixture.entity)
            .unwrap()
            .get(fixture.target)
            .unwrap()
            .fixed(),
        &expected
    );
}

#[test]
fn generalized_mutation_rejects_stale_order_contract_and_cross_owner_atomically() {
    let mut fixture = setup_fixture();
    let target_name = b"Target";
    let targets_name = b"Targets";
    let null = 0u64.to_le_bytes();
    let local = 1u64.to_le_bytes();
    let empty = collection(&[]);
    let one_local = collection(&[1]);
    let fixed_patch = FfiScriptReferenceMutationPatch {
        name_ptr: target_name.as_ptr(),
        name_len: target_name.len() as i32,
        expected_ptr: null.as_ptr(),
        expected_len: null.len() as i32,
        replacement_ptr: local.as_ptr(),
        replacement_len: local.len() as i32,
    };
    let dynamic_patch = FfiScriptReferenceMutationPatch {
        name_ptr: targets_name.as_ptr(),
        name_len: targets_name.len() as i32,
        expected_ptr: empty.as_ptr(),
        expected_len: empty.len() as i32,
        replacement_ptr: one_local.as_ptr(),
        replacement_len: one_local.len() as i32,
    };
    let rejected_fixed = 4.0f32.to_le_bytes();
    let rejected_node = FfiScriptReferenceAdoptNode {
        concrete_type_id: TYPE_C,
        fixed_ptr: rejected_fixed.as_ptr(),
        fixed_len: rejected_fixed.len() as i32,
        dynamic_field_start: 0,
        dynamic_field_count: 0,
    };
    let before_revision = fixture
        .world
        .get_component::<ScriptReferenceTable>(fixture.entity)
        .unwrap()
        .revision();
    let before_len = fixture
        .world
        .get_component::<ScriptReferenceTable>(fixture.entity)
        .unwrap()
        .len();
    let mut adopted = [empty_adopted()];
    let mut count = -1;
    let mut token = empty_mutation_token();
    let _guard = enter_world_ptr(&mut fixture.world as *mut World).unwrap();

    assert_eq!(
        unsafe {
            acacia_script_reference_apply_mutation(
                FfiEntity::from(fixture.entity),
                OWNER_KIND_SCRIPT,
                SCRIPT,
                0,
                0,
                &dynamic_patch,
                1,
                &rejected_node,
                1,
                std::ptr::null(),
                0,
                0,
                adopted.as_mut_ptr(),
                1,
                &mut count,
                &mut token,
            )
        },
        StatusCode::ReferenceContractMismatch
    );
    assert_eq!(script_target(&fixture.world, fixture.entity), 0);
    let table = fixture
        .world
        .get_component::<ScriptReferenceTable>(fixture.entity)
        .unwrap();
    assert_eq!(table.revision(), before_revision);
    assert_eq!(table.len(), before_len);
    assert_eq!(token, empty_mutation_token());

    let reversed = [dynamic_patch, fixed_patch];
    assert_eq!(
        unsafe {
            acacia_script_reference_apply_mutation(
                FfiEntity::from(fixture.entity),
                OWNER_KIND_SCRIPT,
                SCRIPT,
                0,
                0,
                reversed.as_ptr(),
                2,
                std::ptr::null(),
                0,
                std::ptr::null(),
                0,
                0,
                std::ptr::null_mut(),
                0,
                &mut count,
                &mut token,
            )
        },
        StatusCode::InvalidArgument
    );

    let stale_expected = 99u64.to_le_bytes();
    let stale = FfiScriptReferenceMutationPatch {
        expected_ptr: stale_expected.as_ptr(),
        ..fixed_patch
    };
    assert_eq!(
        unsafe {
            acacia_script_reference_apply_mutation(
                FfiEntity::from(fixture.entity),
                OWNER_KIND_SCRIPT,
                SCRIPT,
                0,
                0,
                &stale,
                1,
                std::ptr::null(),
                0,
                std::ptr::null(),
                0,
                0,
                std::ptr::null_mut(),
                0,
                &mut count,
                &mut token,
            )
        },
        StatusCode::InvalidArgument
    );

    let other_owner =
        ScriptReferenceTable::new(FieldMapResource::from_metadata(metadata()).reference_schema())
            .owner()
            .get();
    let external = (acacia_scripting_core::DETACHED_REFERENCE_EXTERNAL_FLAG | fixture.target.get())
        .to_le_bytes();
    let cross_owner = FfiScriptReferenceMutationPatch {
        replacement_ptr: external.as_ptr(),
        ..fixed_patch
    };
    assert_eq!(
        unsafe {
            acacia_script_reference_apply_mutation(
                FfiEntity::from(fixture.entity),
                OWNER_KIND_SCRIPT,
                SCRIPT,
                0,
                0,
                &cross_owner,
                1,
                std::ptr::null(),
                0,
                std::ptr::null(),
                0,
                other_owner,
                std::ptr::null_mut(),
                0,
                &mut count,
                &mut token,
            )
        },
        StatusCode::ReferenceOwnerMismatch
    );
    assert_eq!(script_target(&fixture.world, fixture.entity), 0);
}

#[test]
fn generic_dynamic_writes_cannot_bypass_reference_mutation() {
    let mut fixture = setup_fixture();
    let name = b"Targets";
    let bytes = collection(&[fixture.target.get()]);
    let _guard = enter_world_ptr(&mut fixture.world as *mut World).unwrap();
    assert_eq!(
        unsafe {
            super::super::fields::acacia_script_set_dynamic_field(
                FfiEntity::from(fixture.entity),
                ScriptTypeId(SCRIPT).into(),
                name.as_ptr(),
                name.len() as i32,
                0,
                bytes.as_ptr(),
                bytes.len() as i32,
            )
        },
        StatusCode::InvalidArgument
    );
    assert!(fixture
        .world
        .get_component::<DynamicScriptFields>(fixture.entity)
        .is_none());
}

#[test]
fn collection_derives_fixed_and_dynamic_roots_from_attached_scripts() {
    let mut fixture = setup_fixture();
    let field = b"Target";
    let _guard = enter_world_ptr(&mut fixture.world as *mut World).unwrap();
    let dynamic_target = fixture
        .world
        .get_component_mut::<ScriptReferenceTable>(fixture.entity)
        .unwrap()
        .create(TYPE_B)
        .unwrap();
    let expected = 0u64.to_le_bytes();
    let replacement = (acacia_scripting_core::DETACHED_REFERENCE_EXTERNAL_FLAG
        | fixture.target.get())
    .to_le_bytes();
    let patch = FfiScriptReferenceMutationPatch {
        name_ptr: field.as_ptr(),
        name_len: field.len() as i32,
        expected_ptr: expected.as_ptr(),
        expected_len: expected.len() as i32,
        replacement_ptr: replacement.as_ptr(),
        replacement_len: replacement.len() as i32,
    };
    let mut mutation_count = -1;
    let mut token = empty_mutation_token();
    assert_eq!(
        unsafe {
            acacia_script_reference_apply_mutation(
                FfiEntity::from(fixture.entity),
                OWNER_KIND_SCRIPT,
                SCRIPT,
                0,
                0,
                &patch,
                1,
                std::ptr::null(),
                0,
                std::ptr::null(),
                0,
                fixture.owner,
                std::ptr::null_mut(),
                0,
                &mut mutation_count,
                &mut token,
            )
        },
        StatusCode::Ok
    );
    let mut dynamic_payload = 1i32.to_le_bytes().to_vec();
    dynamic_payload.extend_from_slice(&dynamic_target.get().to_le_bytes());
    let mut dynamic = DynamicScriptFields::default();
    dynamic.set(
        SCRIPT,
        "Targets".to_owned(),
        DynamicFieldValue::binary(dynamic_payload),
    );
    fixture
        .world
        .register_clonable_component::<DynamicScriptFields>("DynamicScriptFields");
    fixture.world.add_component(fixture.entity, dynamic);
    let table = fixture
        .world
        .get_component_mut::<ScriptReferenceTable>(fixture.entity)
        .unwrap();
    table
        .try_install_gc_handle(fixture.source, GCHandle(101))
        .unwrap();
    table
        .try_install_gc_handle(fixture.target, GCHandle(102))
        .unwrap();
    table
        .try_install_gc_handle(fixture.rejected, GCHandle(103))
        .unwrap();
    table
        .try_install_gc_handle(dynamic_target, GCHandle(104))
        .unwrap();

    let mut count = 0;
    assert_eq!(
        unsafe {
            acacia_script_reference_collect(
                FfiEntity::from(fixture.entity),
                fixture.owner,
                std::ptr::null_mut(),
                0,
                &mut count,
            )
        },
        StatusCode::Ok
    );
    assert_eq!(count, 2);
    let mut collected = [empty_collected(), empty_collected()];
    assert_eq!(
        unsafe {
            acacia_script_reference_collect(
                FfiEntity::from(fixture.entity),
                fixture.owner,
                collected.as_mut_ptr(),
                2,
                &mut count,
            )
        },
        StatusCode::Ok
    );
    assert_eq!(collected[0].reference_id, fixture.source.get());
    assert_eq!(collected[0].gc_handle, 101);
    assert_eq!(collected[1].reference_id, fixture.rejected.get());
    assert_eq!(collected[1].gc_handle, 103);
    let table = fixture
        .world
        .get_component::<ScriptReferenceTable>(fixture.entity)
        .unwrap();
    assert!(table.get(fixture.target).is_some());
    assert!(table.get(fixture.rejected).is_none());
    assert!(table.get(dynamic_target).is_some());
}

#[test]
fn collection_refuses_an_attached_script_missing_authoritative_metadata() {
    let mut fixture = setup_fixture();
    let slot_component = ComponentTypeId::of::<ScriptSlot>();
    fixture.world.resource_mut::<ScriptTypeMap>().register(
        ScriptTypeId(0xdead),
        "Game.UnmappedScript".to_owned(),
        CallbackMask::NONE,
        slot_component,
    );
    let original_len = fixture
        .world
        .get_component::<ScriptReferenceTable>(fixture.entity)
        .unwrap()
        .len();
    let _guard = enter_world_ptr(&mut fixture.world as *mut World).unwrap();
    let mut count = -1;

    assert_eq!(
        unsafe {
            acacia_script_reference_collect(
                FfiEntity::from(fixture.entity),
                fixture.owner,
                std::ptr::null_mut(),
                0,
                &mut count,
            )
        },
        StatusCode::InternalError
    );
    assert_eq!(count, 0);
    assert_eq!(
        fixture
            .world
            .get_component::<ScriptReferenceTable>(fixture.entity)
            .unwrap()
            .len(),
        original_len
    );
}

#[test]
fn despawn_removes_table_before_draining_every_nonzero_handle() {
    let _serial = LIFECYCLE_TEST_LOCK.lock().unwrap();
    LIFECYCLE_RECORDS.lock().unwrap().clear();
    LIFECYCLE_RESOLVE_STATUS.store(u32::MAX, Ordering::SeqCst);
    let mut fixture = setup_fixture();
    let table = fixture
        .world
        .get_component_mut::<ScriptReferenceTable>(fixture.entity)
        .unwrap();
    table
        .try_install_gc_handle(fixture.source, GCHandle(701))
        .unwrap();
    table
        .try_install_gc_handle(fixture.target, GCHandle(702))
        .unwrap();
    install_reference_lifecycle_dispatcher(&mut fixture.world);

    assert!(fixture.world.despawn(fixture.entity));
    let records = LIFECYCLE_RECORDS.lock().unwrap().clone();
    assert_eq!(records.len(), 2);
    assert_eq!(records[0].gc_handle, 701);
    assert_eq!(records[1].gc_handle, 702);
    assert_eq!(
        LIFECYCLE_RESOLVE_STATUS.load(Ordering::SeqCst),
        StatusCode::ReferenceNotFound as u32
    );
}

#[test]
fn cloned_table_never_double_drains_source_handles() {
    let _serial = LIFECYCLE_TEST_LOCK.lock().unwrap();
    LIFECYCLE_RECORDS.lock().unwrap().clear();
    let fixture = setup_fixture();
    let (mut source_world, entity) = clone_only_world(&fixture);
    source_world
        .get_component_mut::<ScriptReferenceTable>(entity)
        .unwrap()
        .try_install_gc_handle(fixture.target, GCHandle(811))
        .unwrap();
    let mut clone = source_world.snapshot();
    install_reference_lifecycle_dispatcher(&mut clone);
    install_reference_lifecycle_dispatcher(&mut source_world);

    assert!(clone.despawn(entity));
    assert!(LIFECYCLE_RECORDS.lock().unwrap().is_empty());
    assert!(source_world.despawn(entity));
    let records = LIFECYCLE_RECORDS.lock().unwrap().clone();
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].gc_handle, 811);
}

#[test]
fn reload_drain_zeros_handles_once_without_removing_table() {
    let _serial = LIFECYCLE_TEST_LOCK.lock().unwrap();
    LIFECYCLE_RECORDS.lock().unwrap().clear();
    LIFECYCLE_RESOLVE_STATUS.store(u32::MAX, Ordering::SeqCst);
    let mut fixture = setup_fixture();
    fixture
        .world
        .get_component_mut::<ScriptReferenceTable>(fixture.entity)
        .unwrap()
        .try_install_gc_handle(fixture.target, GCHandle(901))
        .unwrap();
    let mut dispatcher = ScriptDispatcher::new();
    dispatcher.on_references_collected = Some(capture_collected_references);
    fixture.world.insert_resource(dispatcher);
    let _guard = enter_world_ptr(&mut fixture.world as *mut World).unwrap();

    assert_eq!(
        acacia_scripting_core::script_teardown::drain_all_reference_handles(&mut fixture.world),
        1
    );
    assert_eq!(
        acacia_scripting_core::script_teardown::drain_all_reference_handles(&mut fixture.world),
        0
    );
    let records = LIFECYCLE_RECORDS.lock().unwrap().clone();
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].gc_handle, 901);
    assert_eq!(LIFECYCLE_RESOLVE_STATUS.load(Ordering::SeqCst), 0);
    let table = fixture
        .world
        .get_component::<ScriptReferenceTable>(fixture.entity)
        .unwrap();
    assert_eq!(table.get(fixture.target).unwrap().gc_handle(), GCHandle(0));
}

#[test]
fn reload_drain_is_fatal_only_after_native_handles_are_zeroed() {
    let _serial = LIFECYCLE_TEST_LOCK.lock().unwrap();
    let mut fixture = setup_fixture();
    fixture
        .world
        .get_component_mut::<ScriptReferenceTable>(fixture.entity)
        .unwrap()
        .try_install_gc_handle(fixture.target, GCHandle(902))
        .unwrap();
    let mut dispatcher = ScriptDispatcher::new();
    dispatcher.on_references_collected = Some(reject_collected_references);
    fixture.world.insert_resource(dispatcher);
    let _guard = enter_world_ptr(&mut fixture.world as *mut World).unwrap();

    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        acacia_scripting_core::script_teardown::drain_all_reference_handles(&mut fixture.world)
    }));
    assert!(result.is_err());
    let table = fixture
        .world
        .get_component::<ScriptReferenceTable>(fixture.entity)
        .unwrap();
    assert_eq!(table.get(fixture.target).unwrap().gc_handle(), GCHandle(0));
}
