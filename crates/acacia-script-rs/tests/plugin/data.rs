//! End-to-end contract for `#[data]`: manifest registration, field metadata and
//! defaults, lifecycle thunks, and expansion hygiene.

use std::alloc::{alloc, dealloc, Layout};
use std::mem::{align_of, size_of};

use acacia_core::{Asset, AssetRef};
use acacia_script_rs::__private::{AuthoredScriptFields, DeserializeFields};
use acacia_script_rs::{data, DataRecord, FieldKind, NativeDataRegistry, ScriptTypeId};
use acacia_scripting_core::{decode_fields, encode_fields, AuthoredValue};

use super::{_acacia_scripts, derived};

#[data]
#[derive(Debug, PartialEq)]
struct WeaponStats {
    #[field]
    damage: f32,
    #[field]
    title: String,
    #[field]
    critical: bool,
    #[field]
    levels: Vec<u32>,
    internal_revision: u8,
}

impl Default for WeaponStats {
    fn default() -> Self {
        Self {
            damage: 12.5,
            title: "starter".to_string(),
            critical: true,
            levels: vec![2, 5],
            internal_revision: 7,
        }
    }
}

#[data]
#[derive(Default)]
struct WeaponLoadout {
    #[field]
    stats: AssetRef<WeaponStats>,
}

#[data]
#[derive(Default)]
struct EmptyData;

// These author-owned support names deliberately match the macro runtime's
// names. The expansion must resolve its own fully qualified definitions.
struct FieldMeta;

fn field_meta() -> FieldMeta {
    FieldMeta
}

#[data]
#[derive(Default)]
struct ShadowedData {
    #[field]
    count: u32,
}

fn data_records() -> &'static [DataRecord] {
    // SAFETY: `_acacia_scripts` returns a pointer to the macro's `'static`
    // manifest. A positive data count carries a valid pointer to that many
    // records.
    let manifest = unsafe { &*_acacia_scripts() };
    assert_eq!(manifest.data_record_count, 4);
    assert!(!manifest.data_records.is_null());
    unsafe { core::slice::from_raw_parts(manifest.data_records, manifest.data_record_count) }
}

fn data_record(ty: &str) -> &'static DataRecord {
    let expected = derived(ty);
    data_records()
        .iter()
        .find(|record| record.name == expected)
        .unwrap_or_else(|| panic!("data record `{expected}` must be registered"))
}

fn native_data_registry() -> NativeDataRegistry {
    // SAFETY: the exported getter returns the macro's process-lifetime manifest;
    // every data record span and thunk remains valid for the registry's lifetime.
    let manifest = unsafe { &*_acacia_scripts() };
    let mut registry = NativeDataRegistry::new();
    // SAFETY: the macro-emitted data section satisfies the plugin ABI contract.
    unsafe { registry.register_manifest(manifest) }.expect("data records must register");
    registry
}

#[test]
fn data_manifest_carries_derived_name_layout_and_fields() {
    let record = data_record("WeaponStats");
    assert_eq!(record.name, derived("WeaponStats"));
    assert_eq!(record.size, size_of::<WeaponStats>());
    assert_eq!(record.align, align_of::<WeaponStats>());

    let fields: Vec<(&str, FieldKind, bool)> = record
        .fields
        .iter()
        .map(|field| (field.name, field.kind, field.list))
        .collect();
    assert_eq!(
        fields,
        [
            ("damage", FieldKind::F32, false),
            ("title", FieldKind::String, false),
            ("critical", FieldKind::Bool, false),
            ("levels", FieldKind::U32, true),
        ]
    );
}

#[test]
fn data_macro_manifest_round_trips_through_the_native_registry() {
    let registry = native_data_registry();
    assert_eq!(registry.len(), 4);
    let id = ScriptTypeId::from_name(&derived("WeaponStats"));
    let entry = registry.get(id).expect("WeaponStats must be registered");
    let raw = data_record("WeaponStats");

    assert_eq!(entry.name().as_str(), derived("WeaponStats"));
    assert_eq!(entry.type_id(), id);
    assert_eq!(entry.size(), size_of::<WeaponStats>());
    assert_eq!(entry.align(), align_of::<WeaponStats>());
    assert!(std::ptr::fn_addr_eq(entry.construct(), raw.construct));
    assert!(std::ptr::fn_addr_eq(
        entry.drop_in_place(),
        raw.drop_in_place
    ));
    assert!(std::ptr::fn_addr_eq(entry.deserialize(), raw.deserialize));
    assert_eq!(
        entry
            .fields()
            .iter()
            .map(|field| (
                field.name.as_str(),
                field.kind,
                field.list,
                field.default.as_ref()
            ))
            .collect::<Vec<_>>(),
        [
            (
                "damage",
                FieldKind::F32,
                false,
                Some(&AuthoredValue::Float(12.5))
            ),
            (
                "title",
                FieldKind::String,
                false,
                Some(&AuthoredValue::Str("starter".to_owned()))
            ),
            (
                "critical",
                FieldKind::Bool,
                false,
                Some(&AuthoredValue::Bool(true))
            ),
            (
                "levels",
                FieldKind::U32,
                true,
                Some(&AuthoredValue::Array(vec![
                    AuthoredValue::Integer(2),
                    AuthoredValue::Integer(5),
                ]))
            ),
        ]
    );
}

