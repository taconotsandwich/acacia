use super::*;
use crate::command_capture::RecordedSource;
use acacia_audio_capture_api::AudioCommandCaptureOptions;
use acacia_audio_core::AudioMemoryCategory::Recording;
#[cfg(test)]
use acacia_audio_mixer::command::AudioCommand;
use acacia_audio_source_graph::{GraphInputCapture, GraphInputDisposition, RecordedGraphInput};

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
    let queued = memory.usage(Some(Recording)).reserved_bytes;
    assert!(queued > baseline && queued < admitted);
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

#[test]
fn receipt_budget_refusal_keeps_playback_running_and_marks_capture_incomplete() {
    let (mut audio, rx, _) = setup(4);
    let memory = audio.memory();
    let baseline = memory.usage(Some(Recording)).reserved_bytes;
    let capture = audio.capture_commands(options()).unwrap();
    drop(rx.recv().unwrap());
    let retained = memory.usage(Some(Recording)).reserved_bytes;
    memory.set_limit(Some(Recording), retained).unwrap();
    audio.set_paused(true).unwrap();
    assert!(matches!(
        rx.recv().unwrap(),
        AudioCommand::SetDspClockPause { .. }
    ));
    let status = capture.snapshot().status;
    assert_eq!(status.accepted_commands, 1);
    assert_eq!(status.missed_commands, 1);
    assert_eq!(memory.usage(Some(Recording)).reserved_bytes, retained);
    memory.set_limit(Some(Recording), u64::MAX).unwrap();
    audio.set_paused(false).unwrap();
    let queued = rx.recv().unwrap();
    assert!(matches!(queued, AudioCommand::Captured(_)));
    drop(capture);
    assert!(memory.usage(Some(Recording)).reserved_bytes > baseline);
    drop(queued);
    assert_eq!(memory.usage(Some(Recording)).reserved_bytes, baseline);
}

#[test]
fn graph_receipts_preserve_admission_and_outlive_the_capture() {
    let (audio, rx, _) = setup(4);
    let memory = audio.memory();
    let baseline = memory.usage(Some(Recording)).reserved_bytes;
    let capture = audio.capture_commands(options()).unwrap();
    drop(rx.recv().unwrap());
    let retained = memory.usage(Some(Recording)).reserved_bytes;
    let record = RecordedGraphInput {
        sequence: 0,
        id: 1,
        graph_id: 1,
        input: 0,
        at: 0,
        value: None,
        submitted_dsp_sample: 0,
        disposition: GraphInputDisposition::Queued,
        application: None,
    };
    memory.set_limit(Some(Recording), retained).unwrap();
    capture
        .inner
        .slot
        .submit_graph_input(record.clone(), &mut |receipt: Option<
            std::sync::Arc<acacia_audio_source_graph::GraphInputReceipt>,
        >| {
            assert!(receipt.is_none());
            Ok(())
        })
        .unwrap();
    assert_eq!(capture.snapshot().status.missed_graph_inputs, 1);
    assert_eq!(memory.usage(Some(Recording)).reserved_bytes, retained);
    memory.set_limit(Some(Recording), u64::MAX).unwrap();
    let mut queued = None;
    capture
        .inner
        .slot
        .submit_graph_input(record.clone(), &mut |receipt: Option<
            std::sync::Arc<acacia_audio_source_graph::GraphInputReceipt>,
        >| {
            queued = receipt;
            Ok(())
        })
        .unwrap();
    assert!(queued.is_some());
    let admitted = memory.usage(Some(Recording)).reserved_bytes;
    assert!(admitted > retained);
    assert!(
        capture
            .inner
            .slot
            .submit_graph_input(record, &mut |_: Option<
                std::sync::Arc<acacia_audio_source_graph::GraphInputReceipt>,
            >| {
                Err(AudioError::CommandQueueFull)
            },)
            .is_err()
    );
    assert_eq!(memory.usage(Some(Recording)).reserved_bytes, admitted);
    assert_eq!(capture.snapshot().status.accepted_graph_inputs, 2);
    drop(capture);
    assert!(memory.usage(Some(Recording)).reserved_bytes > baseline);
    drop(queued);
    assert_eq!(memory.usage(Some(Recording)).reserved_bytes, baseline);
}

#[test]
fn captured_pcm_payloads_obey_the_recording_budget_and_release_with_the_capture() {
    let (mut audio, rx, _) = setup(4);
    let memory = audio.memory();
    let baseline = memory.usage(Some(Recording)).reserved_bytes;
    let capture = audio
        .capture_commands(AudioCommandCaptureOptions {
            max_payload_bytes: 512 * 1024,
            ..options()
        })
        .unwrap();
    drop(rx.recv().unwrap());
    let retained = memory.usage(Some(Recording)).reserved_bytes;
    let clip = acacia_audio_core::AudioClip::buffered(
        vec![0.125; 16_384].into(),
        48_000,
        1,
        16_384,
        16_384.0 / 48_000.0,
    );
    memory.set_limit(Some(Recording), retained + 1024).unwrap();
    audio.play(&clip, &Default::default()).unwrap();
    let command = rx.recv().unwrap();
    assert!(matches!(&command, AudioCommand::PlayVoice { .. }));
    assert_eq!(capture.snapshot().status.missed_commands, 1);
    assert_eq!(memory.usage(Some(Recording)).reserved_bytes, retained);
    memory.set_limit(Some(Recording), u64::MAX).unwrap();
    audio.try_send(command).unwrap();
    let queued = rx.recv().unwrap();
    assert!(matches!(queued, AudioCommand::Captured(_)));
    let admitted = memory.usage(Some(Recording)).reserved_bytes;
    let snapshot = capture.snapshot();
    assert_eq!(snapshot.commands.len(), 1);
    assert!(snapshot.status.payload_bytes > 16_384 * size_of::<f32>());
    assert!(admitted >= retained + snapshot.status.payload_bytes as u64);
    let RecordedAudioCommand::Playback { playback } = &snapshot.commands[0].command else {
        panic!("captured playback");
    };
    let RecordedSource::Buffer { samples, .. } = &playback.source else {
        panic!("captured PCM");
    };
    assert_eq!(samples, &vec![0.125; 16_384]);
    assert_eq!(memory.usage(Some(Recording)).reserved_bytes, admitted);
    drop(capture);
    let held = memory.usage(Some(Recording)).reserved_bytes;
    assert!(held > baseline && held + (snapshot.status.payload_bytes as u64) < admitted);
    drop(queued);
    assert_eq!(memory.usage(Some(Recording)).reserved_bytes, baseline);
}
