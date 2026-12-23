//! The saved form of a Terrain2D's spline: a `Closed` flag and a `Points` array whose
//! tables carry the spline point keys a `Spline2D` saves, with the point's style keys
//! beside them.

use acacia_api_desc as desc;
use acacia_binary::{Table, Value};
use acacia_curve::{Spline2D, SplineData};
use acacia_node::node_component::{field_error, group_key};
use acacia_node::plugin::splines::{decode_spline_point2d, encode_spline_point2d, spline_point2d_fields};
use acacia_node::{DescriptorField, DescriptorFieldGroup, NodeError};

use super::ShapePointStyle;
use super::point_style::ShapeSpline;

/// The key of the flag that closes the shape.
const CLOSED: &str = "Closed";

pub(super) struct PointValues;

impl DescriptorFieldGroup for PointValues {
    type Value = ShapeSpline;

    fn group_fields(field: &str, _display: &str) -> Vec<desc::FieldDescriptor> {
        let mut fields = spline_point2d_fields();
        fields.extend([
            desc::field_descriptor!("Height", "Height", desc::FieldType::F32),
            desc::field_descriptor!("SpriteVariant", "Sprite Variant", desc::FieldType::I32),
            desc::field_descriptor!("Corner", "Corner", desc::FieldType::Bool),
        ]);
        let closed = desc::field_descriptor!(CLOSED, CLOSED, desc::FieldType::Bool);
        #[cfg(feature = "authoring")]
        let closed = desc::FieldDescriptor {
            default_value: Some(desc::DescriptorValue::new(true)),
            ..closed
        };
        #[cfg(feature = "authoring")]
        for field in &mut fields {
            field.default_value = match field.name.as_str() {
                "Height" => Some(desc::DescriptorValue::new(1.0)),
                "Corner" => Some(desc::DescriptorValue::new(true)),
                _ => None,
            };
        }
        vec![
            closed,
            desc::field_descriptor!(
                field,
                _display,
                desc::FieldType::Array {
                    element: Box::new(desc::FieldType::Table { fields }),
                },
            ),
        ]
    }

    fn encode_group(shape: &Self::Value, field: &str, table: &mut Table) {
        table.insert(CLOSED.into(), shape.spline.closed().encode_field());
        let points = shape
            .spline
            .points()
            .iter()
            .zip(shape.styles.values())
            .map(|(point, style)| {
                let mut entry = encode_spline_point2d(point);
                entry.insert("Height".into(), style.height.encode_field());
                entry.insert("SpriteVariant".into(), style.sprite_variant.encode_field());
                entry.insert("Corner".into(), style.corner.encode_field());
                Value::Table(entry)
            })
            .collect();
        table.insert(field.into(), Value::Array(points));
    }

    fn decode_group(component: &str, field: &str, table: &Table) -> Result<Self::Value, NodeError> {
        let closed = group_key(component, CLOSED, table, true)?;
        let entries = match table.get(field) {
            Some(value) => value
                .as_array()
                .ok_or_else(|| field_error(component, field, "must be an array"))?
                .as_slice(),
            None => &[],
        };
        let mut points = Vec::with_capacity(entries.len());
        let mut styles = Vec::with_capacity(entries.len());
        for entry in entries {
            let entry = entry
                .as_table()
                .ok_or_else(|| field_error(component, field, "must contain point tables"))?;
            points.push(decode_spline_point2d(component, entry)?);
            let style = ShapePointStyle {
                height: group_key(component, "Height", entry, 1.0)?,
                sprite_variant: group_key(component, "SpriteVariant", entry, 0)?,
                corner: group_key(component, "Corner", entry, true)?,
            };
            style
                .validate()
                .map_err(|error| field_error(component, field, error.to_string()))?;
            styles.push(style);
        }
        let spline = Spline2D::default()
            .with_points(points)
            .map_err(|error| field_error(component, field, error.to_string()))?
            .with_closed(closed);
        Ok(ShapeSpline {
            spline,
            styles: SplineData::new(styles),
        })
    }
}
