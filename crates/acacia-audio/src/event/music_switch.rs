use serde::{Deserialize, Serialize};

use super::parameter::ParameterDefinition;
use super::switch::{validate_case_labels, validate_cases};
use super::{ChildOptions, MusicSync, StingerTable, SwitchCase};
use crate::{AudioError, Fade};

/// One side of a transition rule.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum MusicRuleMatch {
    Any,
    Case { label: String },
}

/// How music moves from one case to another. A rule naming a case wins over
/// `Any`, and the first of equally specific rules applies.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MusicTransitionRule {
    pub from: MusicRuleMatch,
    pub to: MusicRuleMatch,
    #[serde(default)]
    pub sync: MusicSync,
    #[serde(default)]
    pub fade_out: Fade,
    #[serde(default)]
    pub fade_in: Fade,
    /// An event played between the source and the destination.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bridge: Option<String>,
    /// A marker of the destination to enter at, instead of its entry cue.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub destination_marker: Option<String>,
}

/// A switch over music segments, moving between them by its transition matrix.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MusicSwitchContainer {
    pub parameter: String,
    pub cases: Vec<SwitchCase>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_event: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rules: Vec<MusicTransitionRule>,
    #[serde(default, skip_serializing_if = "StingerTable::is_empty")]
    pub stingers: StingerTable,
    #[serde(default, skip_serializing_if = "ChildOptions::is_default")]
    pub child: ChildOptions,
}

impl MusicSwitchContainer {
    pub(super) fn references(&self) -> Vec<&str> {
        let mut references = self.started();
        references.extend(self.stingers.references());
        references
    }

    /// The events it starts with its child options: its cases, its default and
    /// the bridges of its rules.
    pub(super) fn started(&self) -> Vec<&str> {
        self.cases
            .iter()
            .map(|case| case.event.as_str())
            .chain(self.default_event.as_deref())
            .chain(self.rules.iter().filter_map(|rule| rule.bridge.as_deref()))
            .collect()
    }

    pub(super) fn references_mut(&mut self) -> Vec<&mut String> {
        self.cases
            .iter_mut()
            .map(|case| &mut case.event)
            .chain(self.default_event.as_mut())
            .chain(
                self.rules
                    .iter_mut()
                    .filter_map(|rule| rule.bridge.as_mut()),
            )
            .chain(self.stingers.references_mut())
            .collect()
    }

    pub(super) fn validate(&self) -> Result<(), AudioError> {
        validate_cases(&self.parameter, &self.cases, self.default_event.as_deref())?;
        for (index, rule) in self.rules.iter().enumerate() {
            super::nested_field(&format!("rules[{index}]"), self.validate_rule(rule))?;
            if self.rules[..index]
                .iter()
                .any(|other| other.from == rule.from && other.to == rule.to)
            {
                return Err(AudioError::InvalidEvent(format!(
                    "rules[{index}]: another rule already covers this from and to"
                )));
            }
        }
        super::nested_field("stingers", self.stingers.validate())?;
        super::nested_field("child", self.child.validate())
    }

    fn validate_rule(&self, rule: &MusicTransitionRule) -> Result<(), AudioError> {
        for (field, side) in [("from", &rule.from), ("to", &rule.to)] {
            if let MusicRuleMatch::Case { label } = side
                && !self.cases.iter().any(|case| case.label == *label)
            {
                return Err(AudioError::InvalidEvent(format!(
                    "{field}: '{label}' is not a case of this switch"
                )));
            }
        }
        super::nested_field("sync", rule.sync.validate())?;
        super::nested_field("fade_out", rule.fade_out.validate())?;
        super::nested_field("fade_in", rule.fade_in.validate())?;
        if rule.bridge.as_ref().is_some_and(String::is_empty) {
            return Err(AudioError::InvalidEvent("bridge: must not be empty".into()));
        }
        if rule
            .destination_marker
            .as_ref()
            .is_some_and(String::is_empty)
        {
            return Err(AudioError::InvalidEvent(
                "destination_marker: must not be empty".into(),
            ));
        }
        Ok(())
    }

    pub(super) fn validate_parameters(
        &self,
        parameters: &[ParameterDefinition],
    ) -> Result<(), AudioError> {
        validate_case_labels(&self.parameter, &self.cases, parameters)
    }
}
