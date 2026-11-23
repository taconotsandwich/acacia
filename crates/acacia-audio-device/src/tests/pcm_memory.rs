use super::*;
use crate::{AudioCommand, AudioConfig, AudioMixer, AudioState};
use acacia_audio_core::{AudioMemory, AudioMemoryCategory, BusId};
use acacia_audio_mixer::mixer::analysis::AudioAnalyzer;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

fn format() -> AudioPcmFormat {
    AudioPcmFormat {
        sample_rate: 48_000,
        channels: 2,
    }
}

fn options() -> AudioPcmOptions {
    AudioPcmOptions {
        capacity_frames: 16,
    }
}

#[test]
fn pcm_budget_rejection_precedes_allocation() {
    for category in [None, Some(AudioMemoryCategory::Analysis)] {
        let memory = AudioMemory::default();
        memory.set_limit(category, 0).unwrap();
        let clock = Arc::new(DspClock::new(48_000));
        let operations = measure_memory_operations(|| {
            assert!(matches!(
                subscribe(format(), clock.clone(), options(), Some(&memory)),
                Err(AudioError::MemoryBudget { .. })
            ));
        });
        assert_eq!((operations.allocations, operations.deallocations), (0, 0));
        assert_eq!(memory.usage(None).reserved_bytes, 0);
        assert_eq!(memory.usage(None).rejected_allocations, 1);
    }
}

#[test]
fn pcm_ring_admission_failure_releases_the_prepared_tap_reservation() {
    let memory = AudioMemory::default();
    let clock = Arc::new(DspClock::new(48_000));
    let (tap, reader) = subscribe(format(), clock.clone(), options(), Some(&memory)).unwrap();
    let needed = memory.usage(None).reserved_bytes;
    drop(tap);
    drop(reader);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    memory.set_limit(None, needed - 1).unwrap();
    let operations = measure_memory_operations(|| {
        assert!(matches!(
            subscribe(format(), clock.clone(), options(), Some(&memory)),
            Err(AudioError::MemoryBudget { .. })
        ));
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn pcm_storage_stays_charged_until_both_endpoints_release_it() {
    for reader_first in [false, true] {
        let memory = AudioMemory::default();
        let (mut tap, mut reader) = subscribe(
            format(),
            Arc::new(DspClock::new(48_000)),
            options(),
            Some(&memory),
        )
        .unwrap();
        let metadata = reader.reader.shared().clone();
        let live = memory.usage(None).reserved_bytes;
        assert!(live > 0);
        let operations = measure_memory_operations(|| tap.analyze(&[0.25; 8], 2, 48_000, 90));
        assert_eq!((operations.allocations, operations.deallocations), (0, 0));
        if reader_first {
            drop(reader);
            assert_eq!(memory.usage(None).reserved_bytes, live);
            drop(tap);
        } else {
            drop(tap);
            let retained = memory.usage(None).reserved_bytes;
            assert!(retained > 0 && retained < live);
            let mut output = [0.0; 8];
            let operations = measure_memory_operations(|| {
                assert_eq!(reader.read(&mut output).unwrap().frames, 4);
            });
            assert_eq!((operations.allocations, operations.deallocations), (0, 0));
            assert_eq!(output, [0.25; 8]);
            drop(reader);
        }
        let metadata_only = memory.usage(None).reserved_bytes;
        assert!(metadata_only > 0 && metadata_only < live);
        assert_eq!(
            metadata_only,
            size_of::<acacia_audio_mixer::input::ring::CaptureShared>() as u64
        );
        drop(metadata);
        assert_eq!(memory.usage(None).reserved_bytes, 0);
    }
}

fn start(
    audio: &mut AudioState,
    mixer: &mut AudioMixer,
    voice: Option<acacia_audio_core::VoiceId>,
) -> Result<AudioPcmSubscription, AudioError> {
    match voice {
        Some(voice) => audio.subscribe_pcm(voice, options()),
        None => mixer.subscribe_pcm(BusId(0), options()),
    }
}

#[test]
fn live_pcm_admission_and_full_command_queue_leave_existing_subscription_intact() {
    for voice_tap in [false, true] {
        for category in [None, Some(AudioMemoryCategory::Analysis)] {
            let config = AudioConfig {
                buffer_size: 8,
                ..Default::default()
            };
            let (sender, receiver) = crossbeam_channel::bounded(1);
            let mut audio = AudioState::new(sender.clone(), &config);
            let mut mixer = AudioMixer::new(&audio, &config).unwrap();
            let clip = acacia_audio_core::AudioClip::buffered(
                Arc::from([0.25; 8]),
                48_000,
                1,
                8,
                8.0 / 48_000.0,
            );
            let voice = voice_tap.then(|| audio.play(&clip, &Default::default()).unwrap());
            let _voice_command = receiver.try_recv().ok();
            let memory = audio.memory();
            let before = memory.usage(None).reserved_bytes;
            memory
                .set_limit(category, memory.usage(category).reserved_bytes)
                .unwrap();
            assert!(matches!(
                start(&mut audio, &mut mixer, voice),
                Err(AudioError::MemoryBudget { .. })
            ));
            assert!(receiver.is_empty());
            assert_eq!(memory.usage(None).reserved_bytes, before);
            memory.set_limit(category, u64::MAX).unwrap();
            let subscription = start(&mut audio, &mut mixer, voice).unwrap();
            let command = receiver.try_recv().unwrap();
            let live = memory.usage(None).reserved_bytes;
            assert!(live > before);
            sender
                .send(AudioCommand::SetBusAnalyzer {
                    bus: BusId(0),
                    slot: 0,
                    analyzer: None,
                })
                .unwrap();
            assert!(matches!(
                start(&mut audio, &mut mixer, voice),
                Err(AudioError::CommandQueueFull)
            ));
            assert_eq!(memory.usage(None).reserved_bytes, live);
            assert!(!subscription.status().finished);
            drop(receiver.try_recv().unwrap());
            drop(command);
            assert!(subscription.status().finished);
            assert!(memory.usage(None).reserved_bytes > before);
            drop(subscription);
            if voice_tap {
                audio.reap_pcm();
            } else {
                mixer.reap_pcm();
            }
            drop(receiver.try_recv().unwrap());
            assert_eq!(memory.usage(None).reserved_bytes, before);
        }
    }
}
