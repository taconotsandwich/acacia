//! End-to-end contract for `#[data]`: record registration, field metadata and
//! defaults, lifecycle thunks, and expansion hygiene.

use std::mem::{align_of, size_of};
use std::sync::OnceLock;

use acacia_binary::binary_value::{decode_table, encode_table};
use acacia_binary::{Table, Value};
use acacia_core::{Asset, AssetRef};
use acacia_script_rs::__private::{AuthoredScriptFields, DATA_RECORD_BUILDERS, DeserializeFields};
use acacia_script_rs::tree::{self, TreeObject};
use acacia_script_rs::{
    DataRecord, FieldContainer, FieldKind, NativeDataRegistry, ScriptTypeId, data,
};

use super::derived;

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

// Named after the managed data class whose `.acaciadata` files it shares.
#[data(name = "Game.Items.Sword")]
#[derive(Debug, Default, PartialEq)]
struct Sword {
    #[field]
    damage: f32,
    #[field(formerly_named("label"))]
    title: String,
}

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

/// The `#[data]` records this test binary linked in, built once and kept for
/// the process so the borrowed slice matches what the registry sees.
fn data_records() -> &'static [DataRecord] {
    static RECORDS: OnceLock<Vec<DataRecord>> = OnceLock::new();
    let records =
        RECORDS.get_or_init(|| DATA_RECORD_BUILDERS.iter().map(|build| build()).collect());
    assert_eq!(records.len(), 5);
    records
}

fn data_record(ty: &str) -> &'static DataRecord {
    let expected = if ty.contains('.') {
        ty.to_owned()
    } else {
        derived(ty)
    };
    data_records()
        .iter()
        .find(|record| record.name == expected)
        .unwrap_or_else(|| panic!("data record `{expected}` must be registered"))
}

fn native_data_registry() -> NativeDataRegistry {
    let mut registry = NativeDataRegistry::new();
    registry
        .register_records(data_records())
        .expect("data records must register");
    registry
}

