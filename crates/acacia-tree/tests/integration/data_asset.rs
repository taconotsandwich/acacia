//! The managed data-asset fixtures: a payload is the asset's tree plus a root `type` key that
//! names the asset, and it reads Strict.

use crate::support::fixture;
use crate::tree_object;
use acacia_binary::binary_value::decode_table;
use acacia_tree::{Table, Value};

/// The managed `AtlasGrid`.
#[derive(Debug, PartialEq)]
struct AtlasGrid {
    columns: i32,
    rows: i32,
    uv_inset: f32,
}

impl Default for AtlasGrid {
    fn default() -> Self {
        Self {
            columns: 1,
            rows: 1,
            uv_inset: 0.0,
        }
    }
}

tree_object!(
    AtlasGrid,
    "Acacia.Engine.Tests.AtlasGrid",
    [columns, rows, uv_inset]
);

/// The managed `BlockRecord`.
#[derive(Debug, Default, PartialEq)]
struct BlockRecord {
    id: i32,
    label: String,
}

tree_object!(BlockRecord, "Acacia.Engine.Tests.BlockRecord", [id, label]);

/// The managed `NestedDataAsset : AcaciaData`.
#[derive(Debug, Default, PartialEq)]
struct NestedDataAsset {
    atlas: Option<AtlasGrid>,
    blocks: Option<Vec<BlockRecord>>,
    name: String,
    weights: Vec<f32>,
}

tree_object!(
    NestedDataAsset,
    "Acacia.Engine.Tests.NestedDataAsset",
    [atlas, blocks, name, weights]
);

/// The asset's fields and the name its root `type` gives.
fn payload(name: &str) -> (String, Table) {
    let mut table = decode_table(&fixture(name)).expect("decodes");
    let Some(Value::String(type_name)) = table.remove("type") else {
        panic!("{name} names its type");
    };
    (type_name, table)
}

fn sample() -> NestedDataAsset {
    NestedDataAsset {
        atlas: Some(AtlasGrid {
            columns: 4,
            rows: 2,
            uv_inset: 0.125,
        }),
        blocks: Some(vec![
            BlockRecord {
                id: 1,
                label: String::from("dirt"),
            },
            BlockRecord {
                id: 2,
                label: String::from("stone"),
            },
        ]),
        name: String::from("grid"),
        weights: vec![0.5, 1.0],
    }
}

#[test]
fn a_data_asset_payload_reads_strict_and_writes_the_csharp_fixture() {
    let (type_name, fields) = payload("data_asset.aval");
    assert_eq!(type_name, "NestedDataAsset");
    let loaded: NestedDataAsset = acacia_tree::read_data_asset(&fields).expect("reads");
    assert_eq!(loaded, sample());

    let mut written = acacia_tree::write_table(&mut sample()).expect("writes");
    written.insert(String::from("type"), Value::String(type_name));
    let bytes = acacia_binary::binary_value::encode_table(&written).expect("encodes");
    assert_eq!(bytes, fixture("data_asset.aval"));
}

#[test]
fn a_data_asset_rejects_an_unknown_key() {
    let (type_name, fields) = payload("data_asset_unknown_key.invalid.aval");
    assert_eq!(type_name, "NestedDataAsset");
    let error = acacia_tree::read_data_asset::<NestedDataAsset>(&fields).expect_err("unknown key");
    assert_eq!(
        (error.path(), error.detail()),
        ("native_only", "unknown key.")
    );
}
