use super::replay::invalid;
use acacia_audio_analysis::{AnalysisRecording, AudioAnalyzer, RecordedAnalysisDefinition};
#[cfg(test)]
use acacia_audio_capture_api::RecordedAnalyzerBlock;
use acacia_audio_capture_api::observations::InputCaptureBuffer;
use acacia_audio_capture_api::{
    AnalyzerRecordingState, AnalyzerReplay, AnalyzerTrace, RecordedAnalyzerEvent,
    RecordedAnalyzerObservation,
};
use acacia_audio_clock::EffectTarget;
use acacia_audio_core::AudioError;
use acacia_audio_mixer::AudioCommand;
use acacia_audio_mixer::processor_snapshot::BorrowedSnapshot;
use acacia_audio_pcm::{PcmRecording, RecordedPcmDefinition};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[cfg(feature = "test-support")]
pub mod replay;
#[cfg(not(feature = "test-support"))]
mod replay;
pub(crate) use replay::AnalyzerReplayRegistry;
#[cfg(feature = "test-support")]
pub mod definition;
#[cfg(not(feature = "test-support"))]
mod definition;

pub(super) use definition::AnalyzerReader;

pub use definition::RecordedAnalyzerDefinition;
mod event;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecordedAnalyzer<D = RecordedAnalyzerDefinition, H = Vec<u8>> {
    pub id: u64,
    pub definition: D,
    pub history: Option<H>,
}
test_access! {

pub(crate) type BorrowedAnalyzer<'a> = RecordedAnalyzer<
    RecordedAnalyzerDefinition<&'a acacia_audio_core::SpeakerLayout>,
    BorrowedSnapshot<'a>,
>;
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordedAnalyzerCommand {
    pub target: EffectTarget,
    pub slot: usize,
    pub analyzer: Option<RecordedAnalyzer>,
}

impl RecordedAnalyzer {
    test_access! {
        pub(super) fn capture(analyzer: &dyn AudioAnalyzer) -> Option<Self> {
            let borrowed = Self::borrowed(analyzer)?;
            Some(Self {
                id: borrowed.id,
                definition: recorded_definition(
                    analyzer.recording()?,
                    acacia_audio_core::SpeakerLayout::clone,
                )?,
                history: match borrowed.history {
                    Some(history) => {
                        let mut bytes = Vec::with_capacity(history.byte_len());
                        if history.write(&mut bytes).ok()? != history.byte_len() {
                            return None;
                        }
                        Some(bytes)
                    }
                    None => None,
                },
            })
        }
    }

    pub(crate) fn borrowed(analyzer: &dyn AudioAnalyzer) -> Option<BorrowedAnalyzer<'_>> {
        let recording = analyzer.recording()?;
        Some(RecordedAnalyzer {
            id: recording.identity()?,
            definition: recorded_definition(recording, |layout| layout)?,
            history: if recording.processed() {
                Some(BorrowedSnapshot::analyzer(analyzer).ok()?)
            } else {
                None
            },
        })
    }
    test_access! {

        pub(crate) fn validate(&self) -> Result<(), AudioError> {
            if self.id == 0 {
                return Err(invalid("invalid analyzer identity"));
            }
            self.definition.validate()
        }
    }
}

