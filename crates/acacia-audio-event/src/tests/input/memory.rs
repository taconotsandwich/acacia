use super::*;
use acacia_audio_core::AudioError;

use acacia_audio_core::{AudioMemory, AudioMemoryCategory};
use acacia_audio_device::AudioInputSession;
use acacia_audio_mixer::input::ring::CaptureShared;
#[cfg(test)]
use acacia_audio_mixer::input::ring::construction::capture_ring;
use acacia_audio_mixer::input::timestamp::CaptureBlock;
use acacia_audio_mixer::pcm::AudioPcmOptions;
use acacia_audio_mixer::pcm::recording::AudioRecordingOptions;

fn capture(memory: &AudioMemory) -> (CaptureWriter, CaptureReader) {
    capture_ring(16, 1, 48_000, clock(48_000), memory).unwrap()
}

fn reserved(memory: &AudioMemory, category: AudioMemoryCategory) -> u64 {
    memory.usage(Some(category)).reserved_bytes
}

#[test]
fn input_ring_and_subscription_queue_admission_roll_back_before_allocating() {
    let initial = 16 * (size_of::<f32>() + size_of::<CaptureBlock>())
        + size_of::<rtrb::RingBuffer<f32>>()
        + size_of::<rtrb::RingBuffer<CaptureBlock>>()
        + size_of::<acacia_audio_core::memory::MemoryReservation>()
        + size_of::<CaptureShared>();
    for limit in [0, initial as u64] {
        let memory = AudioMemory::default();
        memory
            .set_limit(Some(AudioMemoryCategory::Streams), limit)
            .unwrap();
        let clock = clock(48_000);
        let operations =
            acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
                assert!(matches!(
                    capture_ring(16, 1, 48_000, clock.clone(), &memory),
                    Err(AudioError::MemoryBudget {
                        category: Some(AudioMemoryCategory::Streams),
                        ..
                    })
                ));
            });
        assert_eq!((operations.allocations, operations.deallocations), (0, 0));
        assert_eq!(memory.usage(None).reserved_bytes, 0);
        assert_eq!(memory.usage(None).rejected_allocations, 1);
    }
}

#[test]
fn input_ring_charge_follows_endpoints_and_retained_shared_state() {
    let memory = AudioMemory::default();
    let (writer, reader) = capture(&memory);
    let shared = reader.shared().clone();
    let initial = reserved(&memory, AudioMemoryCategory::Streams);
    assert!(initial > 0);
    drop(writer);
    assert_eq!(reserved(&memory, AudioMemoryCategory::Streams), initial);
    drop(reader);
    let retained = reserved(&memory, AudioMemoryCategory::Streams);
    assert!(retained > 0 && retained < initial);
    drop(shared);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn input_subscriptions_and_recordings_use_the_capture_memory_owner() {
    let memory = AudioMemory::default();
    let (mut writer, reader) = capture(&memory);
    let mut input = AudioInputSession::with_capture(reader, format(48_000, 1, 48_000, 1)).unwrap();
    let initial = memory.usage(None).reserved_bytes;
    for category in [
        AudioMemoryCategory::Analysis,
        AudioMemoryCategory::Recording,
        AudioMemoryCategory::Samples,
    ] {
        memory.set_limit(Some(category), 0).unwrap();
    }
    assert!(matches!(
        input.subscribe_pcm(AudioPcmOptions { capacity_frames: 8 }),
        Err(AudioError::MemoryBudget {
            category: Some(AudioMemoryCategory::Analysis),
            ..
        })
    ));
    assert!(matches!(
        input.start_recording(AudioRecordingOptions { max_frames: 8 }),
        Err(AudioError::MemoryBudget {
            category: Some(AudioMemoryCategory::Recording),
            ..
        })
    ));
    assert_eq!(memory.usage(None).reserved_bytes, initial);
    memory
        .set_limit(Some(AudioMemoryCategory::Recording), u64::MAX)
        .unwrap();
    assert!(matches!(
        input.start_recording(AudioRecordingOptions { max_frames: 8 }),
        Err(AudioError::MemoryBudget {
            category: Some(AudioMemoryCategory::Samples),
            ..
        })
    ));
    assert_eq!(memory.usage(None).reserved_bytes, initial);
    memory
        .set_limit(Some(AudioMemoryCategory::Samples), u64::MAX)
        .unwrap();
    let recording = input
        .start_recording(AudioRecordingOptions { max_frames: 8 })
        .unwrap();
    writer.write(&[0.25; 4]);
    let clip = recording.finish();
    assert_eq!(clip.status.frames, 4);
    input.stop();
    drop(input);
    drop(writer);
    assert_eq!(reserved(&memory, AudioMemoryCategory::Streams), 0);
    assert_eq!(reserved(&memory, AudioMemoryCategory::Recording), 0);
    assert_eq!(reserved(&memory, AudioMemoryCategory::Samples), 4 * 4);
    let copy = clip.clip.clone();
    drop(clip);
    assert_eq!(reserved(&memory, AudioMemoryCategory::Samples), 4 * 4);
    drop(copy);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn retained_input_pcm_keeps_its_budget_after_the_capture_closes() {
    let memory = AudioMemory::default();
    let (mut writer, reader) = capture(&memory);
    let mut input = AudioInputSession::with_capture(reader, format(48_000, 1, 48_000, 1)).unwrap();
    let mut subscription = input
        .subscribe_pcm(AudioPcmOptions { capacity_frames: 8 })
        .unwrap();
    writer.write(&[1.0, 2.0, 3.0, 4.0]);
    input.stop();
    drop(input);
    drop(writer);
    assert_eq!(reserved(&memory, AudioMemoryCategory::Streams), 0);
    assert!(reserved(&memory, AudioMemoryCategory::Analysis) > 0);
    assert!(subscription.status().finished);
    let mut samples = [0.0; 4];
    assert_eq!(subscription.read(&mut samples).unwrap().frames, 4);
    assert_eq!(samples, [1.0, 2.0, 3.0, 4.0]);
    assert!(reserved(&memory, AudioMemoryCategory::Analysis) > 0);
    drop(subscription);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[cfg(feature = "ffi")]
#[test]
fn input_open_rejects_unknown_and_released_memory_without_writing_a_session() {
    use acacia_audio_device::ffi::{
        input::acacia_audio_input_open, memory::acacia_audio_memory_release,
    };
    use acacia_scripting_core::StatusCode;
    use acacia_scripting_core::abi::Out;
    let memory = InputMemoryHandle::new();
    let handle = memory.0;
    assert_eq!(acacia_audio_memory_release(handle), StatusCode::Ok);
    std::mem::forget(memory);
    for handle in [0, handle] {
        let mut session = 99;
        // SAFETY: a null device with length 0 reads nothing.
        let status = unsafe {
            acacia_audio_input_open(
                handle,
                std::ptr::null(),
                0,
                1,
                -1,
                48_000,
                500,
                0,
                0,
                0,
                0,
                Out::from(&mut session),
            )
        };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(session, 99);
        assert_eq!(
            acacia_scripting_core::error_buffer::peek_last_error(),
            "unknown or released audio memory handle"
        );
    }
}
