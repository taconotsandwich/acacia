use acacia_audio_core::{AudioError, AudioMemory, AudioMemoryCategory, BusId, SpeakerLayout};
use acacia_audio_device::{AudioMixer, AudioState};
use acacia_audio_mixer::mixer::analysis::AudioAnalyzer;
use acacia_audio_mixer::{analysis::EnvelopeOptions, command::AudioCommand, config::AudioConfig};
use acacia_audio_mixer::{
    analysis::envelope::EnvelopeAnalyzer, analysis::envelope::EnvelopeShared,
    analysis::loudness::LoudnessAnalyzer, analysis::loudness::LoudnessShared,
};
use std::sync::Arc;

enum Reading {
    Envelope(Arc<EnvelopeShared>),
    Loudness(Arc<LoudnessShared>),
}

impl Reading {
    fn ready(&self) -> bool {
        match self {
            Self::Envelope(value) => value.read().is_some(),
            Self::Loudness(value) => value.read().is_some(),
        }
    }
}

#[test]
fn fixed_analyzers_keep_shared_results_charged_after_reclamation() {
    for loudness in [false, true] {
        let memory = AudioMemory::default();
        let (mut analyzer, reading): (Box<dyn AudioAnalyzer>, Reading) = if loudness {
            let analyzer =
                LoudnessAnalyzer::new(48_000, &SpeakerLayout::stereo(), Some(&memory)).unwrap();
            let reading = Reading::Loudness(analyzer.shared());
            (Box::new(analyzer), reading)
        } else {
            let analyzer =
                EnvelopeAnalyzer::new(&EnvelopeOptions::default(), 48_000, Some(&memory)).unwrap();
            let reading = Reading::Envelope(analyzer.shared());
            (Box::new(analyzer), reading)
        };
        let retained = memory.usage(None).reserved_bytes;
        assert!(retained > 0);
        let samples = [0.25; 9600];
        let operations =
            acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
                analyzer.analyze(&samples, 2, 48_000, 0);
            });
        assert_eq!((operations.allocations, operations.deallocations), (0, 0));
        assert!(reading.ready());
        drop(analyzer);
        let shared = memory.usage(None).reserved_bytes;
        assert!(shared > 0 && shared < retained);
        assert!(reading.ready());
        drop(reading);
        assert_eq!(memory.usage(None).reserved_bytes, 0);
    }
}

fn start(mixer: &mut AudioMixer, loudness: bool) -> Result<(), AudioError> {
    if loudness {
        mixer.start_loudness(BusId(0))
    } else {
        mixer.start_envelope(BusId(0), &EnvelopeOptions::default())
    }
}

fn running(mixer: &AudioMixer, loudness: bool) -> bool {
    if loudness {
        mixer.loudness_running(BusId(0))
    } else {
        mixer.envelope_running(BusId(0))
    }
}

#[test]
fn fixed_tap_admission_and_replacement_roll_back_without_disturbing_the_live_tap() {
    for loudness in [false, true] {
        for category in [None, Some(AudioMemoryCategory::Analysis)] {
            let config = AudioConfig::default();
            let (sender, receiver) = crossbeam_channel::bounded(1);
            let state = AudioState::new(sender.clone(), &config);
            let mut mixer = AudioMixer::new(&state, &config).unwrap();
            let memory = state.memory();
            let baseline = memory.usage(None).reserved_bytes;
            memory
                .set_limit(category, memory.usage(category).reserved_bytes)
                .unwrap();
            assert!(matches!(
                start(&mut mixer, loudness),
                Err(AudioError::MemoryBudget { .. })
            ));
            assert!(receiver.is_empty());
            assert!(!running(&mixer, loudness));
            assert_eq!(memory.usage(None).reserved_bytes, baseline);

            memory.set_limit(category, u64::MAX).unwrap();
            start(&mut mixer, loudness).unwrap();
            let command = receiver.try_recv().unwrap();
            let retained = memory.usage(None).reserved_bytes;
            assert!(retained > baseline);
            memory
                .set_limit(category, memory.usage(category).reserved_bytes)
                .unwrap();
            assert!(matches!(
                start(&mut mixer, loudness),
                Err(AudioError::MemoryBudget { .. })
            ));
            assert!(receiver.is_empty());
            assert!(running(&mixer, loudness));
            assert_eq!(memory.usage(None).reserved_bytes, retained);

            memory.set_limit(category, u64::MAX).unwrap();
            sender
                .send(AudioCommand::SetBusAnalyzer {
                    bus: BusId(0),
                    slot: 0,
                    analyzer: None,
                })
                .unwrap();
            assert!(matches!(
                start(&mut mixer, loudness),
                Err(AudioError::CommandQueueFull)
            ));
            assert!(running(&mixer, loudness));
            assert_eq!(memory.usage(None).reserved_bytes, retained);
            drop(receiver.try_recv().unwrap());
            if loudness {
                mixer.stop_loudness(BusId(0)).unwrap();
            } else {
                mixer.stop_envelope(BusId(0)).unwrap();
            }
            assert!(!running(&mixer, loudness));
            assert_eq!(memory.usage(None).reserved_bytes, retained);
            drop(command);
            assert_eq!(memory.usage(None).reserved_bytes, baseline);
            drop(mixer);
            drop(state);
            assert_eq!(memory.usage(None).reserved_bytes, 0);
        }
    }
}
