use core::mem::{align_of, size_of};

use acacia_script_fields::authored_fields::AuthoredScriptFields;

use super::*;
use crate::registry::records::DataRecord;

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

fn data_construct() -> Box<dyn core::any::Any + Send + Sync> {
    Box::new(WeaponData::default())
}

fn data_deserialize(inst: &mut dyn core::any::Any, payload: &[u8]) -> DeserializeStatus {
    if payload.is_empty() {
        return DeserializeStatus::OK;
    }
    let bytes = payload;
    let Ok(fields) = AuthoredScriptFields::parse(bytes) else {
        return DeserializeStatus::INVALID_PAYLOAD;
    };
    let Ok(damage) = fields.read_u32("damage") else {
        return DeserializeStatus::FIELD_TYPE_MISMATCH;
    };
    let Ok(title) = fields.read_string("title") else {
        return DeserializeStatus::FIELD_TYPE_MISMATCH;
    };
    let Some(value) = inst.downcast_mut::<WeaponData>() else {
        return DeserializeStatus::INSTANCE_TYPE_MISMATCH;
    };
    if let Some(damage) = damage {
        value.damage = damage;
    }
    if let Some(title) = title {
        value.title = title;
    }
    DeserializeStatus::OK
}

fn data_record(name: &'static str, fields: &'static [FieldMeta], field_defaults: &'static [u8]) -> DataRecord {
    DataRecord {
        name,
        size: size_of::<WeaponData>(),
        align: align_of::<WeaponData>(),
        construct: data_construct,
        deserialize: data_deserialize,
        fields,
        field_defaults,
    }
}

static FIELD_METADATA: [FieldMeta; 2] = [
    FieldMeta {
        replication: acacia_script_fields::ReplicationPolicy::NONE,
        name: "damage",
        asset_type: None,
        kind: FieldKind::U32,
        container: FieldContainer::Single,
        attributes: &[],
        former_names: &[],
        children: &[],
        variants: &[],
    },
    FieldMeta {
        replication: acacia_script_fields::ReplicationPolicy::NONE,
        name: "title",
        asset_type: None,
        kind: FieldKind::String,
        container: FieldContainer::Single,
        attributes: &[],
        former_names: &[],
        children: &[],
        variants: &[],
    },
];

/// The defaults blob as the `'static` bytes a record borrows - leaked here for
/// the same reason the derive leaks its own.
fn default_payload() -> &'static [u8] {
    Vec::leak(
        acacia_binary::binary_value::encode_table(&acacia_binary::Table::from([
            ("damage".to_owned(), Value::Integer(11)),
            ("title".to_owned(), Value::String("starter".to_owned())),
        ]))
        .unwrap(),
    )
}

#[test]
fn data_records_round_trip_layout_fields_and_defaults() {
    let records = [data_record("test_game::WeaponData", &FIELD_METADATA, default_payload())];
    let mut registry = NativeDataRegistry::new();
    registry
        .register_records(&records)
        .expect("data records should register");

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
    assert_eq!(
        entry.fields(),
        [
            ScriptFieldInfo {
                replication: acacia_script_fields::ReplicationPolicy::NONE,
                name: "damage".to_owned(),
                kind: FieldKind::U32,
                asset_type: None,
                container: FieldContainer::Single,
                default: Some(Value::Integer(11)),
                attributes: &[],
                former_names: &[],
                children: Vec::new(),
                variants: &[],
            },
            ScriptFieldInfo {
                replication: acacia_script_fields::ReplicationPolicy::NONE,
                name: "title".to_owned(),
                kind: FieldKind::String,
                asset_type: None,
                container: FieldContainer::Single,
                default: Some(Value::String("starter".to_owned())),
                attributes: &[],
                former_names: &[],
                children: Vec::new(),
                variants: &[],
            },
        ]
    );
}

#[test]
fn a_data_name_is_derived_or_a_dotted_managed_name() {
    let records = [
        data_record("mygame::WeaponStatsV2", &[], &[]),
        data_record("Game.Items.Weapon", &[], &[]),
    ];
    let mut registry = NativeDataRegistry::new();
    registry.register_records(&records).unwrap();

    for name in ["mygame::WeaponStatsV2", "Game.Items.Weapon"] {
        let entry = registry.get(ScriptTypeId::from_name(name)).unwrap();
        assert_eq!(entry.name().as_str(), name);
    }

    let header = |name: &str| registry.get(ScriptTypeId::from_name(name)).unwrap().header().to_owned();
    assert_eq!(header("Game.Items.Weapon"), "Weapon");
    assert_eq!(header("mygame::WeaponStatsV2"), "mygame::WeaponStatsV2");

    for name in ["Game..Weapon", "Game.1Weapon", "Weapon", "a::b::C"] {
        let records = [data_record(name, &[], &[])];
        assert!(
            NativeDataRegistry::new().register_records(&records).is_err(),
            "`{name}` must not register"
        );
    }
}

#[test]
fn registered_data_construct_and_deserialize_thunks_work_on_real_storage() {
    let records = [data_record("test_game::WeaponData", &[], &[])];
    let mut registry = NativeDataRegistry::new();
    registry.register_records(&records).unwrap();
    let entry = registry.get(ScriptTypeId::from_name("test_game::WeaponData")).unwrap();
    let payload = acacia_binary::binary_value::encode_table(&acacia_binary::Table::from([
        ("damage".to_owned(), Value::Integer(99)),
        ("title".to_owned(), Value::String("legendary".to_owned())),
    ]))
    .unwrap();
    let mut instance = (entry.construct())();
    assert_eq!(instance.downcast_ref::<WeaponData>().unwrap(), &WeaponData::default());
    let status = (entry.deserialize())(instance.as_mut(), &payload);
    assert_eq!(status, DeserializeStatus::OK);
    assert_eq!(
        instance.downcast_ref::<WeaponData>().unwrap(),
        &WeaponData {
            damage: 99,
            title: "legendary".to_owned()
        }
    );
}

#[test]
fn duplicate_data_type_is_specific_and_stages_nothing() {
    let records = [
        data_record("test_game::WeaponData", &[], &[]),
        data_record("test_game::WeaponData", &[], &[]),
    ];
    let mut registry = NativeDataRegistry::new();
    let error = registry.register_records(&records).unwrap_err();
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
    assert!(message.contains(&id.value().to_string()), "{message}");
}

#[test]
fn cross_kind_collision_rejects_data_after_script_without_mutation() {
    let script_records = [bare_record("test_game::Shared")];
    let mut scripts = NativeScriptRegistry::new();
    let mut data = NativeDataRegistry::new();
    register_native_records(&mut scripts, &mut data, &script_records, &[], None).unwrap();

    let data_records = [data_record("test_game::Shared", &[], &[])];
    let error = register_native_records(&mut scripts, &mut data, &[], &data_records, None).unwrap_err();
    assert_cross_kind_error(&error);
    assert_eq!(scripts.len(), 1);
    assert!(data.is_empty());
}

#[test]
fn cross_kind_collision_rejects_script_after_data_without_mutation() {
    let data_records = [data_record("test_game::Shared", &[], &[])];
    let mut scripts = NativeScriptRegistry::new();
    let mut data = NativeDataRegistry::new();
    register_native_records(&mut scripts, &mut data, &[], &data_records, None).unwrap();

    let script_records = [bare_record("test_game::Shared")];
    let error = register_native_records(&mut scripts, &mut data, &script_records, &[], None).unwrap_err();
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
    assert!(message.contains(&id.value().to_string()), "{message}");
}
