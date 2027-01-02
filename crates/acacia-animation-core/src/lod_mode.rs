use acacia_binary::Value;
use acacia_node::{DescriptorField, NodeError, node_component::field_error};
use serde::{Deserialize, Serialize};

/// Selects who owns an animator's bone LOD level.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub enum AnimationLodMode {
    /// Each frame, the lowest render LOD among the animator's visible meshes
    /// sets the level. A fixed-step animator still runs motion matching at
    /// level 0, so the camera never changes when it queries.
    #[default]
    View,
    /// The level stays where it was authored or last set.
    Manual,
}

impl DescriptorField for AnimationLodMode {
    fn descriptor_field_type() -> acacia_api_desc::FieldType {
        acacia_api_desc::enum_field_type!(vec!["View".to_string(), "Manual".to_string()])
    }

    fn descriptor_default() -> Self {
        Self::default()
    }

    fn encode_field(&self) -> Value {
        Value::String(
            match self {
                Self::View => "View",
                Self::Manual => "Manual",
            }
            .to_string(),
        )
    }

    fn decode_field(component: &str, field: &str, value: &Value) -> Result<Self, NodeError> {
        match value.as_str() {
            Some("View") => Ok(Self::View),
            Some("Manual") => Ok(Self::Manual),
            _ => Err(field_error(component, field, "must be View or Manual")),
        }
    }
}
