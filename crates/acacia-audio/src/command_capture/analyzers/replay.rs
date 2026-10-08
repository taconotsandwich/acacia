use super::definition::AnalyzerReader;
use super::*;
use crate::command_capture::{
    AudioCommandDisposition, AudioCommandRecord, RecordedAudioCommand, RecordedMixerCommand,
};
use std::collections::BTreeMap;

#[derive(Default)]
pub(super) struct ReplayCapacity {
    #[cfg(feature = "analysis")]
    pub(super) events: usize,
    pub(super) pcm_frames: usize,
    pub(super) pcm_blocks: usize,
}

pub(crate) struct AnalyzerReplayRegistry {
    memory: crate::AudioMemory,
    traces: BTreeMap<u64, (RecordedAnalyzerDefinition, Arc<AnalyzerReplay>)>,
    progress: Vec<Arc<AnalyzerReplay>>,
    readers: BTreeMap<u64, AnalyzerReader>,
    failed: Arc<AtomicBool>,
}

impl AnalyzerReplayRegistry {
    pub(in crate::command_capture) fn memory(&self) -> &crate::AudioMemory {
        &self.memory
    }

    pub(in crate::command_capture) fn new(
        commands: &[AudioCommandRecord],
        observations: Vec<RecordedAnalyzerObservation>,
        initial: Option<&crate::RecordedMixerState>,
        memory: &crate::AudioMemory,
    ) -> Result<Self, AudioError> {
        let mut definitions = BTreeMap::new();
        let mut register = |recorded: &RecordedAnalyzer| -> Result<(), AudioError> {
            recorded.validate()?;
            if definitions
                .insert(recorded.id, recorded.definition.clone())
                .is_some()
            {
                return Err(invalid("duplicate recorded analyzer identity"));
            }
            Ok(())
        };
        if let Some(initial) = initial {
            for analyzer in initial.analyzers() {
                if analyzer.history.is_none() {
                    return Err(invalid("initial analyzer requires its processing state"));
                }
                register(analyzer)?;
            }
        }
        for record in commands
            .iter()
            .filter(|record| record.disposition == AudioCommandDisposition::Dispatched)
        {
            match &record.command {
                RecordedAudioCommand::Analyzer { command } => {
                    if let Some(analyzer) = &command.analyzer {
                        register(analyzer)?;
                    }
                }
                RecordedAudioCommand::Mixer { command } => {
                    if let RecordedMixerCommand::SetBusGraph { graph } = command.as_ref() {
                        for analyzer in graph
                            .buses
                            .iter()
                            .flat_map(|bus| bus.analyzers.iter().flatten())
                        {
                            register(analyzer)?;
                        }
                    }
                }
                RecordedAudioCommand::Transition { transition } => {
                    for analyzer in transition
                        .voices
                        .iter()
                        .flat_map(|voice| voice.analyzers.iter().flatten())
                    {
                        register(analyzer)?;
                    }
                }
                _ => {}
            }
        }
        let mut events: BTreeMap<_, Vec<_>> =
            definitions.keys().map(|id| (*id, Vec::new())).collect();
        for observation in observations {
            let Some(definition) = definitions.get(&observation.analyzer) else {
                return Err(invalid(
                    "analyzer observation requires an unrecorded resource",
                ));
            };
            observation.event.validate(definition)?;
            events
                .get_mut(&observation.analyzer)
                .expect("registered analyzer")
                .push(observation);
        }
        let failed = Arc::new(AtomicBool::new(false));
        let traces: BTreeMap<_, _> = definitions
            .into_iter()
            .map(|(id, definition)| {
                let trace = Arc::new(AnalyzerReplay {
                    observations: events
                        .remove(&id)
                        .expect("registered analyzer")
                        .into_boxed_slice(),
                    cursor: AtomicUsize::new(0),
                    failed: Arc::clone(&failed),
                });
                (id, (definition, trace))
            })
            .collect();
        let progress = traces
            .values()
            .map(|(_, trace)| Arc::clone(trace))
            .collect();
        Ok(Self {
            memory: memory.clone(),
            traces,
            progress,
            readers: BTreeMap::new(),
            failed,
        })
    }

    pub(in crate::command_capture) fn failed(&self) -> bool {
        self.failed.load(Ordering::Relaxed)
    }
    pub(in crate::command_capture) fn complete(&self) -> bool {
        self.progress
            .iter()
            .all(|trace| trace.cursor.load(Ordering::Relaxed) == trace.observations.len())
    }
    pub(in crate::command_capture) fn reader(&self, id: u64) -> Option<&AnalyzerReader> {
        self.readers.get(&id)
    }
    pub(in crate::command_capture) fn reader_mut(
        &mut self,
        id: u64,
    ) -> Option<&mut AnalyzerReader> {
        self.readers.get_mut(&id)
    }

    pub(in crate::command_capture) fn take_recording(
        &mut self,
        id: u64,
    ) -> Option<crate::AudioRecordedClip> {
        if !matches!(self.readers.get(&id), Some(AnalyzerReader::Recording(_))) {
            return None;
        }
        let AnalyzerReader::Recording(recording) = self.readers.remove(&id)? else {
            unreachable!()
        };
        Some(recording.finish())
    }

    pub(in crate::command_capture) fn prepare(
        &mut self,
        recorded: RecordedAnalyzer,
    ) -> Result<Box<dyn AudioAnalyzer>, AudioError> {
        let Some((definition, trace)) = self.traces.remove(&recorded.id) else {
            return Err(invalid("analyzer identity already consumed"));
        };
        if definition != recorded.definition {
            return Err(invalid("analyzer recipe changed its definition"));
        }
        let mut capacity = ReplayCapacity::default();
        for observation in &trace.observations {
            match observation.event {
                #[cfg(feature = "analysis")]
                RecordedAnalyzerEvent::Onset { accepted: true, .. } => capacity.events += 1,
                RecordedAnalyzerEvent::PcmWrite { accepted, .. }
                | RecordedAnalyzerEvent::FileWrite(RecordedFileWrite { accepted, .. })
                | RecordedAnalyzerEvent::ClipWrite(RecordedClipWrite { accepted, .. })
                    if accepted > 0 =>
                {
                    capacity.pcm_frames = capacity
                        .pcm_frames
                        .checked_add(accepted)
                        .ok_or_else(|| invalid("PCM replay storage size overflow"))?;
                    capacity.pcm_blocks += 1;
                }
                _ => {}
            }
        }
        let (mut analyzer, reader) = definition.build(capacity, &self.memory)?;
        if let Some(history) = recorded.history {
            analyzer
                .restore_snapshot(&history)
                .map_err(|_| invalid("invalid analyzer processing state"))?;
        }
        analyzer.recording_mut().expect("built-in analyzer").trace = Some(AnalyzerTrace {
            id: recorded.id,
            capture: None,
            replay: Some(trace),
        });
        self.readers.insert(recorded.id, reader);
        Ok(analyzer)
    }
}
