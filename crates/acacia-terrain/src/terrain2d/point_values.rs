use acacia_api_desc as desc;
use acacia_binary::{Table, Value};
use acacia_node::node_component::group_key;
use acacia_node::{DescriptorField, DescriptorFieldGroup, NodeError};
use glam::Vec2;

use super::{ShapePoint, ShapeTangentMode};

pub(super) struct PointValues;

impl DescriptorFieldGroup for PointValues {
    type Value = Vec<ShapePoint>;

    fn group_fields(field: &str, _display: &str) -> Vec<desc::FieldDescriptor> {
        let mut fields: Vec<_> = [
            "PositionX",
            "PositionY",
            "LeftTangentX",
            "LeftTangentY",
            "RightTangentX",
            "RightTangentY",
            "Height",
        ]
        .into_iter()
        .map(|name| desc::field_descriptor!(name, name, desc::FieldType::F32))
        .collect();
        fields.extend([
            desc::field_descriptor!(
                "Mode",
                "Mode",
                desc::enum_field_type!(vec!["Linear".into(), "Continuous".into(), "Broken".into()]),
            ),
            desc::field_descriptor!("SpriteVariant", "Sprite Variant", desc::FieldType::I32),
            desc::field_descriptor!("Corner", "Corner", desc::FieldType::Bool),
        ]);
        #[cfg(feature = "authoring")]
        for field in &mut fields {
            field.default_value = match field.name.as_str() {
                "Height" => Some(desc::DescriptorValue::new(1.0)),
                "Corner" => Some(desc::DescriptorValue::new(true)),
                _ => None,
            };
        }
        vec![desc::field_descriptor!(
            field,
            _display,
            desc::FieldType::Array {
                element: Box::new(desc::FieldType::Table { fields }),
            },
        )]
    }

    fn encode_group(points: &Self::Value, field: &str, table: &mut Table) {
        table.insert(
            field.into(),
            Value::Array(points.iter().map(encode_point).collect()),
        );
    }

    fn decode_group(component: &str, field: &str, table: &Table) -> Result<Self::Value, NodeError> {
        let Some(value) = table.get(field) else {
            return Ok(Vec::new());
        };
        let values = value.as_array().ok_or_else(|| {
            acacia_node::node_component::field_error(component, field, "must be an array")
        })?;
        values
            .iter()
            .map(|value| decode_point(component, field, value))
            .collect()
    }
}

fn encode_point(point: &ShapePoint) -> Value {
    let mut table = Table::new();
    for (prefix, vector) in [
        ("Position", point.position),
        ("LeftTangent", point.left_tangent),
        ("RightTangent", point.right_tangent),
    ] {
        table.insert(format!("{prefix}X"), vector.x.encode_field());
        table.insert(format!("{prefix}Y"), vector.y.encode_field());
    }
    let mode = match point.mode {
        ShapeTangentMode::Linear => "Linear",
        ShapeTangentMode::Continuous => "Continuous",
        ShapeTangentMode::Broken => "Broken",
    };
    table.insert("Mode".into(), Value::String(mode.into()));
    table.insert("Height".into(), point.height.encode_field());
    table.insert("SpriteVariant".into(), point.sprite_variant.encode_field());
    table.insert("Corner".into(), point.corner.encode_field());
    Value::Table(table)
}

fn decode_point(component: &str, field: &str, value: &Value) -> Result<ShapePoint, NodeError> {
    let table = value.as_table().ok_or_else(|| {
        acacia_node::node_component::field_error(component, field, "must contain point tables")
    })?;
    let vector = |prefix: &str| -> Result<Vec2, NodeError> {
        Ok(Vec2::new(
            group_key(component, &format!("{prefix}X"), table, 0.0)?,
            group_key(component, &format!("{prefix}Y"), table, 0.0)?,
        ))
    };
    let mode: String = group_key(component, "Mode", table, "Linear".into())?;
    let mode = match mode.as_str() {
        "Linear" => ShapeTangentMode::Linear,
        "Continuous" => ShapeTangentMode::Continuous,
        "Broken" => ShapeTangentMode::Broken,
        _ => {
            return Err(acacia_node::node_component::field_error(
                component,
                field,
                "has an invalid tangent mode",
            ));
        }
    };
    let point = ShapePoint {
        position: vector("Position")?,
        left_tangent: vector("LeftTangent")?,
        right_tangent: vector("RightTangent")?,
        mode,
        height: group_key(component, "Height", table, 1.0)?,
        sprite_variant: group_key(component, "SpriteVariant", table, 0)?,
        corner: group_key(component, "Corner", table, true)?,
    };
    point.validate().map_err(|error| {
        acacia_node::node_component::field_error(component, field, error.to_string())
    })?;
    Ok(point)
}
