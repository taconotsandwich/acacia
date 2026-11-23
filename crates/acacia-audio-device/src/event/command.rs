use serde::{Deserialize, Serialize};

use super::parameter_value::invalid;
use acacia_audio_core::AudioError;
use acacia_audio_mixer::voice::fade::Fade;

/// One action performed by a command instrument. Event references resolve to
/// assets, and control actions affect every live instance of that exact asset.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum EventCommand {
    /// Launch an independent runtime-owned instance. It is reclaimed when it
    /// finishes; programmer callbacks may configure it while it is running.
    StartEvent {
        event: String,
        #[serde(default)]
        parameters: std::collections::BTreeMap<String, f32>,
    },
    StopEvent {
        event: String,
        #[serde(default)]
        fade: Fade,
    },
    SetParameter {
        event: String,
        parameter: String,
        value: f32,
    },
    SetGlobalParameter {
        parameter: String,
        value: f32,
    },
}

impl EventCommand {
    pub(super) fn event_mut(&mut self) -> Option<&mut String> {
        match self {
            Self::StartEvent { event, .. }
            | Self::StopEvent { event, .. }
            | Self::SetParameter { event, .. } => Some(event),
            Self::SetGlobalParameter { .. } => None,
        }
    }

    pub fn validate(&self) -> Result<(), AudioError> {
        if self.event().is_some_and(str::is_empty) {
            return Err(invalid("command event reference must not be empty"));
        }
        match self {
            Self::StartEvent { parameters, .. } => super::reference::validate_overrides(parameters),
            Self::StopEvent { fade, .. } => fade.validate(),
            Self::SetParameter {
                parameter, value, ..
            }
            | Self::SetGlobalParameter { parameter, value } => {
                if parameter.is_empty() || !value.is_finite() {
                    Err(invalid(
                        "command parameter must have a name and a finite value",
                    ))
                } else {
                    Ok(())
                }
            }
        }
    }
}

pub trait EventCommandInternal: Sized {
    fn event(&self) -> Option<&str>;
}

impl EventCommandInternal for EventCommand {
    fn event(&self) -> Option<&str> {
        match self {
            Self::StartEvent { event, .. }
            | Self::StopEvent { event, .. }
            | Self::SetParameter { event, .. } => Some(event),
            Self::SetGlobalParameter { .. } => None,
        }
    }
}
