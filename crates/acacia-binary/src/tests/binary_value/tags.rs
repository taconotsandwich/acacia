//! Pins every `AVAL` tag constant and gives each tag its own shared
//! `{ "v": value }` fixture (`testdata/serialization/aval/tag_<name>.aval`),
//! so the C# cross-check in
//! `dotnet/Acacia/Engine/Tests/SerializationGoldenTests.Tags.cs` names the tag
//! that disagrees.

use super::golden::{assert_fixture, table, text};
use super::*;
use crate::Value;
use alloc::borrow::ToOwned;
use alloc::vec;

/// One `{ "v": value }` fixture per tag. The value tag sits at byte 16: header
/// (6), table tag (1), entry count (4), key length (4), key `v` (1).
const TAG_OFFSET: usize = 16;

fn tag_cases() -> Vec<(&'static str, u8, Value)> {
    vec![
        ("string", TAG_STRING, text("s")),
        ("integer", TAG_INTEGER, Value::Integer(7)),
        ("float", TAG_FLOAT, Value::Float(0.5)),
        ("boolean", TAG_BOOLEAN, Value::Boolean(true)),
        (
            "datetime",
            TAG_DATETIME,
            Value::Datetime("1979-05-27T07:32:00Z".to_owned()),
        ),
        ("array", TAG_ARRAY, Value::Array(vec![Value::Integer(1)])),
        (
            "table",
            TAG_TABLE,
            table(vec![("k", Value::Boolean(false))]),
        ),
    ]
}

#[test]
fn tag_constants_have_their_pinned_values() {
    let pinned: [(&str, u8, u8); 7] = [
        ("string", TAG_STRING, 0),
        ("integer", TAG_INTEGER, 1),
        ("float", TAG_FLOAT, 2),
        ("boolean", TAG_BOOLEAN, 3),
        ("datetime", TAG_DATETIME, 4),
        ("array", TAG_ARRAY, 5),
        ("table", TAG_TABLE, 6),
    ];
    for (name, actual, expected) in pinned {
        assert_eq!(actual, expected, "TAG_{} moved", name.to_uppercase());
    }
}

#[test]
fn every_tag_has_a_shared_fixture() {
    for (name, tag, value) in tag_cases() {
        let fixture_name = format!("tag_{name}.aval");
        let root = table(vec![("v", value)]);
        let fixture = assert_fixture(&fixture_name, &encode(&root).unwrap());
        assert_eq!(
            fixture[TAG_OFFSET],
            tag,
            "tag {name}: fixture byte {} disagrees with TAG_{}",
            fixture[TAG_OFFSET],
            name.to_uppercase()
        );
        assert_eq!(decode(&fixture).unwrap(), root, "tag {name}");
    }
}
