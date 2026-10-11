use super::*;
use crate::AudioMemoryCategory::Recording;

fn options() -> AudioCommandCaptureOptions {
    AudioCommandCaptureOptions {
        max_checkpoint_bytes: 1024,
        max_input_bytes: 1024,
        max_commands: 4,
        max_payload_bytes: 1024,
        max_render_blocks: 16,
    }
}

#[test]
fn small_payload_limits_do_not_bypass_checkpoint_queue_admission() {
    let (audio, rx, _) = setup(4);
    let memory = audio.memory();
    let baseline = memory.usage(Some(Recording)).reserved_bytes;
    // The byte buffers fit, but the voice/stream/analyzer checkpoint queues
    // retain their engine-wide capacities even for an otherwise empty capture.
    memory
        .set_limit(Some(Recording), baseline + 64 * 1024)
        .unwrap();
    assert!(matches!(
        audio.capture_commands(options()),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert!(rx.is_empty());
    assert_eq!(memory.usage(Some(Recording)).reserved_bytes, baseline);
    memory.set_limit(Some(Recording), u64::MAX).unwrap();
    let capture = audio.capture_commands(options()).unwrap();
    assert!(memory.usage(Some(Recording)).reserved_bytes > baseline + 64 * 1024);
    drop(capture);
    drop(rx.recv().unwrap());
    assert_eq!(memory.usage(Some(Recording)).reserved_bytes, baseline);
}

#[test]
fn capture_buffer_refusal_rolls_back_and_does_not_occupy_the_slot() {
    let (audio, rx, _) = setup(4);
    let memory = audio.memory();
    let baseline = memory.usage(Some(Recording)).reserved_bytes;
    let capture = audio.capture_commands(options()).unwrap();
    let bytes = memory.usage(Some(Recording)).reserved_bytes - baseline;
    assert!(
        bytes > 2048,
        "checkpoint, input and timeline buffers are charged"
    );
    drop(capture);
    drop(rx.recv().unwrap());
    assert_eq!(memory.usage(Some(Recording)).reserved_bytes, baseline);
    for available in [0, bytes - 1] {
        memory
            .set_limit(Some(Recording), baseline + available)
            .unwrap();
        assert!(matches!(
            audio.capture_commands(options()),
            Err(AudioError::MemoryBudget { .. })
        ));
        assert!(rx.is_empty(), "refusal never enqueues a partial capture");
        assert_eq!(memory.usage(Some(Recording)).reserved_bytes, baseline);
    }
    memory.set_limit(Some(Recording), baseline + bytes).unwrap();
    let capture = audio.capture_commands(options()).unwrap();
    drop(capture);
    drop(rx.recv().unwrap());
    assert_eq!(memory.usage(Some(Recording)).reserved_bytes, baseline);
}

#[test]
fn stopped_capture_buffers_remain_charged_until_the_last_queued_owner_drops() {
    let (audio, rx, _) = setup(4);
    let memory = audio.memory();
    let baseline = memory.usage(Some(Recording)).reserved_bytes;
    let capture = audio.capture_commands(options()).unwrap();
    let admitted = memory.usage(Some(Recording)).reserved_bytes;
    capture.stop();
    assert_eq!(memory.usage(Some(Recording)).reserved_bytes, admitted);
    drop(capture);
    assert_eq!(memory.usage(Some(Recording)).reserved_bytes, admitted);
    drop(rx.recv().unwrap());
    assert_eq!(memory.usage(Some(Recording)).reserved_bytes, baseline);
}

#[test]
fn rejected_begin_command_releases_all_capture_buffers() {
    let (mut audio, rx, _) = setup(1);
    audio.set_paused(false).unwrap();
    let memory = audio.memory();
    let baseline = memory.usage(Some(Recording)).reserved_bytes;
    assert!(matches!(
        audio.capture_commands(options()),
        Err(AudioError::CommandQueueFull)
    ));
    assert_eq!(memory.usage(Some(Recording)).reserved_bytes, baseline);
    drop(rx.recv().unwrap());
    let capture = audio.capture_commands(options()).unwrap();
    drop(capture);
    drop(rx.recv().unwrap());
    assert_eq!(memory.usage(Some(Recording)).reserved_bytes, baseline);
}
