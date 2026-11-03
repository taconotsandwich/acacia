use serde::{Deserialize, Serialize};

use super::ChildOptions;
use super::parameter::{ParameterDefinition, labeled_parameter};
use crate::AudioError;

/// A path component matching every label of its argument.
pub const DIALOGUE_WILDCARD: &str = "*";

/// One line of the argument tree: a label or wildcard per argument, in order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DialogueEntry {
    pub path: Vec<String>,
    pub event: String,
    /// Picks among equally good matches.
    #[serde(default = "unity")]
    pub weight: f32,
}

fn unity() -> f32 {
    1.0
}

/// Dynamic dialogue: the entry best matching the labels of `arguments` plays.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DialogueEvent {
    /// Labeled event parameters, in path order.
    pub arguments: Vec<String>,
    pub entries: Vec<DialogueEntry>,
    /// Played when no entry matches.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback: Option<String>,
    #[serde(default, skip_serializing_if = "ChildOptions::is_default")]
    pub child: ChildOptions,
}

impl DialogueEvent {
    pub(super) fn references(&self) -> Vec<&str> {
        self.entries
            .iter()
            .map(|entry| entry.event.as_str())
            .chain(self.fallback.as_deref())
            .collect()
    }

    pub(super) fn references_mut(&mut self) -> Vec<&mut String> {
        self.entries
            .iter_mut()
            .map(|entry| &mut entry.event)
            .chain(self.fallback.as_mut())
            .collect()
    }

    pub(super) fn validate(&self) -> Result<(), AudioError> {
        if self.arguments.is_empty() {
            return Err(AudioError::InvalidEvent(
                "arguments: must hold at least one argument".into(),
            ));
        }
        for (index, argument) in self.arguments.iter().enumerate() {
            if argument.is_empty() || self.arguments[..index].contains(argument) {
                return Err(AudioError::InvalidEvent(format!(
                    "arguments[{index}]: must be nonempty and unique"
                )));
            }
        }
        if self.entries.is_empty() && self.fallback.is_none() {
            return Err(AudioError::InvalidEvent(
                "entries: must hold an entry or a fallback".into(),
            ));
        }
        for (index, entry) in self.entries.iter().enumerate() {
            let invalid = |reason: &str| {
                Err(AudioError::InvalidEvent(format!(
                    "entries[{index}].{reason}"
                )))
            };
            if entry.path.len() != self.arguments.len() {
                return invalid("path: needs one label or wildcard per argument");
            }
            if entry.event.is_empty() {
                return invalid("event: must not be empty");
            }
            if !(entry.weight.is_finite() && entry.weight > 0.0) {
                return invalid("weight: must be finite and positive");
            }
        }
        if self.fallback.as_ref().is_some_and(String::is_empty) {
            return Err(AudioError::InvalidEvent(
                "fallback: must not be empty".into(),
            ));
        }
        super::nested_field("child", self.child.validate())
    }

    pub(super) fn validate_parameters(
        &self,
        parameters: &[ParameterDefinition],
    ) -> Result<(), AudioError> {
        for (position, argument) in self.arguments.iter().enumerate() {
            let labels = labeled_parameter(parameters, argument)?;
            for (index, entry) in self.entries.iter().enumerate() {
                let label = &entry.path[position];
                if label != DIALOGUE_WILDCARD && !labels.contains(label) {
                    return Err(AudioError::InvalidEvent(format!(
                        "entries[{index}].path[{position}]: '{label}' is not a label of '{argument}'"
                    )));
                }
            }
        }
        Ok(())
    }
}
