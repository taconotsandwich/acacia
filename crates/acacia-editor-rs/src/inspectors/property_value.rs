use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The typed value read and written by the Inspector's property routes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum PropertyValue {
    Null,
    Bool {
        #[serde(rename = "boolValue")]
        value: bool,
    },
    Int64 {
        #[serde(rename = "int64Value")]
        value: i64,
    },
    Double {
        #[serde(rename = "doubleValue")]
        value: f64,
    },
    String {
        #[serde(rename = "textValue")]
        value: String,
    },
    Vector2 {
        #[serde(rename = "vector2Value")]
        value: [f64; 2],
    },
    Vector3 {
        #[serde(rename = "vector3Value")]
        value: [f64; 3],
    },
    Vector4 {
        #[serde(rename = "vector4Value")]
        value: [f64; 4],
    },
    Quaternion {
        #[serde(rename = "quaternionValue")]
        value: [f64; 4],
    },
    Color {
        #[serde(rename = "colorValue")]
        value: [f64; 4],
    },
    Node {
        #[serde(rename = "nodeValue")]
        value: String,
        #[serde(rename = "typeName", default, skip_serializing_if = "Option::is_none")]
        type_name: Option<String>,
    },
    Asset {
        #[serde(rename = "assetValue")]
        value: String,
        #[serde(rename = "typeName", default, skip_serializing_if = "Option::is_none")]
        type_name: Option<String>,
    },
    Enum {
        #[serde(rename = "textValue")]
        value: String,
        #[serde(rename = "typeName", default, skip_serializing_if = "Option::is_none")]
        type_name: Option<String>,
    },
    Array {
        items: Vec<PropertyValue>,
    },
    Table {
        fields: BTreeMap<String, PropertyValue>,
    },
}
