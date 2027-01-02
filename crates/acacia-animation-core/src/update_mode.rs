use acacia_binary::Value;
use acacia_node::{DescriptorField, NodeError, node_component::field_error};
use serde::{Deserialize, Serialize};

/// Selects the simulation clock that owns an animator. Rendering never advances it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub enum AnimationUpdateMode {
    #[default]
    Frame,
    Fixed,
}

impl DescriptorField for AnimationUpdateMode {
    fn descriptor_field_type() -> acacia_api_desc::FieldType {
        acacia_api_desc::enum_field_type!(vec!["Frame".to_string(), "Fixed".to_string()])
    }

    fn descriptor_default() -> Self {
        Self::default()
    }

    fn encode_field(&self) -> Value {
        Value::String(
            match self {
                Self::Frame => "Frame",
                Self::Fixed => "Fixed",
            }
            .to_string(),
        )
    }

    fn decode_field(component: &str, field: &str, value: &Value) -> Result<Self, NodeError> {
        match value.as_str() {
            Some("Frame") => Ok(Self::Frame),
            Some("Fixed") => Ok(Self::Fixed),
            _ => Err(field_error(component, field, "must be Frame or Fixed")),
        }
    }
}
