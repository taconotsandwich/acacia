use super::{AudioEventDefinition, BuiltinParameter, Timeline};
use crate::{AudioError, Fade, Quantization};
use serde::{Deserialize, Serialize};

/// An inclusive range on a local, global, or built-in event parameter.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TransitionCondition {
    pub parameter: String,
    pub min: f32,
    pub max: f32,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum TransitionLatePolicy {
    /// Keep the source playing until destination data and voice capacity are
    /// available, then crossfade both groups for the full authored duration.
    #[default]
    WaitForReady = 0,
    /// Begin the outgoing fade on the scheduled boundary even if destination
    /// data or capacity is late. The destination starts once ready, so lateness
    /// can leave a silent gap. Live seeks fade out before the jump instead.
    KeepDeadline = 1,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum TransitionDestination {
    Marker {
        name: String,
        /// Offset from the marker. Negative offsets require a nonnegative result.
        #[serde(default)]
        offset_seconds: f64,
    },
    Region {
        name: String,
        /// Offset from the region's start, strictly before its end.
        #[serde(default)]
        offset_seconds: f64,
    },
    /// Another event asset takes over, entered at its marker or otherwise at
    /// its entry cue. The destination's own timeline resolves the marker.
    Event {
        event: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        marker: Option<String>,
        /// Nonnegative offset from the entry point.
        #[serde(default)]
        offset_seconds: f64,
        /// When the source hands over. `Immediate` leaves that to the
        /// transition's `quantization`.
        #[serde(default)]
        sync: super::MusicSync,
    },
}

impl TransitionDestination {
    pub(super) fn event(&self) -> Option<&str> {
        match self {
            Self::Event { event, .. } => Some(event),
            Self::Marker { .. } | Self::Region { .. } => None,
        }
    }

    pub(super) fn event_mut(&mut self) -> Option<&mut String> {
        match self {
            Self::Event { event, .. } => Some(event),
            Self::Marker { .. } | Self::Region { .. } => None,
        }
    }

    pub(super) fn resolve(&self, timeline: &Timeline) -> Result<f64, AudioError> {
        let invalid = |reason: &str| AudioError::InvalidEvent(reason.into());
        let (start, offset, end) = match self {
            Self::Marker {
                name,
                offset_seconds,
            } => {
                let mut matches = timeline
                    .markers
                    .iter()
                    .filter(|marker| marker.name == *name);
                let marker = matches
                    .next()
                    .ok_or_else(|| invalid("unknown destination marker"))?;
                if name.is_empty() || matches.next().is_some() {
                    return Err(invalid("destination must name one unambiguous marker"));
                }
                (f64::from(marker.position_seconds), *offset_seconds, None)
            }
            Self::Region {
                name,
                offset_seconds,
            } => {
                let mut matches = timeline
                    .regions
                    .iter()
                    .filter(|region| region.name == *name);
                let region = matches
                    .next()
                    .ok_or_else(|| invalid("unknown destination region"))?;
                if name.is_empty() || matches.next().is_some() {
                    return Err(invalid("destination must name one unambiguous region"));
                }
                if *offset_seconds < 0.0 {
                    return Err(invalid("destination region offset must be nonnegative"));
                }
                (
                    f64::from(region.start),
                    *offset_seconds,
                    Some(f64::from(region.end)),
                )
            }
            Self::Event {
                event,
                marker,
                offset_seconds,
                sync,
            } => {
                if event.is_empty() || marker.as_ref().is_some_and(String::is_empty) {
                    return Err(invalid("destination must name an event and its marker"));
                }
                sync.validate()?;
                (0.0, *offset_seconds, None)
            }
        };
        let position = start + offset;
        if !offset.is_finite()
            || !position.is_finite()
            || !(0.0..=f64::from(f32::MAX)).contains(&position)
        {
            return Err(invalid(
                "destination position must be finite, nonnegative and representable",
            ));
        }
        if end.is_some_and(|end| position >= end) {
            return Err(invalid("destination offset must remain inside the region"));
        }
        Ok(position)
    }
}

/// A named jump to a timeline marker or region. Conditions are sampled on event
/// updates; fades and jumps follow the DSP clock and the selected late policy.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EventTransition {
    pub name: String,
    pub destination: TransitionDestination,
    /// A one-shot clip played during the transition. It inherits the event's
    /// routing, effects and live controls, but has no timeline markers or loop.
    #[serde(default)]
    pub instrument: Option<super::EventLayer>,
    /// Play the instrument for this many output seconds before starting the
    /// destination. Pausing the event or its bus pauses this duration. Without
    /// a duration the instrument starts alongside the destination.
    #[serde(default)]
    pub bridge_seconds: Option<f64>,
    #[serde(default)]
    pub source_region: Option<String>,
    #[serde(default)]
    pub conditions: Vec<TransitionCondition>,
    /// Trigger on entering the region/condition match. A false match rearms it.
    #[serde(default)]
    pub automatic: bool,
    #[serde(default = "immediate")]
    pub quantization: Quantization,
    #[serde(default = "jump_fade")]
    /// Source fade-out and destination fade-in run together from the boundary.
    pub fade: Fade,
    #[serde(default)]
    pub late_policy: TransitionLatePolicy,
}

