use super::definition::AnalyzerReader;
use super::*;
use crate::command_capture::{
    AudioCommandDisposition, AudioCommandRecord, RecordedAudioCommand, RecordedMixerCommand,
};
use std::collections::BTreeMap;

pub(in crate::command_capture) struct AnalyzerReplayRegistry {
    traces: BTreeMap<u64, (RecordedAnalyzerDefinition, Arc<AnalyzerReplay>)>,
    progress: Vec<Arc<AnalyzerReplay>>,
    readers: BTreeMap<u64, AnalyzerReader>,
    failed: Arc<AtomicBool>,
}

impl AnalyzerReplayRegistry {
    pub(in crate::command_capture) fn new(
        commands: &[AudioCommandRecord],
        observations: Vec<RecordedAnalyzerObservation>,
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
            if observation.channels == 0
                || observation.channels > crate::MAX_AUDIO_CHANNELS
                || observation.sample_rate == 0
                || observation.sample_rate > 384000
                || observation.samples > 8192 * observation.channels
                || !observation.samples.is_multiple_of(observation.channels)
                || (observation.reset && !definition.allows_reset())
            {
                return Err(invalid("invalid recorded analyzer observation"));
            }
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
        let (mut analyzer, reader) = definition.build()?;
        analyzer.recording_mut().expect("built-in analyzer").trace = Some(AnalyzerTrace {
            id: recorded.id,
            capture: None,
            replay: Some(trace),
        });
        self.readers.insert(recorded.id, reader);
        Ok(analyzer)
    }
}
