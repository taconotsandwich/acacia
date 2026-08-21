use core::mem::{align_of, size_of, MaybeUninit};

use acacia_scripting_core::authored_fields::AuthoredScriptFields;

use super::*;
use crate::abi::{ConstructThunk, DataRecord, DeserializeThunk, DropThunk};

#[derive(Debug, PartialEq)]
struct WeaponData {
    damage: u32,
    title: String,
}

impl Default for WeaponData {
    fn default() -> Self {
        Self {
            damage: 11,
            title: "starter".to_owned(),
        }
    }
}

unsafe extern "C" fn data_construct(dst: *mut c_void) {
    dst.cast::<WeaponData>().write(WeaponData::default());
}

unsafe extern "C" fn data_drop(inst: *mut c_void) {
    core::ptr::drop_in_place(inst.cast::<WeaponData>());
}

unsafe extern "C" fn data_deserialize(
    inst: *mut c_void,
    payload: *const u8,
    payload_len: usize,
) -> DeserializeStatus {
    if payload_len == 0 {
        return DeserializeStatus::OK;
    }
    if payload.is_null() {
        return DeserializeStatus::INVALID_PAYLOAD;
    }
    let bytes = core::slice::from_raw_parts(payload, payload_len);
    let Ok(fields) = AuthoredScriptFields::parse(bytes) else {
        return DeserializeStatus::INVALID_PAYLOAD;
    };
    let Ok(damage) = fields.read_u32("damage") else {
        return DeserializeStatus::FIELD_TYPE_MISMATCH;
    };
    let Ok(title) = fields.read_string("title") else {
        return DeserializeStatus::FIELD_TYPE_MISMATCH;
    };
    let value = &mut *inst.cast::<WeaponData>();
    if let Some(damage) = damage {
        value.damage = damage;
    }
    if let Some(title) = title {
        value.title = title;
    }
    DeserializeStatus::OK
}

fn data_record(name: &'static str, fields: &[FieldMeta], defaults: &[u8]) -> DataRecord {
    DataRecord {
        name_ptr: name.as_ptr(),
        name_len: name.len(),
        size: size_of::<WeaponData>(),
        align: align_of::<WeaponData>(),
        construct: data_construct,
        drop_in_place: data_drop,
        deserialize: data_deserialize,
        fields: fields.as_ptr(),
        field_count: fields.len(),
        field_defaults: defaults.as_ptr(),
        field_defaults_len: defaults.len(),
    }
}

fn data_manifest(records: &[DataRecord]) -> ScriptManifest {
    native_manifest(&[], records)
}

fn native_manifest(scripts: &[ScriptRecord], data: &[DataRecord]) -> ScriptManifest {
    ScriptManifest {
        abi_revision: SCRIPT_ABI_REVISION,
        record_count: scripts.len(),
        records: scripts.as_ptr(),
        data_record_count: data.len(),
        data_records: data.as_ptr(),
    }
}

fn field_metadata() -> [FieldMeta; 2] {
    const DAMAGE: &str = "damage";
    const TITLE: &str = "title";
    [
        FieldMeta {
            name_ptr: DAMAGE.as_ptr(),
            name_len: DAMAGE.len(),
            asset_type_ptr: core::ptr::null(),
            asset_type_len: 0,
            kind: FieldKind::U32 as u32,
            flags: 0,
        },
        FieldMeta {
            name_ptr: TITLE.as_ptr(),
            name_len: TITLE.len(),
            asset_type_ptr: core::ptr::null(),
            asset_type_len: 0,
            kind: FieldKind::String as u32,
            flags: 0,
        },
    ]
}

fn default_payload() -> Vec<u8> {
    encode_fields(&[
        ("damage".to_owned(), AuthoredValue::Integer(11)),
        ("title".to_owned(), AuthoredValue::Str("starter".to_owned())),
    ])
}

