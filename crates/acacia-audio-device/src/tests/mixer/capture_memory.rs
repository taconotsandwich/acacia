use crate::{AudioMixer, AudioState};
use acacia_audio_analysis::AudioAnalyzer;
use acacia_audio_clock::DspClock;
use acacia_audio_core::{AudioError, AudioMemory, AudioMemoryCategory};
use acacia_audio_core::{BusId, SpeakerLayout};
use acacia_audio_mixer::config::AudioConfig;
use acacia_audio_mixer::mixer::capture::AudioCaptureOptions;
use acacia_audio_mixer::mixer::capture::CaptureShared;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;
use std::sync::Arc;

struct FilePath(std::path::PathBuf);
impl FilePath {
    fn new(name: &str) -> Self {
        Self(std::env::temp_dir().join(format!(
            "acacia-capture-memory-{}-{name}.wav",
            std::process::id()
        )))
    }
}
impl Drop for FilePath {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn options() -> AudioCaptureOptions {
    AudioCaptureOptions {
        buffer_ms: 1,
        ..Default::default()
    }
}

#[test]
fn capture_budget_rejection_precedes_allocation_and_preserves_destination() {
    let memory = AudioMemory::default();
    let path = FilePath::new("rejected");
    let layout = SpeakerLayout::stereo();
    let clock = Arc::new(DspClock::new(48_000));
    let (tap, handle) = acacia_audio_mixer::mixer::capture::start(
        &path.0,
        &layout,
        clock.clone(),
        &options(),
        Some(&memory),
    )
    .unwrap();
    let needed = memory.usage(None).reserved_bytes;
    handle.finish();
    drop(tap);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    std::fs::write(&path.0, b"keep the destination").unwrap();
    for (category, limit) in [
        (None, 0),
        (Some(AudioMemoryCategory::Recording), 0),
        (None, needed - 1),
    ] {
        memory.set_limit(None, u64::MAX).unwrap();
        memory
            .set_limit(Some(AudioMemoryCategory::Recording), u64::MAX)
            .unwrap();
        memory.set_limit(category, limit).unwrap();
        let operations = measure_memory_operations(|| {
            assert!(matches!(
                acacia_audio_mixer::mixer::capture::start(
                    &path.0,
                    &layout,
                    clock.clone(),
                    &options(),
                    Some(&memory)
                ),
                Err(AudioError::MemoryBudget { .. })
            ));
        });
        assert_eq!((operations.allocations, operations.deallocations), (0, 0));
        assert_eq!(memory.usage(None).reserved_bytes, 0);
        assert_eq!(std::fs::read(&path.0).unwrap(), b"keep the destination");
    }
}

#[test]
fn capture_ring_budget_follows_both_endpoints_and_retained_status() {
    for reader_first in [false, true] {
        let memory = AudioMemory::default();
        let (mut tap, mut consumer) = acacia_audio_mixer::mixer::capture::pair(
            &SpeakerLayout::stereo(),
            48_000,
            &options(),
            8,
            Some(&memory),
        )
        .unwrap();
        let shared = tap.shared.clone();
        let live = memory.usage(None).reserved_bytes;
        let operations = measure_memory_operations(|| tap.analyze(&[0.25; 8], 2, 48_000, 0));
        assert_eq!((operations.allocations, operations.deallocations), (0, 0));
        if reader_first {
            drop(consumer);
            assert_eq!(memory.usage(None).reserved_bytes, live);
            drop(tap);
        } else {
            drop(tap);
            assert!(memory.usage(None).reserved_bytes > size_of::<CaptureShared>() as u64);
            let mut samples = [0.0; 8];
            let (read, rest) = consumer.pop_partial_slice(&mut samples);
            assert_eq!(read, [0.25; 8]);
            assert!(rest.is_empty());
            drop(consumer);
        }
        assert_eq!(
            memory.usage(None).reserved_bytes,
            size_of::<CaptureShared>() as u64
        );
        drop(shared);
        assert_eq!(memory.usage(None).reserved_bytes, 0);
    }
}

#[test]
fn capture_worker_buffers_release_before_a_retained_tap() {
    let memory = AudioMemory::default();
    let path = FilePath::new("writer-release");
    let layout = SpeakerLayout::stereo();
    let (mut tap, handle) = acacia_audio_mixer::mixer::capture::start(
        &path.0,
        &layout,
        Arc::new(DspClock::new(48_000)),
        &options(),
        Some(&memory),
    )
    .unwrap();
    let admitted = memory.usage(None).reserved_bytes;
    let operations = measure_memory_operations(|| tap.analyze(&[0.25; 8], 2, 48_000, 0));
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    let status = handle.finish();
    assert_eq!(status.frames, 4);
    assert!(status.error.is_none());
    let retained = memory.usage(None).reserved_bytes;
    assert!(retained > 0 && retained < admitted);
    let recorded = hound::WavReader::open(&path.0)
        .unwrap()
        .into_samples::<i16>()
        .map(Result::unwrap)
        .collect::<Vec<_>>();
    assert_eq!(recorded, [8192; 8]);
    drop(tap);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn capture_io_and_queue_failures_release_prepared_budgets() {
    let config = AudioConfig::default();
    let (sender, receiver) = crossbeam_channel::bounded(1);
    let audio = AudioState::new(sender.clone(), &config);
    let mut mixer = AudioMixer::new(audio.mixer_parts(), &config).unwrap();
    let memory = audio.memory();
    let before = memory.usage(None).reserved_bytes;
    let invalid = FilePath::new("missing-parent");
    assert!(matches!(
        mixer.start_capture(BusId(0), invalid.0.join("take.wav"), &options()),
        Err(AudioError::Io(_))
    ));
    assert!(receiver.is_empty());
    assert_eq!(memory.usage(None).reserved_bytes, before);
    sender
        .send(acacia_audio_mixer::command::AudioCommand::SetBusAnalyzer {
            bus: BusId(0),
            slot: 0,
            analyzer: None,
        })
        .unwrap();
    let path = FilePath::new("queue-full");
    assert!(matches!(
        mixer.start_capture(BusId(0), &path.0, &options()),
        Err(AudioError::CommandQueueFull)
    ));
    assert_eq!(memory.usage(None).reserved_bytes, before);
    assert!(!mixer.capture_running(BusId(0)));
    assert!(!path.0.exists());
}
