use std::cmp::Ordering;

use serde::{Deserialize, Serialize};

use super::ChildOptions;
use super::selection::Random;
use acacia_audio_core::AudioError;
use acacia_audio_mixer::event::parameter::ParameterDefinition;
use acacia_audio_mixer::event::parameter::labeled_parameter;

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
    test_access! {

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
            acacia_audio_core::validation::nested_field("child", self.child.validate())
        }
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

/// More exact labels win. Between equally many, the exact label at the earlier
/// argument wins. Two paths matching one set of labels and equal here are the
/// same path.
fn specificity(left: &[String], right: &[String]) -> Ordering {
    let exact = |label: &String| label != DIALOGUE_WILDCARD;
    let count = |path: &[String]| path.iter().filter(|label| exact(label)).count();
    count(left)
        .cmp(&count(right))
        .then_with(|| left.iter().map(exact).cmp(right.iter().map(exact)))
}

pub trait DialogueEventInternal: Sized {
    /// The path of the most specific entry matching the labels `label_of` gives
    /// the arguments.
    fn best_path<'a>(&self, label_of: impl Fn(&str) -> Option<&'a str>) -> Option<&[String]>;

    /// `entries` by index, and past them the fallback.
    fn event_at(&self, slot: usize) -> Option<&str>;

    /// One of the entries with `path`, by weight. Only a real choice takes a
    /// draw, so a lone match leaves the event's random sequence where it was.
    fn weighted_entry(&self, path: &[String], random: &mut Random) -> usize;
}

impl DialogueEventInternal for DialogueEvent {
    /// The path of the most specific entry matching the labels `label_of` gives
    /// the arguments.
    fn best_path<'a>(&self, label_of: impl Fn(&str) -> Option<&'a str>) -> Option<&[String]> {
        self.entries
            .iter()
            .map(|entry| entry.path.as_slice())
            .filter(|path| {
                path.iter().zip(&self.arguments).all(|(label, argument)| {
                    label == DIALOGUE_WILDCARD || label_of(argument) == Some(label.as_str())
                })
            })
            .max_by(|left, right| specificity(left, right))
    }

    /// `entries` by index, and past them the fallback.
    fn event_at(&self, slot: usize) -> Option<&str> {
        match self.entries.get(slot) {
            Some(entry) => Some(&entry.event),
            None => self.fallback.as_deref(),
        }
    }

    /// One of the entries with `path`, by weight. Only a real choice takes a
    /// draw, so a lone match leaves the event's random sequence where it was.
    fn weighted_entry(&self, path: &[String], random: &mut Random) -> usize {
        let equal = || {
            self.entries
                .iter()
                .enumerate()
                .filter(|(_, entry)| entry.path == path)
        };
        let (mut slot, _) = equal().next().expect("a best path is an entry's path");
        if equal().nth(1).is_none() {
            return slot;
        }
        let total: f64 = equal().map(|(_, entry)| f64::from(entry.weight)).sum();
        let mut draw = f64::from(random.unit()) * total;
        for (index, entry) in equal() {
            slot = index;
            draw -= f64::from(entry.weight);
            if draw < 0.0 {
                break;
            }
        }
        slot
    }
}