fn immediate() -> Quantization {
    Quantization::Immediate
}
fn jump_fade() -> Fade {
    Fade::linear(0.002)
}

impl Timeline {
    pub(super) fn validate_transitions(
        &self,
        definition: &AudioEventDefinition,
    ) -> Result<(), AudioError> {
        let invalid =
            |message: String| AudioError::InvalidEvent(format!("timeline.transitions: {message}"));
        if self.transitions.len() > 64 {
            return Err(invalid("at most 64 transitions are supported".into()));
        }
        if !self.transitions.is_empty() && !definition.instrument.has_clip_timeline() {
            return Err(invalid("the instrument has no clip timeline".into()));
        }
        for (index, transition) in self.transitions.iter().enumerate() {
            if transition.name.is_empty()
                || self.transitions[..index]
                    .iter()
                    .any(|other| other.name == transition.name)
            {
                return Err(invalid(format!(
                    "[{index}].name must be nonempty and unique"
                )));
            }
            super::nested_field(
                &format!("timeline.transitions[{index}].destination"),
                transition.destination.resolve(self).map(|_| ()),
            )?;
            if let Some(instrument) = &transition.instrument {
                super::nested_field(
                    &format!("timeline.transitions[{index}].instrument"),
                    instrument.validate(),
                )?;
                if instrument.event.is_some() || instrument.crossfade.is_some() {
                    return Err(invalid(format!(
                        "[{index}].instrument must be a plain clip"
                    )));
                }
            }
            if transition.bridge_seconds.is_some_and(|seconds| {
                !seconds.is_finite() || seconds <= 0.0 || transition.instrument.is_none()
            }) {
                return Err(invalid(format!(
                    "[{index}].bridge_seconds requires an instrument and a finite positive duration"
                )));
            }
            if transition.source_region.as_ref().is_some_and(|name| {
                name.is_empty()
                    || self
                        .regions
                        .iter()
                        .filter(|region| region.name == *name)
                        .count()
                        != 1
            }) {
                return Err(invalid(format!(
                    "[{index}].source_region must name one unambiguous region"
                )));
            }
            if matches!(
                transition.quantization,
                Quantization::NextBeatMultiple(0) | Quantization::NextNoteDivision(0)
            ) {
                return Err(invalid(format!(
                    "[{index}].quantization needs a nonzero multiple"
                )));
            }
            super::nested_field(
                &format!("timeline.transitions[{index}].fade"),
                transition.fade.validate(),
            )?;
            if transition.conditions.len() > 16 {
                return Err(invalid(format!(
                    "[{index}] allows at most sixteen conditions"
                )));
            }
            for condition in &transition.conditions {
                if !condition.min.is_finite()
                    || !condition.max.is_finite()
                    || condition.min > condition.max
                {
                    return Err(invalid(format!(
                        "[{index}] needs finite, ordered condition bounds"
                    )));
                }
                if !definition
                    .parameters
                    .iter()
                    .any(|parameter| parameter.name == condition.parameter)
                    && BuiltinParameter::from_name(&condition.parameter).is_err()
                {
                    return Err(invalid(format!(
                        "[{index}] has unknown parameter '{}'",
                        condition.parameter
                    )));
                }
            }
        }
        Ok(())
    }
}
