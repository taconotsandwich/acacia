use serde::{Deserialize, Serialize};

use super::ChildOptions;
use acacia_audio_core::AudioError;
use acacia_audio_mixer::event::parameter::ParameterDefinition;
use acacia_audio_mixer::event::parameter::labeled_parameter;
use acacia_audio_mixer::voice::fade::Fade;

/// A label of the selecting parameter and the event it plays.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SwitchCase {
    pub label: String,
    pub event: String,
}

/// Plays the event chosen by the current label of a labeled parameter. A label
/// change retires the playing child through `crossfade`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SwitchContainer {
    pub parameter: String,
    pub cases: Vec<SwitchCase>,
    /// Played when the current label has no case.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_event: Option<String>,
    #[serde(default)]
    pub crossfade: Fade,
    #[serde(default, skip_serializing_if = "ChildOptions::is_default")]
    pub child: ChildOptions,
}

impl SwitchContainer {
    pub(super) fn references(&self) -> Vec<&str> {
        self.cases
            .iter()
            .map(|case| case.event.as_str())
            .chain(self.default_event.as_deref())
            .collect()
    }

    pub(super) fn references_mut(&mut self) -> Vec<&mut String> {
        self.cases
            .iter_mut()
            .map(|case| &mut case.event)
            .chain(self.default_event.as_mut())
            .collect()
    }
    test_access! {

        pub(super) fn validate(&self) -> Result<(), AudioError> {
            validate_cases(&self.parameter, &self.cases, self.default_event.as_deref())?;
            acacia_audio_core::validation::nested_field("crossfade", self.crossfade.validate())?;
            acacia_audio_core::validation::nested_field("child", self.child.validate())
        }
    }

    pub(super) fn validate_parameters(
        &self,
        parameters: &[ParameterDefinition],
    ) -> Result<(), AudioError> {
        validate_case_labels(&self.parameter, &self.cases, parameters)
    }
}
test_access! {

/// The selecting parameter and case table shared with the music switch.
pub(super) fn validate_cases(
    parameter: &str,
    cases: &[SwitchCase],
    default_event: Option<&str>,
) -> Result<(), AudioError> {
    if parameter.is_empty() {
        return Err(AudioError::InvalidEvent(
            "parameter: must not be empty".into(),
        ));
    }
    if cases.is_empty() {
        return Err(AudioError::InvalidEvent(
            "cases: must hold at least one case".into(),
        ));
    }
    for (index, case) in cases.iter().enumerate() {
        if case.label.is_empty() || cases[..index].iter().any(|other| other.label == case.label) {
            return Err(AudioError::InvalidEvent(format!(
                "cases[{index}].label: must be nonempty and unique"
            )));
        }
        if case.event.is_empty() {
            return Err(AudioError::InvalidEvent(format!(
                "cases[{index}].event: must not be empty"
            )));
        }
    }
    if default_event.is_some_and(str::is_empty) {
        return Err(AudioError::InvalidEvent(
            "default_event: must not be empty".into(),
        ));
    }
    Ok(())
}
}

test_access! {

pub(super) fn validate_case_labels(
    parameter: &str,
    cases: &[SwitchCase],
    parameters: &[ParameterDefinition],
) -> Result<(), AudioError> {
    let labels = labeled_parameter(parameters, parameter)?;
    for (index, case) in cases.iter().enumerate() {
        if !labels.contains(&case.label) {
            return Err(AudioError::InvalidEvent(format!(
                "cases[{index}].label: '{}' is not a label of '{parameter}'",
                case.label
            )));
        }
    }
    Ok(())
}
}

pub trait SwitchContainerInternal: Sized {
    fn event_at(&self, slot: usize) -> Option<&str>;

    /// What `label` selects, as a position for `event_at`: its case, else the
    /// default. Cases naming one event share a position, so moving between them
    /// leaves that event playing.
    fn slot(&self, label: &str) -> Option<usize>;
}

impl SwitchContainerInternal for SwitchContainer {
    fn event_at(&self, slot: usize) -> Option<&str> {
        match self.cases.get(slot) {
            Some(case) => Some(&case.event),
            None => self.default_event.as_deref(),
        }
    }

    /// What `label` selects, as a position for `event_at`: its case, else the
    /// default. Cases naming one event share a position, so moving between them
    /// leaves that event playing.
    fn slot(&self, label: &str) -> Option<usize> {
        let event = self
            .cases
            .iter()
            .find(|case| case.label == label)
            .map(|case| case.event.as_str())
            .or(self.default_event.as_deref())?;
        Some(
            self.cases
                .iter()
                .position(|case| case.event == event)
                .unwrap_or(self.cases.len()),
        )
    }
}
