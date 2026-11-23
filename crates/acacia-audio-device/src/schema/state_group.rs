use acacia_binary::Value;
use acacia_core::{Asset, Resource};
use serde::{Deserialize, Serialize};

use acacia_audio_core::AudioError;
use acacia_audio_core::validation::nested_field;
use acacia_audio_core::{validation::invalid, validation::non_empty};
use acacia_audio_mixer::voice::fade::Fade;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AudioStateEntry {
    pub name: String,
    /// The snapshot held while this state is current. Without one the state
    /// leaves the mix as authored.
    #[serde(default)]
    pub snapshot: Option<String>,
}

/// A fade for one change of state, replacing the group's default.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AudioStateTransition {
    pub from: String,
    pub to: String,
    #[serde(default)]
    pub fade: Fade,
}

/// Mutually exclusive states of the mix: exactly one is current at a time.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AudioStateGroup {
    pub name: String,
    pub states: Vec<AudioStateEntry>,
    pub default_state: String,
    #[serde(default)]
    pub default_transition: Fade,
    #[serde(default)]
    pub transitions: Vec<AudioStateTransition>,
}

impl Resource for AudioStateGroup {}

impl Asset for AudioStateGroup {
    const TYPE_NAME: &'static str = "acacia.audio.audiostategroup";
}

impl AudioStateGroup {
    /// Decode the binary value form and validate it.
    pub fn from_value(value: Value) -> Result<Self, AudioError> {
        let group: Self =
            acacia_binary::from_value(value).map_err(|error| invalid(error.to_string()))?;
        group.validate()?;
        Ok(group)
    }

    pub fn asset_references(&self) -> impl Iterator<Item = &str> {
        self.states
            .iter()
            .filter_map(|state| state.snapshot.as_deref())
    }

    pub fn asset_references_mut(&mut self) -> Vec<&mut String> {
        self.states
            .iter_mut()
            .filter_map(|state| state.snapshot.as_mut())
            .collect()
    }

    pub fn validate(&self) -> Result<(), AudioError> {
        non_empty("name", &self.name)?;
        if self.states.is_empty() {
            return Err(invalid("states: must hold at least one state"));
        }
        for (index, state) in self.states.iter().enumerate() {
            non_empty(&format!("states[{index}].name"), &state.name)?;
            if self.states[..index]
                .iter()
                .any(|other| other.name == state.name)
            {
                return Err(invalid(format!(
                    "states[{index}].name: duplicate state '{}'",
                    state.name
                )));
            }
            if state.snapshot.as_ref().is_some_and(String::is_empty) {
                return Err(invalid(format!(
                    "states[{index}].snapshot: must not be empty"
                )));
            }
        }
        if !self.has_state(&self.default_state) {
            return Err(invalid(format!(
                "default_state: '{}' is not a state of this group",
                self.default_state
            )));
        }
        nested_field("default_transition", self.default_transition.validate())?;
        for (index, transition) in self.transitions.iter().enumerate() {
            nested_field(
                &format!("transitions[{index}]"),
                self.validate_transition(transition),
            )?;
            if self.transitions[..index]
                .iter()
                .any(|other| other.from == transition.from && other.to == transition.to)
            {
                return Err(invalid(format!(
                    "transitions[{index}]: another transition already covers this from and to"
                )));
            }
        }
        Ok(())
    }

    fn validate_transition(&self, transition: &AudioStateTransition) -> Result<(), AudioError> {
        if !self.has_state(&transition.from) {
            return Err(invalid(format!(
                "from: unknown state '{}'",
                transition.from
            )));
        }
        if !self.has_state(&transition.to) {
            return Err(invalid(format!("to: unknown state '{}'", transition.to)));
        }
        if transition.from == transition.to {
            return Err(invalid("to: must differ from from"));
        }
        nested_field("fade", transition.fade.validate())
    }
}

pub trait AudioStateGroupInternal: Sized {
    fn has_state(&self, name: &str) -> bool;
}

impl AudioStateGroupInternal for AudioStateGroup {
    fn has_state(&self, name: &str) -> bool {
        self.states.iter().any(|state| state.name == name)
    }
}
