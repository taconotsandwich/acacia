use alloc::boxed::Box;
use alloc::string::ToString;
use alloc::vec;
use alloc::vec::Vec;

use acacia_api_desc::{FieldDescriptor, FieldType, field_descriptor};
use acacia_binary::Table;
use acacia_curve::Curve;

use super::{DescriptorFieldGroup, field_error};
use crate::error::NodeError;

/// Authored adapter for an optional scalar [`Curve`] on a component.
///
/// A set curve is stored as the curve's own serde form, a table of `keys`
/// with its `interpolation` and extrapolations; an unset curve leaves its key
/// out of the authored table. A table with no keys reads back as unset, so
/// the empty value an editor fills a new field with is no curve.
pub struct OptionalCurveField;

impl DescriptorFieldGroup for OptionalCurveField {
    type Value = Option<Curve<f32>>;

    fn group_fields(field: &str, _display: &str) -> Vec<FieldDescriptor> {
        vec![field_descriptor!(
            field.to_string(),
            _display.to_string(),
            curve_field_type()
        )]
    }

    fn encode_group(value: &Self::Value, field: &str, table: &mut Table) {
        let Some(curve) = value else {
            return;
        };
        // A scalar curve is a table of finite numbers, names and optional
        // keys, all of which the value tree holds.
        let encoded = acacia_binary::to_value(curve).expect("a scalar curve encodes as a value table");
        table.insert(field.to_string(), encoded);
    }

    fn decode_group(component: &str, field: &str, table: &Table) -> Result<Self::Value, NodeError> {
        let Some(value) = table.get(field) else {
            return Ok(None);
        };
        let Some(curve) = value.as_table() else {
            return Err(field_error(component, field, "must be a curve table"));
        };
        let empty = curve
            .get("keys")
            .is_none_or(|keys| keys.as_array().is_some_and(|keys| keys.is_empty()));
        if empty {
            return Ok(None);
        }
        acacia_binary::from_value::<Curve<f32>>(value.clone())
            .map(Some)
            .map_err(|error| field_error(component, field, alloc::format!("is not a curve: {error}")))
    }
}

/// The table a scalar curve's serde form makes: its keys, each a time, a value
/// and the optional Hermite tangents and weights, then how it interpolates and
/// extrapolates.
fn curve_field_type() -> FieldType {
    let number = |name: &str| field_descriptor!(name.to_string(), name.to_string(), FieldType::F32);
    let key = FieldType::Table {
        fields: vec![
            number("time"),
            number("value"),
            number("in_tangent"),
            number("out_tangent"),
            number("in_weight"),
            number("out_weight"),
        ],
    };
    FieldType::Table {
        fields: vec![
            field_descriptor!(
                "keys".to_string(),
                "keys".to_string(),
                FieldType::Array { element: Box::new(key) },
            ),
            field_descriptor!(
                "interpolation".to_string(),
                "interpolation".to_string(),
                acacia_api_desc::enum_field_type!(vec![
                    "Step".to_string(),
                    "Linear".to_string(),
                    "CubicSpline".to_string(),
                    "CubicHermite".to_string(),
                ]),
            ),
            field_descriptor!(
                "pre_extrapolation".to_string(),
                "pre_extrapolation".to_string(),
                acacia_api_desc::enum_field_type!(vec![
                    "Clamp".to_string(),
                    "Loop".to_string(),
                    "PingPong".to_string(),
                    "LoopWithOffset".to_string(),
                    "Linear".to_string(),
                ]),
            ),
            field_descriptor!(
                "post_extrapolation".to_string(),
                "post_extrapolation".to_string(),
                acacia_api_desc::enum_field_type!(vec![
                    "Clamp".to_string(),
                    "Loop".to_string(),
                    "PingPong".to_string(),
                    "LoopWithOffset".to_string(),
                    "Linear".to_string(),
                ]),
            ),
        ],
    }
}

#[cfg(all(test, feature = "std"))]
#[path = "../tests/node_component/curve.rs"]
mod tests;
