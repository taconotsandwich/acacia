use super::definition::SourceGraphNodeKind;
use crate::preset::effect::EffectPresetInternal;
use acacia_audio_clock::ports::ControlHost;

use super::GraphSignal;

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct GraphNodePin {
    pub name: String,
    pub signal: GraphSignal,
    pub required: bool,
}

fn pin(name: impl Into<String>, signal: GraphSignal, required: bool) -> GraphNodePin {
    GraphNodePin {
        name: name.into(),
        signal,
        required,
    }
}

impl<H: ControlHost> SourceGraphNodeKind<H> {
    pub fn input_pins(
        &self,
        processors: Option<&crate::processor::shared::AudioProcessors<H>>,
    ) -> Result<Vec<GraphNodePin>, acacia_audio_core::AudioError> {
        let schema = match self {
            Self::Effect { effect, .. } => Some(effect.resolve_parameters(
                processors.map(|p| p as &dyn crate::processor::shared::DspLookup),
            )?),
            _ => None,
        };
        Ok(self.input_pins_with(schema.as_ref().map_or(&[], |schema| schema.descriptors())))
    }

    pub(super) fn input_pins_with(
        &self,
        parameters: &[acacia_audio_effects::DspParam],
    ) -> Vec<GraphNodePin> {
        use GraphSignal::{Audio, Boolean, Float, Trigger};
        match self {
            Self::Input { .. } | Self::Constant { .. } | Self::OnStart => Vec::new(),
            Self::Oscillator { .. } => {
                vec![pin("frequency", Float, false), pin("reset", Trigger, false)]
            }
            Self::Clip { .. } => vec![
                pin("play", Trigger, false),
                pin("stop", Trigger, false),
                pin("rate", Float, false),
            ],
            Self::Granular { .. } => vec![
                pin("play", Trigger, false),
                pin("key_off", Trigger, false),
                pin("position", Float, false),
                pin("playback_rate", Float, false),
                pin("density", Float, false),
            ],
            Self::Effect { channels, .. } => {
                let mut pins = vec![pin(
                    "audio",
                    Audio {
                        channels: *channels,
                    },
                    true,
                )];
                pins.extend(
                    parameters
                        .iter()
                        .enumerate()
                        .filter_map(|(index, parameter)| {
                            parameter_signal(&parameter.kind)
                                .map(|signal| pin(format!("param_{index}"), signal, false))
                        }),
                );
                pins
            }
            Self::Gain { channels, .. } => vec![
                pin(
                    "audio",
                    Audio {
                        channels: *channels,
                    },
                    true,
                ),
                pin("gain", Float, false),
            ],
            Self::Mix { channels, inputs } => (0..*inputs)
                .map(|i| {
                    pin(
                        format!("in_{i}"),
                        Audio {
                            channels: *channels,
                        },
                        true,
                    )
                })
                .collect(),
            Self::Math { .. } | Self::Greater => vec![pin("a", Float, true), pin("b", Float, true)],
            Self::Select { signal } => vec![
                pin("condition", Boolean, true),
                pin("a", *signal, true),
                pin("b", *signal, true),
            ],
            Self::Delay { signal, .. } => vec![pin("in", *signal, true)],
            Self::Interval { .. } => {
                vec![pin("enabled", Boolean, false), pin("reset", Trigger, false)]
            }
            Self::TriggerMerge { inputs } => (0..*inputs)
                .map(|i| pin(format!("in_{i}"), Trigger, true))
                .collect(),
            Self::TriggerGate => vec![pin("trigger", Trigger, true), pin("enabled", Boolean, true)],
            Self::SampleHold { initial } => vec![
                pin("value", initial.signal(), true),
                pin("trigger", Trigger, true),
            ],
            Self::Wind { .. } => {
                vec![pin("speed", Float, false), pin("intensity", Float, false)]
            }
            Self::Modal { .. } => {
                vec![pin("strike", Trigger, true), pin("velocity", Float, false)]
            }
        }
    }

    pub fn output_pins(&self) -> Vec<GraphNodePin> {
        use GraphSignal::{Audio, Boolean, Float, Trigger};
        match self {
            Self::Input { signal, .. } | Self::Select { signal } | Self::Delay { signal, .. } => {
                vec![pin("out", *signal, false)]
            }
            Self::Constant { value } | Self::SampleHold { initial: value } => {
                vec![pin("out", value.signal(), false)]
            }
            Self::Oscillator { .. } => vec![
                pin("audio", Audio { channels: 1 }, false),
                pin("value", Float, false),
            ],
            Self::Clip { channels, .. } => vec![
                pin(
                    "audio",
                    Audio {
                        channels: *channels,
                    },
                    false,
                ),
                pin("finished", Trigger, false),
            ],
            Self::Granular { .. } => vec![
                pin("audio", Audio { channels: 2 }, false),
                pin("finished", Trigger, false),
            ],
            Self::Effect { channels, .. }
            | Self::Gain { channels, .. }
            | Self::Mix { channels, .. } => vec![pin(
                "audio",
                Audio {
                    channels: *channels,
                },
                false,
            )],
            Self::Wind { .. } => vec![pin("audio", Audio { channels: 1 }, false)],
            Self::Modal { .. } => vec![
                pin("audio", Audio { channels: 1 }, false),
                pin("finished", Trigger, false),
            ],
            Self::Math { .. } => vec![pin("out", Float, false)],
            Self::Greater => vec![pin("out", Boolean, false)],
            Self::OnStart
            | Self::Interval { .. }
            | Self::TriggerMerge { .. }
            | Self::TriggerGate => vec![pin("out", Trigger, false)],
        }
    }
}

pub(super) fn parameter_signal(kind: &acacia_audio_effects::DspParamKind) -> Option<GraphSignal> {
    match kind {
        acacia_audio_effects::DspParamKind::Float { .. } => Some(GraphSignal::Float),
        acacia_audio_effects::DspParamKind::Integer { .. } => Some(GraphSignal::Integer),
        acacia_audio_effects::DspParamKind::Boolean { .. } => Some(GraphSignal::Boolean),
        acacia_audio_effects::DspParamKind::Data { .. } => None,
    }
}
