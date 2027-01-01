//! The stagger settings as node descriptor fields, string enums named after
//! their variants.

use acacia_binary::Value;
use acacia_node::DescriptorField;
use acacia_node::NodeError;
use acacia_node::node_component::field_error;

use super::{TilemapStaggerAxis, TilemapStaggerIndex};

impl DescriptorField for TilemapStaggerAxis {
    fn descriptor_field_type() -> acacia_api_desc::FieldType {
        acacia_api_desc::enum_field_type!(vec!["Y".to_string(), "X".to_string()])
    }

    fn descriptor_default() -> Self {
        Self::default()
    }

    fn encode_field(&self) -> Value {
        Value::String(
            match self {
                Self::X => "X",
                Self::Y => "Y",
            }
            .to_string(),
        )
    }

    fn decode_field(component: &str, field: &str, value: &Value) -> Result<Self, NodeError> {
        match value.as_str() {
            Some("X") => Ok(Self::X),
            Some("Y") => Ok(Self::Y),
            _ => Err(field_error(component, field, "must be X or Y")),
        }
    }
}

impl DescriptorField for TilemapStaggerIndex {
    fn descriptor_field_type() -> acacia_api_desc::FieldType {
        acacia_api_desc::enum_field_type!(vec!["Odd".to_string(), "Even".to_string()])
    }

    fn descriptor_default() -> Self {
        Self::default()
    }

    fn encode_field(&self) -> Value {
        Value::String(
            match self {
                Self::Odd => "Odd",
                Self::Even => "Even",
            }
            .to_string(),
        )
    }

    fn decode_field(component: &str, field: &str, value: &Value) -> Result<Self, NodeError> {
        match value.as_str() {
            Some("Odd") => Ok(Self::Odd),
            Some("Even") => Ok(Self::Even),
            _ => Err(field_error(component, field, "must be Odd or Even")),
        }
    }
}
