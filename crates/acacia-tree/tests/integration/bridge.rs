//! Serde types through the bridge against the native codecs and a C#-written fixture: the
//! same bytes both ways.

use crate::support::fixture;
use crate::{bridged_object, tree_object};
use acacia_binary::binary_value::{decode_table, encode_table};
use acacia_core::{Quaternion, Vector2, Vector2Int, Vector3};
use acacia_tree::{LoadMode, Value};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// A serde mirror of the managed `AtlasGrid`.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct SerdeAtlas {
    columns: i32,
    rows: i32,
    uv_inset: f32,
}

/// A serde mirror of the managed `BlockRecord`.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct SerdeBlock {
    id: i32,
    label: String,
}

/// The managed `NestedDataAsset`, every field a serde type.
#[derive(Debug, Default, PartialEq)]
struct SerdeDataAsset {
    atlas: Option<SerdeAtlas>,
    blocks: Option<Vec<SerdeBlock>>,
    name: String,
    weights: Vec<f32>,
}

bridged_object!(
    SerdeDataAsset,
    "Acacia.Engine.Tests.NestedDataAsset",
    [atlas, blocks, name, weights]
);

fn data_asset_sample() -> SerdeDataAsset {
    SerdeDataAsset {
        atlas: Some(SerdeAtlas {
            columns: 4,
            rows: 2,
            uv_inset: 0.125,
        }),
        blocks: Some(vec![
            SerdeBlock {
                id: 1,
                label: String::from("dirt"),
            },
            SerdeBlock {
                id: 2,
                label: String::from("stone"),
            },
        ]),
        name: String::from("grid"),
        weights: vec![0.5, 1.0],
    }
}

#[test]
fn serde_mirrors_read_and_write_the_csharp_data_asset() {
    let mut fields = decode_table(&fixture("data_asset.aval")).expect("decodes");
    let type_name = fields.remove("type").expect("names its type");
    let loaded: SerdeDataAsset = acacia_tree::read_data_asset(&fields).expect("reads");
    assert_eq!(loaded, data_asset_sample());

    let mut written = acacia_tree::write_table(&mut data_asset_sample()).expect("writes");
    written.insert(String::from("type"), type_name);
    assert_eq!(encode_table(&written).expect("encodes"), fixture("data_asset.aval"));
}

#[test]
fn a_serde_mirror_rejects_the_csharp_unknown_key() {
    let mut fields = decode_table(&fixture("data_asset_unknown_key.invalid.aval")).expect("decodes");
    fields.remove("type");
    let error = acacia_tree::read_data_asset::<SerdeDataAsset>(&fields).expect_err("unknown");
    assert_eq!(error.to_string(), "native_only: unknown key.");
}

/// Engine leaves with serde impls of their own.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct SerdeLeaves {
    cell: Vector2Int,
    count: u64,
    id: Uuid,
    letter: char,
    maybe: Option<i32>,
    position: Vector3,
    rotation: Quaternion,
    size: Vector2,
}

/// The same fields through the native codecs.
#[derive(Debug, Default, PartialEq)]
struct NativeLeaves {
    cell: Vector2Int,
    count: u64,
    id: Uuid,
    letter: char,
    maybe: Option<i32>,
    position: Vector3,
    rotation: Quaternion,
    size: Vector2,
}

tree_object!(
    NativeLeaves,
    "Bridge.NativeLeaves",
    [cell, count, id, letter, maybe, position, rotation, size]
);

#[derive(Debug, Default, PartialEq)]
struct NativeHolder {
    value: NativeLeaves,
}

tree_object!(NativeHolder, "Bridge.Holder", [value]);

#[derive(Debug, PartialEq)]
struct SerdeHolder {
    value: SerdeLeaves,
}

impl Default for SerdeHolder {
    fn default() -> Self {
        Self {
            value: SerdeLeaves {
                cell: Vector2Int::ZERO,
                count: 0,
                id: Uuid::nil(),
                letter: 'a',
                maybe: None,
                position: Vector3::ZERO,
                rotation: Quaternion::IDENTITY,
                size: Vector2::ZERO,
            },
        }
    }
}

bridged_object!(SerdeHolder, "Bridge.Holder", [value]);

const ID: &str = "0f8fad5b-d9cb-469f-a165-70867728950e";

