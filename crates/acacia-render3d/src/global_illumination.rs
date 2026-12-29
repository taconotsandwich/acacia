use acacia_binary::Value;
use acacia_node::{DescriptorField, NodeError};

#[non_exhaustive]
#[repr(u8)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum GlobalIllumination {
    #[default]
    ProbeVolumes = 0,
    Lightmap = 1,
}

impl DescriptorField for GlobalIllumination {
    fn descriptor_field_type() -> acacia_api_desc::FieldType {
        acacia_api_desc::enum_field_type!(vec!["ProbeVolumes".into(), "Lightmap".into()])
    }
    fn descriptor_default() -> Self {
        Self::default()
    }
    fn encode_field(&self) -> Value {
        Value::String(
            match self {
                Self::ProbeVolumes => "ProbeVolumes",
                Self::Lightmap => "Lightmap",
            }
            .into(),
        )
    }
    fn decode_field(component: &str, field: &str, value: &Value) -> Result<Self, NodeError> {
        match value.as_str() {
            Some("ProbeVolumes") => Ok(Self::ProbeVolumes),
            Some("Lightmap") => Ok(Self::Lightmap),
            _ => Err(acacia_node::node_component::field_error(
                component,
                field,
                "must be ProbeVolumes or Lightmap",
            )),
        }
    }
}