// A checkpoint serializes the borrowed definition on the render thread, so
// it keeps the layout by reference instead of cloning it.
fn recorded_definition<'a, L>(
    recording: &'a dyn AnalyzerRecordingState,
    keep: impl Fn(&'a acacia_audio_core::SpeakerLayout) -> L,
) -> Option<RecordedAnalyzerDefinition<L>> {
    if let Some(recording) = recording.as_any().downcast_ref::<AnalysisRecording>() {
        return Some(match recording.definition() {
            RecordedAnalysisDefinition::Envelope {
                options,
                sample_rate,
            } => RecordedAnalyzerDefinition::Envelope {
                options: *options,
                sample_rate: *sample_rate,
            },
            RecordedAnalysisDefinition::Loudness {
                layout,
                sample_rate,
            } => RecordedAnalyzerDefinition::Loudness {
                layout: keep(layout),
                sample_rate: *sample_rate,
            },
            #[cfg(feature = "analysis")]
            RecordedAnalysisDefinition::Spectrum {
                options,
                sample_rate,
            } => RecordedAnalyzerDefinition::Spectrum {
                options: options.clone(),
                sample_rate: *sample_rate,
            },
            #[cfg(feature = "analysis")]
            RecordedAnalysisDefinition::ConstantQ {
                options,
                sample_rate,
            } => RecordedAnalyzerDefinition::ConstantQ {
                options: options.clone(),
                sample_rate: *sample_rate,
            },
            #[cfg(feature = "analysis")]
            RecordedAnalysisDefinition::Onset {
                options,
                sample_rate,
            } => RecordedAnalyzerDefinition::Onset {
                options: options.clone(),
                sample_rate: *sample_rate,
            },
        });
    }
    if let Some(recording) = recording.as_any().downcast_ref::<PcmRecording>() {
        return Some(match recording.definition() {
            RecordedPcmDefinition::Recording {
                format,
                options,
                layout,
            } => RecordedAnalyzerDefinition::Recording {
                format: *format,
                options: *options,
                layout: keep(layout),
            },
            RecordedPcmDefinition::Pcm { format, options } => RecordedAnalyzerDefinition::Pcm {
                format: *format,
                options: *options,
            },
        });
    }
    #[cfg(feature = "wav")]
    if let Some(recording) = recording
        .as_any()
        .downcast_ref::<acacia_audio_mixer::mixer::capture::FileCaptureRecording>(
    ) {
        let definition = recording.definition();
        return Some(RecordedAnalyzerDefinition::FileCapture {
            layout: keep(&definition.layout),
            sample_rate: definition.sample_rate,
            options: definition.options.clone(),
        });
    }
    None
}

impl RecordedAnalyzerCommand {
    test_access! {
        pub(super) fn capture(command: &AudioCommand) -> Option<Self> {
            let (target, slot, analyzer) = match command {
                AudioCommand::SetBusAnalyzer {
                    bus,
                    slot,
                    analyzer,
                } => (EffectTarget::Bus(*bus), *slot, analyzer),
                AudioCommand::SetVoiceAnalyzer {
                    voice_id,
                    slot,
                    analyzer,
                } => (EffectTarget::Voice(*voice_id), *slot, analyzer),
                _ => return None,
            };
            Some(Self {
                target,
                slot,
                analyzer: match analyzer {
                    Some(analyzer) => Some(RecordedAnalyzer::capture(analyzer.as_ref())?),
                    None => None,
                },
            })
        }
    }
    test_access! {

        pub(super) fn validate(&self) -> Result<(), AudioError> {
            let slots = match self.target {
                EffectTarget::Bus(_) => acacia_audio_analysis::MAX_BUS_ANALYZERS,
                EffectTarget::Voice(_) => acacia_audio_pcm::MAX_SUBSCRIPTIONS,
            };
            if self.slot >= slots {
                return Err(invalid("invalid analyzer slot"));
            }
            if let Some(analyzer) = &self.analyzer {
                analyzer.validate()?;
            }
            Ok(())
        }
    }

    pub(super) fn prepare(
        self,
        registry: &mut AnalyzerReplayRegistry,
    ) -> Result<AudioCommand, AudioError> {
        self.validate()?;
        let analyzer = self
            .analyzer
            .map(|analyzer| registry.prepare(analyzer))
            .transpose()?;
        Ok(match self.target {
            EffectTarget::Bus(bus) => AudioCommand::SetBusAnalyzer {
                bus,
                slot: self.slot,
                analyzer,
            },
            EffectTarget::Voice(voice_id) => AudioCommand::SetVoiceAnalyzer {
                voice_id,
                slot: self.slot,
                analyzer,
            },
        })
    }
}

pub(super) fn attach(command: &mut AudioCommand, buffer: Option<&Arc<InputCaptureBuffer>>) {
    let mut attach = |analyzer: &mut Option<Box<dyn AudioAnalyzer>>| {
        if let Some(recording) = analyzer
            .as_mut()
            .and_then(|analyzer| analyzer.recording_mut())
        {
            recording.replace_trace(buffer.map(AnalyzerTrace::capture));
        }
    };
    match command {
        AudioCommand::SetBusAnalyzer { analyzer, .. }
        | AudioCommand::SetVoiceAnalyzer { analyzer, .. } => attach(analyzer),
        AudioCommand::SetBusGraph { graph } => {
            for bus in &mut graph.buses {
                bus.analyzers.iter_mut().for_each(&mut attach);
            }
        }
        AudioCommand::TransitionGroup(group) => {
            for voice in group.voices.iter_mut().flatten() {
                voice.pcm.iter_mut().for_each(&mut attach);
            }
        }
        _ => {}
    }
}
