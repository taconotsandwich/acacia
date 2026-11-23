use acacia_audio_core::{AudioError, AudioMemory, AudioMemoryCategory, BusId};
use acacia_audio_device::{AudioMixer, AudioState};
use acacia_audio_mixer::mixer::analysis::AudioAnalyzer;
use acacia_audio_mixer::{
    analysis::ConstantQOptions, analysis::ConstantQSnapshot, analysis::SpectrumOptions,
    analysis::SpectrumSnapshot, command::AudioCommand, config::AudioConfig,
};
use acacia_audio_mixer::{
    analysis::constant_q::ConstantQAnalyzer, analysis::constant_q::ConstantQShared,
    analysis::spectrum::SpectrumAnalyzer, analysis::spectrum::SpectrumShared,
};
use std::sync::Arc;

fn spectrum_options() -> SpectrumOptions {
    SpectrumOptions {
        window_size: 256,
        hop_size: 64,
        ..Default::default()
    }
}

fn constant_q_options() -> ConstantQOptions {
    ConstantQOptions {
        min_hz: 500.0,
        bands: 12,
        hop_size: 64,
        ..Default::default()
    }
}

#[test]
fn spectrum_plan_storage_covers_preparation_allocations_and_releases_with_the_analyzer() {
    for window_size in [128, 256, 2048, 16384] {
        let memory = AudioMemory::default();
        let options = SpectrumOptions {
            window_size,
            hop_size: window_size / 4,
            ..Default::default()
        };
        let mut analyzer = None;
        let operations =
            acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
                analyzer = Some(SpectrumAnalyzer::new(&options, 48_000, Some(&memory)).unwrap());
            });
        let admitted = memory.usage(None).reserved_bytes;
        assert!(
            operations.allocated_bytes <= admitted,
            "{window_size} frames: allocated {} bytes, admitted {admitted}",
            operations.allocated_bytes
        );
        drop(analyzer);
        assert_eq!(memory.usage(None).reserved_bytes, 0);
    }
}

enum Reading {
    Spectrum(Arc<SpectrumShared>),
    ConstantQ(Arc<ConstantQShared>),
}

impl Reading {
    fn ready(&self) -> bool {
        match self {
            Self::Spectrum(value) => value.read_into(&mut SpectrumSnapshot::default()),
            Self::ConstantQ(value) => value.read_into(&mut ConstantQSnapshot::default()),
        }
    }
}

fn prepare(
    constant_q: bool,
    memory: &AudioMemory,
) -> Result<(Box<dyn AudioAnalyzer>, Reading), AudioError> {
    if constant_q {
        let analyzer = ConstantQAnalyzer::new(&constant_q_options(), 48_000, Some(memory))?;
        let reading = Reading::ConstantQ(analyzer.shared());
        Ok((Box::new(analyzer), reading))
    } else {
        let analyzer = SpectrumAnalyzer::new(&spectrum_options(), 48_000, Some(memory))?;
        let reading = Reading::Spectrum(analyzer.shared());
        Ok((Box::new(analyzer), reading))
    }
}

#[test]
fn spectral_admission_precedes_buffer_allocation_and_readers_retain_their_charge() {
    for constant_q in [false, true] {
        let memory = AudioMemory::default();
        let category = Some(AudioMemoryCategory::Analysis);
        memory.set_limit(category, 0).unwrap();
        let operations =
            acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
                assert!(matches!(
                    prepare(constant_q, &memory),
                    Err(AudioError::MemoryBudget { .. })
                ));
            });
        assert_eq!((operations.allocations, operations.deallocations), (0, 0));
        assert_eq!(memory.usage(None).reserved_bytes, 0);
        memory.set_limit(category, u64::MAX).unwrap();
        let (mut analyzer, reading) = prepare(constant_q, &memory).unwrap();
        let retained = memory.usage(None).reserved_bytes;
        let samples = [0.25; 512];
        let operations =
            acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
                analyzer.analyze(&samples, 1, 48_000, 0);
                analyzer.reset();
                analyzer.analyze(&samples, 1, 48_000, 512);
            });
        assert_eq!((operations.allocations, operations.deallocations), (0, 0));
        assert!(reading.ready());
        drop(analyzer);
        let shared = memory.usage(None).reserved_bytes;
        assert!(shared > 0 && shared < retained);
        assert!(memory.set_limit(category, 0).is_err());
        assert!(reading.ready());
        drop(reading);
        assert_eq!(memory.usage(None).reserved_bytes, 0);
    }
}

fn start(mixer: &mut AudioMixer, constant_q: bool) -> Result<(), AudioError> {
    if constant_q {
        mixer.start_constant_q(BusId(0), &constant_q_options())
    } else {
        mixer.start_spectrum(BusId(0), &spectrum_options())
    }
}

fn stop(mixer: &mut AudioMixer, constant_q: bool) -> Result<(), AudioError> {
    if constant_q {
        mixer.stop_constant_q(BusId(0))
    } else {
        mixer.stop_spectrum(BusId(0))
    }
}

fn running(mixer: &AudioMixer, constant_q: bool) -> bool {
    if constant_q {
        mixer.constant_q_running(BusId(0))
    } else {
        mixer.spectrum_running(BusId(0))
    }
}

#[test]
fn spectral_replacement_needs_overlap_headroom_and_queue_failure_preserves_the_live_tap() {
    for constant_q in [false, true] {
        let config = AudioConfig::default();
        let (sender, receiver) = crossbeam_channel::bounded(1);
        let state = AudioState::new(sender.clone(), &config);
        let memory = state.memory();
        let mut mixer = AudioMixer::new(&state, &config).unwrap();
        let baseline = memory.usage(None).reserved_bytes;
        start(&mut mixer, constant_q).unwrap();
        let old = receiver.try_recv().unwrap();
        let retained = memory.usage(None).reserved_bytes;
        memory.set_limit(None, retained).unwrap();
        assert!(matches!(
            start(&mut mixer, constant_q),
            Err(AudioError::MemoryBudget { .. })
        ));
        assert!(receiver.is_empty());
        assert!(running(&mixer, constant_q));
        assert_eq!(memory.usage(None).reserved_bytes, retained);

        memory.set_limit(None, u64::MAX).unwrap();
        sender
            .send(AudioCommand::SetBusAnalyzer {
                bus: BusId(0),
                slot: 0,
                analyzer: None,
            })
            .unwrap();
        assert!(matches!(
            start(&mut mixer, constant_q),
            Err(AudioError::CommandQueueFull)
        ));
        assert!(running(&mixer, constant_q));
        assert_eq!(memory.usage(None).reserved_bytes, retained);
        drop(receiver.try_recv().unwrap());
        start(&mut mixer, constant_q).unwrap();
        let replacement = receiver.try_recv().unwrap();
        assert!(memory.usage(None).reserved_bytes > retained);
        drop(old);
        assert_eq!(memory.usage(None).reserved_bytes, retained);
        stop(&mut mixer, constant_q).unwrap();
        assert!(!running(&mixer, constant_q));
        assert_eq!(memory.usage(None).reserved_bytes, retained);
        drop(replacement);
        assert_eq!(memory.usage(None).reserved_bytes, baseline);
        drop(mixer);
        drop(state);
        assert_eq!(memory.usage(None).reserved_bytes, 0);
    }
}
