use super::*;
use crate::command_capture::MixerCaptureDocument;
use crate::command_capture::analyzers::{MixerAnalyzerRecording, MixerAnalyzerTrace};
use acacia_audio_core::AudioMemory;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

fn recorded() -> RecordedAnalyzer {
    RecordedAnalyzer {
        id: 7,
        definition: RecordedAnalyzerDefinition::Loudness {
            layout: acacia_audio_core::SpeakerLayout::stereo(),
            sample_rate: 48_000,
        },
        history: None,
    }
}

fn commands() -> Vec<AudioCommandRecord<MixerCaptureDocument>> {
    vec![AudioCommandRecord {
        sequence: 0,
        submitted_dsp_sample: 0,
        disposition: AudioCommandDisposition::Dispatched,
        application: None,
        command: RecordedAudioCommand::Analyzer {
            command: Box::new(crate::command_capture::RecordedAnalyzerCommand {
                target: acacia_audio_clock::EffectTarget::Bus(acacia_audio_core::BusId(0)),
                slot: 0,
                analyzer: Some(recorded()),
            }),
        },
    }]
}

fn observations() -> Vec<RecordedAnalyzerObservation> {
    vec![RecordedAnalyzerObservation {
        analyzer: 7,
        event: RecordedAnalyzerEvent::Block(RecordedAnalyzerBlock {
            samples: 2,
            channels: 2,
            sample_rate: 48_000,
            dsp_sample: 0,
            reset: false,
        }),
    }]
}

#[test]
fn analyzer_history_storage_follows_its_trace_without_callback_allocations() {
    let commands = commands();
    let memory = AudioMemory::default();
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    let mut registry = None;
    let operations = measure_memory_operations(|| {
        registry =
            Some(AnalyzerReplayRegistry::new(&commands, observations(), None, &memory).unwrap());
    });
    assert_eq!(
        memory.usage(None).reserved_bytes,
        operations.allocated_bytes - operations.deallocated_bytes
    );
    let registry = registry.unwrap();
    let trace = Arc::clone(registry.entries[0].trace.as_ref().unwrap());
    drop(registry);
    assert!(memory.usage(None).reserved_bytes > 0);
    let mut recording = MixerAnalyzerRecording::new(RecordedAnalyzerDefinition::Envelope {
        options: Default::default(),
        sample_rate: 48_000,
    });
    recording.replace_trace(Some(Box::new(MixerAnalyzerTrace {
        id: 7,
        capture: None,
        replay: Some(Arc::clone(&trace)),
    })));
    let operations = measure_memory_operations(|| {
        assert!(!recording.observe(2, 2, 48_000, 0, false));
        assert!(!trace.failed.failed());
        assert!(!recording.observe(2, 2, 48_000, 1, false));
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert!(trace.failed.failed());
    drop(recording);
    drop(trace);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn analyzer_preparation_budget_failure_preserves_the_recipe_for_retry() {
    let memory = AudioMemory::default();
    let mut registry =
        AnalyzerReplayRegistry::new(&commands(), observations(), None, &memory).unwrap();
    let baseline = memory.usage(None).reserved_bytes;
    memory.set_limit(None, baseline).unwrap();
    assert!(matches!(
        registry.prepare(recorded()),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert_eq!(memory.usage(None).reserved_bytes, baseline);
    assert!(registry.reader(7).is_none());
    memory.set_limit(None, u64::MAX).unwrap();
    let mut analyzer = registry.prepare(recorded()).unwrap();
    assert!(matches!(
        registry.reader(7),
        Some(AnalyzerReader::Loudness(_))
    ));
    assert!(registry.prepare(recorded()).is_err());
    drop(registry);
    assert!(memory.usage(None).reserved_bytes > 0);
    analyzer.analyze(&[0.5, 0.5], 2, 48_000, 0);
    drop(analyzer);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn analyzer_registry_rejection_releases_definitions_and_histories() {
    let commands = commands();
    let memory = AudioMemory::default();
    drop(AnalyzerReplayRegistry::new(&commands, observations(), None, &memory).unwrap());
    let peak = memory.usage(None).peak_bytes;
    for limit in [0, peak - 1] {
        memory.set_limit(None, limit).unwrap();
        assert!(matches!(
            AnalyzerReplayRegistry::new(&commands, observations(), None, &memory),
            Err(AudioError::MemoryBudget { .. })
        ));
        assert_eq!(memory.usage(None).reserved_bytes, 0);
    }
    memory.set_limit(None, peak).unwrap();
    drop(AnalyzerReplayRegistry::new(&commands, observations(), None, &memory).unwrap());
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    let mut invalid = observations();
    invalid[0].analyzer = 999;
    assert!(AnalyzerReplayRegistry::new(&commands, invalid, None, &memory).is_err());
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}
