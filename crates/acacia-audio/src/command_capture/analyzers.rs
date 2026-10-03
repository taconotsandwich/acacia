use super::{observations::InputCaptureBuffer, replay::invalid};
use crate::{AudioCommand, AudioError, EffectTarget, mixer::analysis::AudioAnalyzer};
use serde::{Deserialize, Serialize};
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
};

mod replay;
pub(crate) use replay::AnalyzerReplayRegistry;
mod definition;
pub(super) use definition::AnalyzerReader;
pub use definition::RecordedAnalyzerDefinition;
mod event;
pub use event::{
    RecordedAnalyzerBlock, RecordedAnalyzerEvent, RecordedClipWrite, RecordedFileWrite,
};
mod pcm;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecordedAnalyzer<D = RecordedAnalyzerDefinition> {
    pub id: u64,
    pub definition: D,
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
    observations: Box<[RecordedAnalyzerObservation]>,
    cursor: AtomicUsize,
    failed: Arc<AtomicBool>,
}

#[derive(Debug)]
struct AnalyzerTrace {
    id: u64,
    capture: Option<Arc<InputCaptureBuffer>>,
    replay: Option<Arc<AnalyzerReplay>>,
}

/// Capture support retained beside a built-in analyzer's processing state.
#[derive(Debug)]
pub struct AnalyzerRecording {
    definition: RecordedAnalyzerDefinition,
    processed: bool,
    trace: Option<AnalyzerTrace>,
}

impl AnalyzerRecording {
    #[cfg(feature = "analysis")]
    pub(crate) fn definition(&self) -> &RecordedAnalyzerDefinition {
        &self.definition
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
            replay.failed.store(true, Ordering::Relaxed);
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
            replay.failed.store(true, Ordering::Relaxed);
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

    pub(crate) fn used(&mut self) {
        self.processed = true;
    }

    fn capture(&self) -> Option<RecordedAnalyzer<&RecordedAnalyzerDefinition>> {
        if self.processed {
            return None;
        }
        Some(RecordedAnalyzer {
            id: self.trace.as_ref()?.id,
            definition: &self.definition,
        })
    }
}

impl RecordedAnalyzer {
    pub(super) fn capture(analyzer: &dyn AudioAnalyzer) -> Option<Self> {
        let borrowed = Self::borrowed(analyzer)?;
        Some(Self {
            id: borrowed.id,
            definition: borrowed.definition.clone(),
        })
    }

    pub(super) fn borrowed(
        analyzer: &dyn AudioAnalyzer,
    ) -> Option<RecordedAnalyzer<&RecordedAnalyzerDefinition>> {
        analyzer.recording()?.capture()
    }

    pub(super) fn validate(&self) -> Result<(), AudioError> {
        if self.id == 0 {
            return Err(invalid("invalid analyzer identity"));
        }
        self.definition.validate()
    }
}

impl RecordedAnalyzerCommand {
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

    pub(super) fn validate(&self) -> Result<(), AudioError> {
        let slots = match self.target {
            EffectTarget::Bus(_) => crate::mixer::analysis::MAX_BUS_ANALYZERS,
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
            static NEXT_ANALYZER: AtomicU64 = AtomicU64::new(1);
            recording.trace = buffer.map(|buffer| AnalyzerTrace {
                id: NEXT_ANALYZER.fetch_add(1, Ordering::Relaxed),
                capture: Some(Arc::clone(buffer)),
                replay: None,
            });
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