#[test]
fn a_data_record_carries_derived_name_layout_and_fields() {
    let record = data_record("WeaponStats");
    assert_eq!(record.name, derived("WeaponStats"));
    assert_eq!(record.size, size_of::<WeaponStats>());
    assert_eq!(record.align, align_of::<WeaponStats>());

    let fields: Vec<(&str, FieldKind, bool)> = record
        .fields
        .iter()
        .map(|field| {
            (
                field.name,
                field.kind,
                field.container == FieldContainer::List,
            )
        })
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
fn the_data_macro_records_round_trip_through_the_native_registry() {
    let registry = native_data_registry();
    assert_eq!(registry.len(), 5);
    let id = ScriptTypeId::from_name(&derived("WeaponStats"));
    let entry = registry.get(id).expect("WeaponStats must be registered");
    let raw = data_record("WeaponStats");

    assert_eq!(entry.name().as_str(), derived("WeaponStats"));
    assert_eq!(entry.type_id(), id);
    assert_eq!(entry.size(), size_of::<WeaponStats>());
    assert_eq!(entry.align(), align_of::<WeaponStats>());
    assert!(std::ptr::fn_addr_eq(entry.construct(), raw.construct));
    assert!(std::ptr::fn_addr_eq(entry.deserialize(), raw.deserialize));
    assert_eq!(
        entry
            .fields()
            .iter()
            .map(|field| (
                field.name.as_str(),
                field.kind,
                field.container == FieldContainer::List,
                field.default.as_ref()
            ))
            .collect::<Vec<_>>(),
        [
            ("damage", FieldKind::F32, false, Some(&Value::Float(12.5))),
            (
                "title",
                FieldKind::String,
                false,
                Some(&Value::String("starter".to_owned()))
            ),
            (
                "critical",
                FieldKind::Bool,
                false,
                Some(&Value::Boolean(true))
            ),
            (
                "levels",
                FieldKind::U32,
                true,
                Some(&Value::Array(vec![Value::Integer(2), Value::Integer(5),]))
            ),
        ]
    );
}

#[test]
fn every_registered_data_type_names_its_assets_by_its_simple_name() {
    let registry = native_data_registry();

    for entry in registry.iter() {
        let name = entry.name().as_str();
        let asset_type_name = if name == derived("WeaponStats") {
            <WeaponStats as Asset>::TYPE_NAME
        } else if name == derived("WeaponLoadout") {
            <WeaponLoadout as Asset>::TYPE_NAME
        } else if name == derived("EmptyData") {
            <EmptyData as Asset>::TYPE_NAME
        } else if name == derived("ShadowedData") {
            <ShadowedData as Asset>::TYPE_NAME
        } else if name == "Game.Items.Sword" {
            <Sword as Asset>::TYPE_NAME
        } else {
            panic!("registered data type `{name}` has no Asset::TYPE_NAME pin");
        };
        assert_eq!(asset_type_name, tree::simple_name(name));
        assert_eq!(entry.type_id(), ScriptTypeId::from_name(name));
    }

    assert_eq!(<WeaponStats as Asset>::TYPE_NAME, derived("WeaponStats"));
    assert_eq!(<Sword as Asset>::TYPE_NAME, "Sword");
    assert_eq!(<Sword as TreeObject>::NAME, "Game.Items.Sword");
}

/// A named data type reads the tree a managed data class of the same name reads:
/// Strict, a left-out key keeps the default, and a former key still lands.
#[test]
fn a_named_data_type_reads_its_payload_with_the_managed_rules() {
    let sword: Sword = tree::read_data_asset(&Table::from([
        ("damage".to_owned(), Value::Float(30.5)),
        ("label".to_owned(), Value::String("old blade".to_owned())),
    ]))
    .unwrap();
    assert_eq!(
        sword,
        Sword {
            damage: 30.5,
            title: "old blade".to_owned(),
        }
    );

    let kept: Sword = tree::read_data_asset(&Table::new()).unwrap();
    assert_eq!(kept, Sword::default());

    let error =
        tree::read_data_asset::<Sword>(&Table::from([("bogus".to_owned(), Value::Integer(1))]))
            .unwrap_err();
    assert!(error.to_string().contains("bogus"), "{error}");
}

#[test]
fn data_asset_ref_field_carries_target_type_through_record_and_registry() {
    const AUTHORED_UUID: &str = "2f3f590b-74c7-468a-8c65-e230bf4772a6";

    let record = data_record("WeaponLoadout");
    let fields = record.fields;
    assert_eq!(fields.len(), 1);
    assert_eq!(fields[0].name, "stats");
    assert_eq!(fields[0].kind, FieldKind::AssetRef);
    assert_eq!(fields[0].container, FieldContainer::Single);
    assert_eq!(fields[0].asset_type, Some(WeaponStats::TYPE_NAME));

    let registry = native_data_registry();
    let entry = registry
        .get(ScriptTypeId::from_name(&derived("WeaponLoadout")))
        .expect("WeaponLoadout must be registered");
    assert_eq!(
        entry.fields()[0].asset_type.as_deref(),
        Some(WeaponStats::TYPE_NAME)
    );

    let payload = encode_table(&Table::from([(
        "stats".to_owned(),
        Value::String(AUTHORED_UUID.to_owned()),
    )]))
    .unwrap();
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
        decode_table(record.field_defaults).expect("macro defaults must be a valid AVAL table");
    let value = WeaponStats::default();
    assert_eq!(
        defaults,
        Table::from([
            ("damage".to_string(), Value::Float(f64::from(value.damage)),),
            ("title".to_string(), Value::String(value.title)),
            ("critical".to_string(), Value::Boolean(value.critical)),
            (
                "levels".to_string(),
                Value::Array(
                    value
                        .levels
                        .into_iter()
                        .map(|level| Value::Integer(i64::from(level)))
                        .collect(),
                ),
            ),
        ])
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
    let payload = encode_table(&Table::from([
        ("damage".to_string(), Value::Float(99.25)),
        ("title".to_string(), Value::String("legendary".to_string())),
        ("critical".to_string(), Value::Boolean(false)),
        (
            "levels".to_string(),
            Value::Array(vec![Value::Integer(8), Value::Integer(13)]),
        ),
    ]))
    .unwrap();

    let mut instance = (record.construct)();
    assert_eq!(
        instance.downcast_ref::<WeaponStats>().unwrap(),
        &WeaponStats::default()
    );
    let status = (record.deserialize)(instance.as_mut(), &payload);
    assert!(status.is_ok());
    let value = instance.downcast_ref::<WeaponStats>().unwrap();
    assert_eq!(value.damage, 99.25);
    assert_eq!(value.title, "legendary");
    assert!(!value.critical);
    assert_eq!(value.levels, [8, 13]);
    assert_eq!(value.internal_revision, 7);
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
