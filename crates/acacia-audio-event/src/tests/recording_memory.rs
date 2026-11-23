use super::*;
use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::{AudioMemory, AudioMemoryCategory};
use acacia_audio_mixer::mixer::analysis::AudioAnalyzer;
use acacia_audio_mixer::pcm::recording::start;
use acacia_audio_mixer::pcm::recording::start_with_capacity;
use acacia_audio_mixer::{pcm::recording::AudioRecording, pcm::recording::AudioRecordingOptions};
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

fn create(memory: &AudioMemory) -> (Tap, AudioRecording) {
    start(
        AudioPcmFormat {
            sample_rate: 48_000,
            channels: 2,
        },
        AudioRecordingOptions { max_frames: 4 },
        None,
        Some(memory),
    )
    .unwrap()
}

#[test]
fn recording_budget_rejects_before_storage_allocation_and_rolls_back_export_admission() {
    let layout = acacia_audio_core::SpeakerLayout::stereo();
    for category in [
        None,
        Some(AudioMemoryCategory::Recording),
        Some(AudioMemoryCategory::Samples),
        Some(AudioMemoryCategory::Dsp),
    ] {
        let memory = AudioMemory::default();
        memory.set_limit(category, 0).unwrap();
        let operations = measure_memory_operations(|| {
            assert!(matches!(
                acacia_audio_mixer::pcm::recording::memory::Reservations::new(
                    Some(&memory),
                    8,
                    8,
                    &layout
                ),
                Err(AudioError::MemoryBudget { .. })
            ));
        });
        assert_eq!((operations.allocations, operations.deallocations), (0, 0));
        assert_eq!(memory.usage(None).reserved_bytes, 0);
        assert_eq!(memory.usage(None).rejected_allocations, 1);
    }
    let memory = AudioMemory::default();
    let (tap, recording) = create(&memory);
    let needed = memory.usage(None).reserved_bytes;
    drop(tap);
    drop(recording);
    memory.set_limit(None, needed - 1).unwrap();
    let operations = measure_memory_operations(|| {
        assert!(matches!(
            acacia_audio_mixer::pcm::recording::memory::Reservations::new(
                Some(&memory),
                8,
                8,
                &layout
            ),
            Err(AudioError::MemoryBudget { .. })
        ));
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn recording_finish_uses_reserved_export_space_and_retains_independent_owners() {
    for writer_first in [false, true] {
        let memory = AudioMemory::default();
        let (mut tap, recording) = create(&memory);
        let metadata = tap.shared();
        let operations = measure_memory_operations(|| tap.analyze(&[0.25; 4], 2, 48_000, 0));
        assert_eq!((operations.allocations, operations.deallocations), (0, 0));
        let mut tap = Some(tap);
        if writer_first {
            drop(tap.take());
        }
        let retained_recording = memory
            .usage(Some(AudioMemoryCategory::Recording))
            .reserved_bytes;
        assert!(retained_recording > size_of::<Shared>() as u64);
        for category in [
            None,
            Some(AudioMemoryCategory::Recording),
            Some(AudioMemoryCategory::Samples),
            Some(AudioMemoryCategory::Dsp),
        ] {
            memory
                .set_limit(category, memory.usage(category).reserved_bytes)
                .unwrap();
        }
        assert_eq!(
            memory
                .usage(Some(AudioMemoryCategory::Samples))
                .reserved_bytes,
            64
        );
        let recorded = recording.finish();
        assert_eq!(recorded.status.frames, 2);
        let acacia_audio_core::AudioClipData::Buffer(samples) = &recorded.clip.data else {
            panic!("buffered clip")
        };
        assert_eq!(samples.as_ref(), [0.25; 4]);
        assert_eq!(memory.samples().pcm_bytes, 16);
        assert_eq!(
            memory
                .usage(Some(AudioMemoryCategory::Samples))
                .reserved_bytes,
            16
        );
        if !writer_first {
            assert_eq!(
                memory
                    .usage(Some(AudioMemoryCategory::Recording))
                    .reserved_bytes,
                retained_recording
            );
        }
        drop(tap);
        assert_eq!(
            memory
                .usage(Some(AudioMemoryCategory::Recording))
                .reserved_bytes,
            size_of::<Shared>() as u64
        );
        drop(metadata);
        assert_eq!(
            memory
                .usage(Some(AudioMemoryCategory::Recording))
                .reserved_bytes,
            0
        );
        let copy = recorded.clip.clone();
        let sample_records = memory.usage(Some(AudioMemoryCategory::Dsp)).reserved_bytes;
        assert!(sample_records > 0);
        drop(recorded);
        assert_eq!(memory.usage(None).reserved_bytes, 16 + sample_records);
        drop(copy);
        assert_eq!(memory.usage(None).reserved_bytes, 0);
    }
}

#[test]
fn discarded_recording_releases_export_but_keeps_the_live_writer_ring_charged() {
    let memory = AudioMemory::default();
    let (tap, recording) = create(&memory);
    let ring_bytes = memory
        .usage(Some(AudioMemoryCategory::Recording))
        .reserved_bytes;
    drop(recording);
    assert_eq!(
        memory
            .usage(Some(AudioMemoryCategory::Samples))
            .reserved_bytes,
        0
    );
    assert_eq!(memory.usage(None).reserved_bytes, ring_bytes);
    drop(tap);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn recording_export_reservation_matches_the_deliverable_capacity() {
    for capacity in [2, 10] {
        let memory = AudioMemory::default();
        let (mut tap, recording) = start_with_capacity(
            AudioPcmFormat {
                sample_rate: 48_000,
                channels: 2,
            },
            AudioRecordingOptions { max_frames: 4 },
            None,
            capacity,
            Some(&memory),
        )
        .unwrap();
        assert_eq!(
            memory
                .usage(Some(AudioMemoryCategory::Samples))
                .reserved_bytes,
            capacity.min(4) as u64 * 16
        );
        tap.analyze(&[0.5; 20], 2, 48_000, 0);
        memory
            .set_limit(None, memory.usage(None).reserved_bytes)
            .unwrap();
        let recorded = recording.finish();
        assert_eq!(recorded.status.frames, capacity.min(4) as u64);
        assert_eq!(memory.samples().pcm_bytes, recorded.status.frames * 8);
        drop(tap);
        drop(recorded);
        assert_eq!(memory.usage(None).reserved_bytes, 0);
    }
}

#[test]
fn live_recording_admission_and_queue_failure_preserve_the_existing_take() {
    for voice_tap in [false, true] {
        for category in [
            None,
            Some(AudioMemoryCategory::Recording),
            Some(AudioMemoryCategory::Samples),
            Some(AudioMemoryCategory::Dsp),
        ] {
            let config = acacia_audio_mixer::config::AudioConfig {
                buffer_size: 8,
                ..Default::default()
            };
            let (sender, receiver) = crossbeam_channel::bounded(1);
            let mut audio = acacia_audio_device::AudioState::new(sender.clone(), &config);
            let mut mixer = acacia_audio_device::AudioMixer::new(&audio, &config).unwrap();
            let clip = AudioClip::buffered(Arc::from([0.25; 8]), 48_000, 1, 8, 8.0 / 48_000.0);
            let voice = voice_tap.then(|| audio.play(&clip, &Default::default()).unwrap());
            let _voice_command = receiver.try_recv().ok();
            let memory = audio.memory();
            let before = memory.usage(None).reserved_bytes;
            let mut create = || match voice {
                Some(voice) => {
                    audio.start_voice_recording(voice, AudioRecordingOptions { max_frames: 4 })
                }
                None => mixer.start_recording(
                    acacia_audio_core::BusId(0),
                    AudioRecordingOptions { max_frames: 4 },
                ),
            };
            memory
                .set_limit(category, memory.usage(category).reserved_bytes)
                .unwrap();
            assert!(matches!(create(), Err(AudioError::MemoryBudget { .. })));
            assert!(receiver.is_empty());
            assert_eq!(memory.usage(None).reserved_bytes, before);
            memory.set_limit(category, u64::MAX).unwrap();
            let recording = create().unwrap();
            let command = receiver.try_recv().unwrap();
            let live = memory.usage(None).reserved_bytes;
            assert!(live > before);
            sender
                .send(acacia_audio_mixer::command::AudioCommand::SetBusAnalyzer {
                    bus: acacia_audio_core::BusId(0),
                    slot: 0,
                    analyzer: None,
                })
                .unwrap();
            assert!(matches!(create(), Err(AudioError::CommandQueueFull)));
            assert_eq!(memory.usage(None).reserved_bytes, live);
            assert!(!recording.status().finished);
            drop(receiver.try_recv().unwrap());
            drop(command);
            let recorded = recording.finish();
            assert_eq!(recorded.status.frames, 0);
            drop(recorded);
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

#[test]
fn prepaid_recording_exports_survive_other_samples_and_registry_growth() {
    let memory = AudioMemory::default();
    let (mut first, recording_a) = create(&memory);
    let (mut second, recording_b) = create(&memory);
    first.analyze(&[0.25; 4], 2, 48_000, 0);
    second.analyze(&[0.5; 4], 2, 48_000, 0);
    let unrelated: Vec<_> = (0..8)
        .map(|_| AudioClip::buffered(Arc::from([0.75; 8]), 48_000, 1, 8, 8.0 / 48_000.0))
        .collect();
    memory.admit(&unrelated).unwrap();
    for category in [
        None,
        Some(AudioMemoryCategory::Dsp),
        Some(AudioMemoryCategory::Samples),
    ] {
        memory
            .set_limit(category, memory.usage(category).reserved_bytes)
            .unwrap();
    }
    let recorded_b = recording_b.finish();
    let recorded_a = recording_a.finish();
    assert_eq!((recorded_a.status.frames, recorded_b.status.frames), (2, 2));
    assert_eq!(memory.samples().pcm_bytes, 8 * 32 + 2 * 16);
    drop((unrelated, first, second, recorded_b));
    assert_eq!(memory.samples().pcm_bytes, 16);
    drop(recorded_a);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}
