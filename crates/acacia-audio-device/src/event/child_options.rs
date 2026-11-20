use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::{AudioEventDefinition, Instrument};
use acacia_audio_core::AudioError;

/// How a container starts the event it selects, with the meaning the same
/// fields have on [`Instrument::Nested`](super::Instrument::Nested).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChildOptions {
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub parameters: BTreeMap<String, f32>,
    pub inherit_parameters: bool,
    pub inherit_bus: bool,
}

impl ChildOptions {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
    test_access! {

        pub(super) fn validate(&self) -> Result<(), AudioError> {
            super::reference::validate_overrides(&self.parameters)
        }
    }
}

impl Instrument {
    /// The overrides this instrument sets on the events it starts, the field
    /// that holds them, and those events. A stinger starts with none.
    fn overridden_starts(&self) -> Option<(&'static str, &BTreeMap<String, f32>, Vec<&str>)> {
        match self {
            Self::Nested {
                event, parameters, ..
            } => Some(("parameters", parameters, vec![event.as_str()])),
            Self::Switch(switch) => Some((
                "child.parameters",
                &switch.child.parameters,
                switch.references(),
            )),
            Self::Playlist(playlist) => Some((
                "child.parameters",
                &playlist.child.parameters,
                playlist.segments(),
            )),
            Self::MusicSwitch(switch) => Some((
                "child.parameters",
                &switch.child.parameters,
                switch.started(),
            )),
            Self::Dialogue(dialogue) => Some((
                "child.parameters",
                &dialogue.child.parameters,
                dialogue.references(),
            )),
            Self::Command { .. }
            | Self::Snapshot { .. }
            | Self::Layered { .. }
            | Self::Single { .. }
            | Self::Multi { .. }
            | Self::Scatterer { .. }
            | Self::Programmer { .. } => None,
        }
    }
}

impl AudioEventDefinition {
    /// Refuse an override this event sets on an event it starts that the event
    /// cannot take. The runtime refuses that start, so the event would play
    /// nothing in its place. The events it starts are other documents: `load`
    /// finds the one a reference names, and one it does not find is left to the
    /// checks of references.
    pub fn validate_child_overrides(
        &self,
        load: impl Fn(&str) -> Option<AudioEventDefinition>,
    ) -> Result<(), AudioError> {
        let Some((field, overrides, started)) = self.instrument.overridden_starts() else {
            return Ok(());
        };
        if overrides.is_empty() {
            return Ok(());
        }
        let mut checked = BTreeSet::new();
        for reference in started {
            if !checked.insert(reference) {
                continue;
            }
            let Some(event) = load(reference) else {
                continue;
            };
            for (name, value) in overrides {
                event.validate_override(name, *value).map_err(|reason| {
                    AudioError::InvalidEvent(format!(
                        "instrument.{field}: {reference} cannot take the override '{name}', so it would start nothing: {reason}"
                    ))
                })?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "../tests/event/child_overrides.rs"]
pub(crate) mod tests;
