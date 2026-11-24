use super::{
    observations::InputCaptureBuffer, processor_snapshot::BorrowedSnapshot, replay::invalid,
};
use crate::{AudioCommand, analysis::AudioAnalyzer};
use acacia_audio_clock::EffectTarget;
use acacia_audio_core::AudioError;
use serde::{Deserialize, Serialize};
use std::sync::{
    Arc,
    atomic::{AtomicU64, AtomicUsize, Ordering},
};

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
#[cfg(feature = "test-support")]
pub mod event;
#[cfg(not(feature = "test-support"))]
mod event;
pub use event::{
    RecordedAnalyzerBlock, RecordedAnalyzerEvent, RecordedClipWrite, RecordedFileWrite,
};
#[cfg(feature = "test-support")]
pub mod pcm;
#[cfg(not(feature = "test-support"))]
mod pcm;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecordedAnalyzer<D = RecordedAnalyzerDefinition, H = Vec<u8>> {
    pub id: u64,
    pub definition: D,
    pub history: Option<H>,
}
test_access! {

pub(crate) type BorrowedAnalyzer<'a> =
    RecordedAnalyzer<&'a RecordedAnalyzerDefinition, BorrowedSnapshot<'a>>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordedAnalyzerObservation {
    pub analyzer: u64,
    pub event: RecordedAnalyzerEvent,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordedAnalyzerCommand {
    pub target: EffectTarget,
    pub slot: usize,
    pub analyzer: Option<RecordedAnalyzer>,
}

#[derive(Debug)]
struct AnalyzerReplay {
    observations: acacia_audio_core::memory::buffer::DspBuffer<RecordedAnalyzerObservation>,
    cursor: AtomicUsize,
    failed: Arc<super::graph_replay::ReplayFailure>,
    _storage: acacia_audio_core::memory::MemoryReservation,
}
test_access! {

#[derive(Debug)]
pub(super) struct AnalyzerTrace {
    id: u64,
    capture: Option<Arc<InputCaptureBuffer>>,
    replay: Option<Arc<AnalyzerReplay>>,
}
}

impl AnalyzerTrace {
    test_access! {
        pub(super) fn capture(buffer: &Arc<InputCaptureBuffer>) -> Self {
            static NEXT_ANALYZER: AtomicU64 = AtomicU64::new(1);
            Self {
                id: NEXT_ANALYZER.fetch_add(1, Ordering::Relaxed),
                capture: Some(Arc::clone(buffer)),
                replay: None,
            }
        }
    }
}

/// Capture support retained beside a built-in analyzer's processing state.
#[derive(Debug)]
pub struct AnalyzerRecording {
    definition: RecordedAnalyzerDefinition,
    processed: bool,
    trace: Option<AnalyzerTrace>,
}

impl AnalyzerRecording {
    test_access! {
        pub(crate) fn definition(&self) -> &RecordedAnalyzerDefinition {
            &self.definition
        }
    }

    pub(crate) fn new(definition: RecordedAnalyzerDefinition) -> Self {
        Self {
            definition,
            processed: false,
            trace: None,
        }
    }

    pub(crate) fn observe(
        &mut self,
        samples: usize,
        channels: usize,
        sample_rate: u32,
        dsp_sample: u64,
        reset: bool,
    ) -> bool {
        self.processed = true;
        let Some(trace) = &self.trace else {
            return reset;
        };
        let block = RecordedAnalyzerBlock {
            samples,
            channels,
            sample_rate,
            dsp_sample,
            reset,
        };
        if let Some(replay) = &trace.replay {
            let cursor = replay.cursor.fetch_add(1, Ordering::Relaxed);
            if let Some(RecordedAnalyzerObservation {
                event: RecordedAnalyzerEvent::Block(expected),
                ..
            }) = replay.observations.get(cursor)
                && *expected
                    == (RecordedAnalyzerBlock {
                        reset: expected.reset,
                        ..block
                    })
            {
                return expected.reset;
            }
            replay.failed.value.store(true, Ordering::Relaxed);
            return false;
        }
        if let Some(capture) = &trace.capture {
            capture.record_analyzer(RecordedAnalyzerObservation {
                analyzer: trace.id,
                event: RecordedAnalyzerEvent::Block(block),
            });
        }
        reset
    }
    test_access! {

        #[cfg(feature = "analysis")]
        pub(crate) fn onset(&mut self, event: crate::OnsetEvent, send: impl FnOnce() -> bool) -> bool {
            self.processed = true;
            let Some(trace) = &self.trace else {
                return send();
            };
            let observation = |accepted| RecordedAnalyzerEvent::Onset {
                dsp_sample: event.dsp_sample,
                strength_bits: event.strength.to_bits(),
                sample_rate: event.sample_rate,
                accepted,
            };
            if let Some(replay) = &trace.replay {
                let cursor = replay.cursor.fetch_add(1, Ordering::Relaxed);
                if let Some(RecordedAnalyzerObservation {
                    event: expected @ RecordedAnalyzerEvent::Onset { accepted, .. },
                    ..
                }) = replay.observations.get(cursor)
                    && *expected == observation(*accepted)
                {
                    if !*accepted {
                        return false;
                    }
                    if send() {
                        return true;
                    }
                }
                replay.failed.value.store(true, Ordering::Relaxed);
                return false;
            }
            let accepted = send();
            if let Some(capture) = &trace.capture {
                capture.record_analyzer(RecordedAnalyzerObservation {
                    analyzer: trace.id,
                    event: observation(accepted),
                });
            }
            accepted
        }
    }

    pub(crate) fn used(&mut self) {
        self.processed = true;
    }

    pub(super) fn replace_trace(&mut self, trace: AnalyzerTrace) -> Option<AnalyzerTrace> {
        self.trace.replace(trace)
    }

    pub(super) fn identity(&self) -> Option<u64> {
        self.trace.as_ref().map(|trace| trace.id)
    }
}

impl RecordedAnalyzer {
    test_access! {
        pub(super) fn capture(analyzer: &dyn AudioAnalyzer) -> Option<Self> {
            let borrowed = Self::borrowed(analyzer)?;
            Some(Self {
                id: borrowed.id,
                definition: borrowed.definition.clone(),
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
            definition: &recording.definition,
            history: if recording.processed {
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
                EffectTarget::Bus(_) => crate::analysis::MAX_BUS_ANALYZERS,
                EffectTarget::Voice(_) => crate::pcm::MAX_SUBSCRIPTIONS,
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
            recording.trace = buffer.map(AnalyzerTrace::capture);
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
