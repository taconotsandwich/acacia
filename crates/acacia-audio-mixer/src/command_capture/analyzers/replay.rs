use super::definition::AnalyzerReader;

use super::*;
use crate::command_capture::{AudioCommandDisposition, RecordedAudioCommand, RecordedMixerCommand};
use acacia_audio_capture_api::{AudioCommandRecord, RecordedClipWrite, RecordedFileWrite};
use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::memory::{
    MemoryReservation, arc_storage_bytes, buffer::DspBuffer, vector::DspVec,
};

#[derive(Default)]
pub(super) struct ReplayCapacity {
    #[cfg(feature = "analysis")]
    pub(super) events: usize,
    pub(super) pcm_frames: usize,
    pub(super) pcm_blocks: usize,
}
test_access! {

pub(crate) struct AnalyzerReplayRegistry {
    memory: acacia_audio_core::AudioMemory,
    entries: DspVec<ReplayAnalyzer>,
    failed: Arc<acacia_audio_capture_api::ReplayFailure>,
}
}

struct ReplayAnalyzer {
    id: u64,
    definition: RecordedAnalyzerDefinition,
    trace: Option<Arc<AnalyzerReplay>>,
    reader: Option<AnalyzerReader>,
    prepared: bool,
    _definition: MemoryReservation,
}

impl AnalyzerReplayRegistry {
    test_access! {
        pub(crate) fn memory(&self) -> &acacia_audio_core::AudioMemory {
            &self.memory
        }
    }
    test_access! {


        pub(in crate::command_capture) fn new(
            commands: &[AudioCommandRecord<crate::command_capture::MixerCaptureDocument>],
            observations: Vec<RecordedAnalyzerObservation>,
            initial: Option<&crate::RecordedMixerState>,
            memory: &acacia_audio_core::AudioMemory,
        ) -> Result<Self, AudioError> {
            let mut entries = DspVec::default();
            let mut register = |recorded: &RecordedAnalyzer| -> Result<(), AudioError> {
                recorded.validate()?;
                let index = match entries
                    .binary_search_by_key(&recorded.id, |entry: &ReplayAnalyzer| entry.id)
                {
                    Ok(_) => return Err(invalid("duplicate recorded analyzer identity")),
                    Err(index) => index,
                };
                entries.try_insert_with(index, memory, || {
                    let storage = memory.reserve(
                        acacia_audio_core::AudioMemoryCategory::Dsp,
                        recorded.definition.cloned_storage_bytes(),
                    )?;
                    Ok(ReplayAnalyzer {
                        id: recorded.id,
                        definition: recorded.definition.clone(),
                        trace: None,
                        reader: None,
                        prepared: false,
                        _definition: storage,
                    })
                })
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
            for observation in &observations {
                let index = entries
                    .binary_search_by_key(&observation.analyzer, |entry| entry.id)
                    .map_err(|_| invalid("analyzer observation requires an unrecorded resource"))?;
                super::event::validate_event(observation.event, &entries[index].definition)?;
            }
            let failed = acacia_audio_capture_api::ReplayFailure::new(memory)?;
            for entry in entries.iter_mut() {
                let storage = memory.reserve(
                    acacia_audio_core::AudioMemoryCategory::Dsp,
                    arc_storage_bytes::<AnalyzerReplay>() as u64,
                )?;
                let mut selected = observations
                    .iter()
                    .filter(|observation| observation.analyzer == entry.id);
                let count = selected.clone().count();
                let observations = DspBuffer::try_from_fn(count, memory, |_| {
                    Ok(*selected.next().expect("counted analyzer observations"))
                })?;
                entry.trace = Some(Arc::new(AnalyzerReplay {
                    observations,
                    cursor: AtomicUsize::new(0),
                    failed: Arc::clone(&failed),
                    _storage: storage,
                }));
            }
            Ok(Self {
                memory: memory.clone(),
                entries,
                failed,
            })
        }
    }

    pub(in crate::command_capture) fn failed(&self) -> bool {
        self.failed.failed()
    }
    pub(in crate::command_capture) fn complete(&self) -> bool {
        self.entries.iter().all(|entry| {
            let trace = entry.trace.as_ref().expect("prepared analyzer trace");
            trace.cursor.load(Ordering::Relaxed) == trace.observations.len()
        })
    }
    pub(in crate::command_capture) fn reader(&self, id: u64) -> Option<&AnalyzerReader> {
        let index = self
            .entries
            .binary_search_by_key(&id, |entry| entry.id)
            .ok()?;
        self.entries[index].reader.as_ref()
    }
    pub(in crate::command_capture) fn reader_mut(
        &mut self,
        id: u64,
    ) -> Option<&mut AnalyzerReader> {
        let index = self
            .entries
            .binary_search_by_key(&id, |entry| entry.id)
            .ok()?;
        self.entries[index].reader.as_mut()
    }

    pub(in crate::command_capture) fn take_recording(
        &mut self,
        id: u64,
    ) -> Option<acacia_audio_pcm::recording::AudioRecordedClip> {
        let index = self
            .entries
            .binary_search_by_key(&id, |entry| entry.id)
            .ok()?;
        if !matches!(
            self.entries[index].reader.as_ref(),
            Some(AnalyzerReader::Recording(_))
        ) {
            return None;
        }
        let AnalyzerReader::Recording(recording) = self.entries[index].reader.take()? else {
            unreachable!()
        };
        Some(recording.finish())
    }

    pub(crate) fn prepare(
        &mut self,
        recorded: RecordedAnalyzer,
    ) -> Result<Box<dyn AudioAnalyzer>, AudioError> {
        let index = self
            .entries
            .binary_search_by_key(&recorded.id, |entry| entry.id)
            .map_err(|_| invalid("analyzer identity already consumed"))?;
        let entry = &mut self.entries[index];
        if entry.prepared {
            return Err(invalid("analyzer identity already consumed"));
        }
        if entry.definition != recorded.definition {
            return Err(invalid("analyzer recipe changed its definition"));
        }
        let trace = entry.trace.as_ref().expect("prepared analyzer trace");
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
        let (mut analyzer, reader) = entry.definition.build(capacity, &self.memory)?;
        if let Some(history) = recorded.history {
            analyzer
                .restore_snapshot(&history)
                .map_err(|_| invalid("invalid analyzer processing state"))?;
        }
        analyzer
            .recording_mut()
            .expect("built-in analyzer")
            .replace_trace(Some(Box::new(MixerAnalyzerTrace {
                id: recorded.id,
                capture: None,
                replay: Some(Arc::clone(trace)),
            })));
        entry.reader = Some(reader);
        entry.prepared = true;
        Ok(analyzer)
    }
}

#[cfg(test)]
#[path = "../../tests/command_capture/analyzer_replay_memory.rs"]
mod memory_tests;
