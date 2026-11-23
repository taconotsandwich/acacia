use serde::{Deserialize, Serialize};

use super::switch::{validate_case_labels, validate_cases};
use super::{ChildOptions, MusicSync, StingerTable, SwitchCase};
use acacia_audio_core::AudioError;
use acacia_audio_mixer::event::parameter::ParameterDefinition;
use acacia_audio_mixer::voice::fade::Fade;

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
    test_access! {

        pub(super) fn validate(&self) -> Result<(), AudioError> {
            validate_cases(&self.parameter, &self.cases, self.default_event.as_deref())?;
            for (index, rule) in self.rules.iter().enumerate() {
                acacia_audio_core::validation::nested_field(&format!("rules[{index}]"), self.validate_rule(rule))?;
                if self.rules[..index]
                    .iter()
                    .any(|other| other.from == rule.from && other.to == rule.to)
                {
                    return Err(AudioError::InvalidEvent(format!(
                        "rules[{index}]: another rule already covers this from and to"
                    )));
                }
            }
            acacia_audio_core::validation::nested_field("stingers", self.stingers.validate())?;
            acacia_audio_core::validation::nested_field("child", self.child.validate())
        }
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
        acacia_audio_core::validation::nested_field("sync", rule.sync.validate())?;
        acacia_audio_core::validation::nested_field("fade_out", rule.fade_out.validate())?;
        acacia_audio_core::validation::nested_field("fade_in", rule.fade_in.validate())?;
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

impl MusicSwitchContainer {
    /// The position in `rules` of the rule for a move between two labels. None
    /// stands for content no case names, the default event, which only `Any`
    /// matches.
    ///
    /// A rule applies when each of its sides is `Any` or names the label on that
    /// side. Of those, a rule naming both labels goes first, then a rule naming
    /// one of them, then `Any` to `Any`. `Case` to `Any` and `Any` to `Case` rank
    /// the same, so among rules of one rank the first in `rules` wins. With no
    /// rule the music moves at once, without fades.
    pub fn rule_for(&self, from: Option<&str>, to: Option<&str>) -> Option<usize> {
        let mut best: Option<(u32, usize)> = None;
        for (index, rule) in self.rules.iter().enumerate() {
            let (Some(from), Some(to)) = (named(&rule.from, from), named(&rule.to, to)) else {
                continue;
            };
            if best.is_none_or(|(rank, _)| from + to > rank) {
                best = Some((from + to, index));
            }
        }
        best.map(|(_, index)| index)
    }
}

/// How specifically one side of a rule matches `label`. None when it does not.
fn named(side: &MusicRuleMatch, label: Option<&str>) -> Option<u32> {
    match side {
        MusicRuleMatch::Any => Some(0),
        MusicRuleMatch::Case { label: case } => (label == Some(case.as_str())).then_some(1),
    }
}

pub trait MusicSwitchContainerInternal: Sized {
    /// What `case` plays, as a position for `event_at`. Cases sharing an event
    /// share it, so moving between them changes nothing that sounds.
    fn slot(&self, case: Option<usize>) -> Option<usize>;

    fn event_at(&self, slot: usize) -> Option<&str>;

    fn label_of(&self, case: Option<usize>) -> Option<&str>;

    fn sync_of(&self, rule: Option<usize>) -> &MusicSync;

    /// The fades of a move, out and in. The same pair crosses the playing segment
    /// into the bridge and the bridge into the destination.
    fn fades_of(&self, rule: Option<usize>) -> (Fade, Fade);
}

impl MusicSwitchContainerInternal for MusicSwitchContainer {
    /// What `case` plays, as a position for `event_at`. Cases sharing an event
    /// share it, so moving between them changes nothing that sounds.
    fn slot(&self, case: Option<usize>) -> Option<usize> {
        let event = match case {
            Some(case) => self.cases[case].event.as_str(),
            None => self.default_event.as_deref()?,
        };
        Some(
            self.cases
                .iter()
                .position(|case| case.event == event)
                .unwrap_or(self.cases.len()),
        )
    }

    fn event_at(&self, slot: usize) -> Option<&str> {
        match self.cases.get(slot) {
            Some(case) => Some(&case.event),
            None => self.default_event.as_deref(),
        }
    }

    fn label_of(&self, case: Option<usize>) -> Option<&str> {
        case.map(|case| self.cases[case].label.as_str())
    }

    fn sync_of(&self, rule: Option<usize>) -> &MusicSync {
        match rule {
            Some(rule) => &self.rules[rule].sync,
            None => &MusicSync::Immediate,
        }
    }

    /// The fades of a move, out and in. The same pair crosses the playing segment
    /// into the bridge and the bridge into the destination.
    fn fades_of(&self, rule: Option<usize>) -> (Fade, Fade) {
        rule.map_or((Fade::NONE, Fade::NONE), |rule| {
            (self.rules[rule].fade_out, self.rules[rule].fade_in)
        })
    }
}