#[test]
fn every_registered_data_type_uses_its_catalog_id_as_asset_type_name() {
    let registry = native_data_registry();

    for entry in registry.iter() {
        let asset_type_name = if entry.type_id() == ScriptTypeId::from_name(&derived("WeaponStats"))
        {
            <WeaponStats as Asset>::TYPE_NAME
        } else if entry.type_id() == ScriptTypeId::from_name(&derived("WeaponLoadout")) {
            <WeaponLoadout as Asset>::TYPE_NAME
        } else if entry.type_id() == ScriptTypeId::from_name(&derived("EmptyData")) {
            <EmptyData as Asset>::TYPE_NAME
        } else if entry.type_id() == ScriptTypeId::from_name(&derived("ShadowedData")) {
            <ShadowedData as Asset>::TYPE_NAME
        } else {
            panic!(
                "registered data type `{}` has no Asset::TYPE_NAME pin",
                entry.name().as_str()
            );
        };
        let catalog_id = entry.catalog_id();
        assert_eq!(asset_type_name, catalog_id);
    }

    assert_eq!(<WeaponStats as Asset>::TYPE_NAME, "plugin.weaponstats");
}

#[test]
fn data_asset_ref_field_carries_target_type_through_manifest_and_registry() {
    const AUTHORED_UUID: &str = "2f3f590b-74c7-468a-8c65-e230bf4772a6";

    let record = data_record("WeaponLoadout");
    let fields = record.fields;
    assert_eq!(fields.len(), 1);
    assert_eq!(fields[0].name, "stats");
    assert_eq!(fields[0].kind, FieldKind::AssetRef);
    assert!(!fields[0].list);
    assert_eq!(fields[0].asset_type, Some(WeaponStats::TYPE_NAME));

    let registry = native_data_registry();
    let entry = registry
        .get(ScriptTypeId::from_name(&derived("WeaponLoadout")))
        .expect("WeaponLoadout must be registered");
    assert_eq!(
        entry.fields()[0].asset_type.as_deref(),
        Some(WeaponStats::TYPE_NAME)
    );

    let payload = encode_fields(&[(
        "stats".to_owned(),
        AuthoredValue::Str(AUTHORED_UUID.to_owned()),
    )]);
    let authored =
        AuthoredScriptFields::parse(&payload).expect("authored asset reference must parse");
    let mut value = WeaponLoadout::default();
    value
        .acacia_deserialize_fields(&authored)
        .expect("authored asset reference must deserialize");

    assert_eq!(value.stats.uuid().to_string(), AUTHORED_UUID);
}

#[test]
fn data_defaults_blob_matches_default_values() {
    let record = data_record("WeaponStats");
    assert!(!record.field_defaults.is_empty());
    let defaults =
        decode_fields(record.field_defaults).expect("macro defaults must be valid field TLV");
    let value = WeaponStats::default();
    assert_eq!(
        defaults,
        [
            (
                "damage".to_string(),
                AuthoredValue::Float(f64::from(value.damage)),
            ),
            ("title".to_string(), AuthoredValue::Str(value.title)),
            ("critical".to_string(), AuthoredValue::Bool(value.critical)),
            (
                "levels".to_string(),
                AuthoredValue::Array(
                    value
                        .levels
                        .into_iter()
                        .map(|level| AuthoredValue::Integer(i64::from(level)))
                        .collect(),
                ),
            ),
        ]
    );
}

#[test]
fn fieldless_data_has_empty_metadata_and_defaults() {
    let record = data_record("EmptyData");
    assert!(record.fields.is_empty());
    assert!(record.field_defaults.is_empty());
}

#[test]
fn data_construct_and_deserialize_thunks_round_trip() {
    let record = data_record("WeaponStats");
    let layout = Layout::from_size_align(record.size, record.align).unwrap();
    let payload = encode_fields(&[
        ("damage".to_string(), AuthoredValue::Float(99.25)),
        (
            "title".to_string(),
            AuthoredValue::Str("legendary".to_string()),
        ),
        ("critical".to_string(), AuthoredValue::Bool(false)),
        (
            "levels".to_string(),
            AuthoredValue::Array(vec![AuthoredValue::Integer(8), AuthoredValue::Integer(13)]),
        ),
    ]);

    // SAFETY: storage uses the data record's own size and alignment. Construct
    // initializes a WeaponStats, deserialize receives a valid TLV span, drop
    // tears the value down exactly once, and only then is the storage freed.
    unsafe {
        let storage = alloc(layout);
        assert!(!storage.is_null());
        (record.construct)(storage.cast());
        let value = &mut *storage.cast::<WeaponStats>();
        assert_eq!(*value, WeaponStats::default());

        let status = (record.deserialize)(storage.cast(), payload.as_ptr(), payload.len());
        assert!(status.is_ok());
        assert_eq!(value.damage, 99.25);
        assert_eq!(value.title, "legendary");
        assert!(!value.critical);
        assert_eq!(value.levels, [8, 13]);
        assert_eq!(value.internal_revision, 7);

        (record.drop_in_place)(storage.cast());
        dealloc(storage, layout);
    }
}

#[test]
fn data_expansion_is_hygienic_against_support_names() {
    let _author_support_value = field_meta();
    let record = data_record("ShadowedData");
    let fields = record.fields;
    assert_eq!(fields.len(), 1);
    assert_eq!(fields[0].name, "count");
    assert_eq!(fields[0].kind, FieldKind::U32);
}