#[test]
fn data_manifest_round_trips_layout_thunks_fields_and_defaults() {
    let fields = field_metadata();
    let defaults = default_payload();
    let records = [data_record("test_game::WeaponData", &fields, &defaults)];
    let manifest = data_manifest(&records);
    let mut registry = NativeDataRegistry::new();

    // SAFETY: all record spans remain live for the call and the thunks describe
    // WeaponData storage exactly.
    unsafe { registry.register_manifest(&manifest) }.expect("data manifest should register");

    let id = ScriptTypeId::from_name("test_game::WeaponData");
    assert_eq!(registry.len(), 1);
    assert!(!registry.is_empty());
    assert!(registry.contains(id));
    assert_eq!(registry.iter().count(), 1);
    let entry = registry.get(id).expect("data entry should be present");
    assert_eq!(entry.name().as_str(), "test_game::WeaponData");
    assert_eq!(entry.type_id(), id);
    assert_eq!(entry.size(), size_of::<WeaponData>());
    assert_eq!(entry.align(), align_of::<WeaponData>());
    let construct: ConstructThunk = data_construct;
    let drop_in_place: DropThunk = data_drop;
    let deserialize: DeserializeThunk = data_deserialize;
    assert!(core::ptr::fn_addr_eq(entry.construct(), construct));
    assert!(core::ptr::fn_addr_eq(entry.drop_in_place(), drop_in_place));
    assert!(core::ptr::fn_addr_eq(entry.deserialize(), deserialize));
    assert_eq!(
        entry.fields(),
        [
            ScriptFieldInfo {
                name: "damage".to_owned(),
                kind: FieldKind::U32,
                asset_type: None,
                list: false,
                default: Some(AuthoredValue::Integer(11)),
            },
            ScriptFieldInfo {
                name: "title".to_owned(),
                kind: FieldKind::String,
                asset_type: None,
                list: false,
                default: Some(AuthoredValue::Str("starter".to_owned())),
            },
        ]
    );
}

#[test]
fn data_catalog_id_preserves_crate_and_lowercases_type_ident() {
    let records = [
        data_record("mygame::settings", &[], &[]),
        data_record("mygame::WeaponStatsV2", &[], &[]),
    ];
    let manifest = data_manifest(&records);
    let mut registry = NativeDataRegistry::new();

    // SAFETY: both records and their name spans remain live for the call.
    unsafe { registry.register_manifest(&manifest) }.unwrap();

    let settings = registry
        .get(ScriptTypeId::from_name("mygame::settings"))
        .unwrap();
    let weapon = registry
        .get(ScriptTypeId::from_name("mygame::WeaponStatsV2"))
        .unwrap();
    assert_eq!(settings.catalog_id(), "mygame.settings");
    assert_eq!(weapon.catalog_id(), "mygame.weaponstatsv2");
}

#[test]
fn registered_data_construct_and_deserialize_thunks_work_on_real_storage() {
    let records = [data_record("test_game::WeaponData", &[], &[])];
    let manifest = data_manifest(&records);
    let mut registry = NativeDataRegistry::new();
    // SAFETY: the record and its name remain live for the call.
    unsafe { registry.register_manifest(&manifest) }.unwrap();
    let entry = registry
        .get(ScriptTypeId::from_name("test_game::WeaponData"))
        .unwrap();
    let payload = encode_fields(&[
        ("damage".to_owned(), AuthoredValue::Integer(99)),
        (
            "title".to_owned(),
            AuthoredValue::Str("legendary".to_owned()),
        ),
    ]);
    let mut storage = MaybeUninit::<WeaponData>::uninit();

    // SAFETY: storage has WeaponData's size and alignment. Construct initializes
    // it, deserialize receives a valid payload, and drop runs exactly once.
    unsafe {
        let ptr = storage.as_mut_ptr().cast::<c_void>();
        (entry.construct())(ptr);
        assert_eq!(&*storage.as_ptr(), &WeaponData::default());
        let status = (entry.deserialize())(ptr, payload.as_ptr(), payload.len());
        assert_eq!(status, DeserializeStatus::OK);
        assert_eq!(
            &*storage.as_ptr(),
            &WeaponData {
                damage: 99,
                title: "legendary".to_owned(),
            }
        );
        (entry.drop_in_place())(ptr);
    }
}

#[test]
fn data_abi_revision_mismatch_is_specific_and_preserves_registry() {
    let records = [data_record("test_game::ExistingData", &[], &[])];
    let valid = data_manifest(&records);
    let mut registry = NativeDataRegistry::new();
    // SAFETY: the valid record remains live for the call.
    unsafe { registry.register_manifest(&valid) }.unwrap();
    let before = registry.len();
    let invalid = ScriptManifest {
        abi_revision: u32::MAX,
        ..ScriptManifest::EMPTY
    };

    // SAFETY: no manifest section is dereferenced after the revision mismatch.
    let error = unsafe { registry.register_manifest(&invalid) }.unwrap_err();
    assert_eq!(
        error,
        RegistryError::AbiRevisionMismatch {
            expected: SCRIPT_ABI_REVISION,
            found: u32::MAX,
        }
    );
    assert_eq!(registry.len(), before);
}

