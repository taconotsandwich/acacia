use acacia_binary::Value;
use acacia_node::{DescriptorField, NodeError, node_component::field_error};
use serde::{Deserialize, Serialize};

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LoopMode {
    #[default]
    Once,
    Loop,
    PingPong,
}

impl DescriptorField for LoopMode {
    fn descriptor_field_type() -> acacia_api_desc::FieldType {
        acacia_api_desc::enum_field_type!(vec!["Once".to_string(), "Loop".to_string(), "PingPong".to_string()])
    }

    fn descriptor_default() -> Self {
        Self::default()
    }

    fn encode_field(&self) -> Value {
        Value::String(
            match self {
                Self::Once => "Once",
                Self::Loop => "Loop",
                Self::PingPong => "PingPong",
            }
            .to_string(),
        )
    }

    fn decode_field(component: &str, field: &str, value: &Value) -> Result<Self, NodeError> {
        match value.as_str() {
            Some("Once") => Ok(Self::Once),
            Some("Loop") => Ok(Self::Loop),
            Some("PingPong") => Ok(Self::PingPong),
            _ => Err(field_error(component, field, "must be Once, Loop or PingPong")),
        }
    }
}

impl LoopMode {
    /// Maps a raw time to a time inside a clip of `duration`.
    ///
    /// - **Once**: clamps to `[0, duration]`.
    /// - **Loop**: wraps with modulo (handles negative times).
    /// - **PingPong**: ping-pongs between `0` and `duration`.
    pub fn wrap(self, time: f32, duration: f32) -> f32 {
        if duration <= 0.0 {
            return 0.0;
        }

        match self {
            Self::Once => time.clamp(0.0, duration),
            Self::Loop => {
                let t = time % duration;
                if t < 0.0 { t + duration } else { t }
            }
            Self::PingPong => {
                let cycle = 2.0 * duration;
                let mut t = time % cycle;
                if t < 0.0 {
                    t += cycle;
                }
                if t <= duration { t } else { cycle - t }
            }
        }
    }
}