#[test]
fn engine_leaves_write_the_same_bytes_through_serde() {
    let id = Uuid::parse_str(ID).expect("uuid");
    let rotation = Quaternion::new(0.0, 0.6, 0.0, 0.8);
    let mut native = NativeHolder {
        value: NativeLeaves {
            cell: Vector2Int::new(-3, 7),
            count: u64::MAX,
            id,
            letter: 'é',
            maybe: Some(5),
            position: Vector3::new(1.5, -2.0, 0.25),
            rotation,
            size: Vector2::new(8.0, 4.5),
        },
    };
    let mut bridged = SerdeHolder {
        value: SerdeLeaves {
            cell: Vector2Int::new(-3, 7),
            count: u64::MAX,
            id,
            letter: 'é',
            maybe: Some(5),
            position: Vector3::new(1.5, -2.0, 0.25),
            rotation,
            size: Vector2::new(8.0, 4.5),
        },
    };
    let bytes = acacia_tree::write(&mut native).expect("native");
    assert_eq!(acacia_tree::write(&mut bridged).expect("serde"), bytes);

    let table = decode_table(&bytes).expect("decodes");
    let Some(Value::Table(value)) = table.get("value") else {
        panic!("value is a table");
    };
    assert_eq!(value.get("count"), Some(&Value::Integer(-1)));
    assert_eq!(value.get("id"), Some(&Value::String(String::from(ID))));

    let read: SerdeHolder = acacia_tree::read(&bytes, LoadMode::Strict).expect("reads");
    assert_eq!(read, bridged);
    native.value.maybe = None;
    bridged.value.maybe = None;
    assert_eq!(
        acacia_tree::write(&mut bridged).expect("serde"),
        acacia_tree::write(&mut native).expect("native")
    );
}

#[test]
fn serde_map_keys_and_seq_size_hint_match_data_model() {
    use std::collections::BTreeMap;

    #[derive(Debug, Default, PartialEq)]
    struct I64MapHolder {
        map: BTreeMap<i64, i32>,
    }
    bridged_object!(I64MapHolder, "Tests.I64MapHolder", [map]);

    let mut i64_holder = I64MapHolder {
        map: BTreeMap::from([(-42_i64, 7_i32)]),
    };
    let root = acacia_tree::write_table(&mut i64_holder).expect("writes");
    let Some(Value::Table(table)) = root.get("map") else {
        panic!("expected table");
    };
    assert_eq!(table.get("-42"), Some(&Value::Integer(7)));
    assert_eq!(table.len(), 1);

    #[derive(Debug, Default, PartialEq)]
    struct NoneMapHolder {
        map: BTreeMap<Option<i32>, i32>,
    }
    bridged_object!(NoneMapHolder, "Tests.NoneMapHolder", [map]);

    let mut none_holder = NoneMapHolder {
        map: BTreeMap::from([(None, 1)]),
    };
    assert!(acacia_tree::write_table(&mut none_holder).is_err());

    #[derive(Debug, Default, PartialEq, Serialize)]
    struct HintedSeq {
        items: Vec<i32>,
    }

    impl<'de> Deserialize<'de> for HintedSeq {
        fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
            struct SeqVisitor;
            impl<'v> serde::de::Visitor<'v> for SeqVisitor {
                type Value = HintedSeq;
                fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                    f.write_str("a sequence")
                }
                fn visit_seq<A: serde::de::SeqAccess<'v>>(self, mut seq: A) -> Result<HintedSeq, A::Error> {
                    assert_eq!(seq.size_hint(), Some(3));
                    let mut items = Vec::new();
                    while let Some(elem) = seq.next_element()? {
                        items.push(elem);
                    }
                    Ok(HintedSeq { items })
                }
            }
            deserializer.deserialize_seq(SeqVisitor)
        }
    }

    #[derive(Debug, Default, PartialEq)]
    struct HintHolder {
        seq: HintedSeq,
    }
    bridged_object!(HintHolder, "Tests.HintHolder", [seq]);

    let mut writer_table = acacia_tree::Table::new();
    writer_table.insert(
        String::from("seq"),
        Value::Array(vec![Value::Integer(10), Value::Integer(20), Value::Integer(30)]),
    );
    let bytes = encode_table(&writer_table).expect("encodes");
    let parsed: HintHolder = acacia_tree::read(&bytes, LoadMode::Strict).expect("reads seq");
    assert_eq!(parsed.seq.items, vec![10, 20, 30]);
}