#[test]
fn null_data_records_pointer_is_specific_and_preserves_registry() {
    let records = [data_record("test_game::ExistingData", &[], &[])];
    let valid = data_manifest(&records);
    let mut registry = NativeDataRegistry::new();
    // SAFETY: the valid record remains live for the call.
    unsafe { registry.register_manifest(&valid) }.unwrap();
    let invalid = ScriptManifest {
        abi_revision: SCRIPT_ABI_REVISION,
        record_count: 0,
        records: core::ptr::null(),
        data_record_count: 1,
        data_records: core::ptr::null(),
    };

    // SAFETY: the null data pointer is rejected before dereference.
    let error = unsafe { registry.register_manifest(&invalid) }.unwrap_err();
    assert_eq!(
        error,
        RegistryError::MalformedManifest {
            reason: "data_record_count > 0 but data_records pointer is null".to_owned(),
        }
    );
    assert_eq!(registry.len(), 1);
}

#[test]
fn duplicate_data_type_is_specific_and_stages_nothing() {
    let records = [
        data_record("test_game::WeaponData", &[], &[]),
        data_record("test_game::WeaponData", &[], &[]),
    ];
    let manifest = data_manifest(&records);
    let mut registry = NativeDataRegistry::new();

    // SAFETY: both records and their name spans remain live for the call.
    let error = unsafe { registry.register_manifest(&manifest) }.unwrap_err();
    let id = ScriptTypeId::from_name("test_game::WeaponData");
    assert_eq!(
        error,
        RegistryError::DuplicateDataType {
            id,
            first: "test_game::WeaponData".to_owned(),
            second: "test_game::WeaponData".to_owned(),
        }
    );
    assert!(registry.is_empty());
    let message = error.to_string();
    assert!(message.contains("data types"), "{message}");
    assert!(message.contains(&id.0.to_string()), "{message}");
}

#[test]
fn cross_kind_collision_rejects_data_after_script_without_mutation() {
    let scripts_records = [bare_record("test_game::Shared")];
    let scripts_manifest = native_manifest(&scripts_records, &[]);
    let mut scripts = NativeScriptRegistry::new();
    let mut data = NativeDataRegistry::new();
    // SAFETY: the script record remains live and satisfies its ABI contract.
    unsafe { register_native_manifest(&mut scripts, &mut data, &scripts_manifest, None) }.unwrap();

    let data_records = [data_record("test_game::Shared", &[], &[])];
    let data_manifest = native_manifest(&[], &data_records);
    // SAFETY: the data record remains live and satisfies its ABI contract.
    let error = unsafe { register_native_manifest(&mut scripts, &mut data, &data_manifest, None) }
        .unwrap_err();
    assert_cross_kind_error(&error);
    assert_eq!(scripts.len(), 1);
    assert!(data.is_empty());
}

#[test]
fn cross_kind_collision_rejects_script_after_data_without_mutation() {
    let data_records = [data_record("test_game::Shared", &[], &[])];
    let data_manifest = native_manifest(&[], &data_records);
    let mut scripts = NativeScriptRegistry::new();
    let mut data = NativeDataRegistry::new();
    // SAFETY: the data record remains live and satisfies its ABI contract.
    unsafe { register_native_manifest(&mut scripts, &mut data, &data_manifest, None) }.unwrap();

    let script_records = [bare_record("test_game::Shared")];
    let script_manifest = native_manifest(&script_records, &[]);
    // SAFETY: the script record remains live and satisfies its ABI contract.
    let error =
        unsafe { register_native_manifest(&mut scripts, &mut data, &script_manifest, None) }
            .unwrap_err();
    assert_cross_kind_error(&error);
    assert!(scripts.is_empty());
    assert_eq!(data.len(), 1);
}

fn assert_cross_kind_error(error: &RegistryError) {
    let id = ScriptTypeId::from_name("test_game::Shared");
    assert_eq!(
        error,
        &RegistryError::CrossKindCollision {
            id,
            script_name: "test_game::Shared".to_owned(),
            data_name: "test_game::Shared".to_owned(),
        }
    );
    let message = error.to_string();
    assert!(message.contains("Rust script"), "{message}");
    assert!(message.contains("Rust data type"), "{message}");
    assert!(message.contains(&id.0.to_string()), "{message}");
}
