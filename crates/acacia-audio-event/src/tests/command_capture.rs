use super::*;
use acacia_audio_core::VoiceId;
use acacia_audio_device::AudioState;
use acacia_audio_device::{
    command_capture::AudioCommandCaptureLog, command_capture::RecordedAudioCommand,
};
#[cfg(test)]
use acacia_audio_mixer::command::AudioCommand;
use acacia_audio_mixer::command_capture::host::Rehost;
use acacia_audio_mixer::ports::RuntimeHost;
use acacia_audio_mixer::{
    command_capture::AudioCommandCaptureOptions, command_capture::AudioCommandDisposition,
};
use acacia_audio_mixer::{config::AudioConfig, mixer::state::MixerEngine};

fn setup(
    capacity: usize,
) -> (
    AudioState,
    crossbeam_channel::Receiver<AudioCommand>,
    MixerEngine,
) {
    let config = AudioConfig {
        physical_voices: 1,
        virtual_voices: 1,
        ..Default::default()
    };
    let (tx, rx) = crossbeam_channel::bounded(capacity);
    let audio = AudioState::new(tx, &config);
    let mut mixer = MixerEngine::new_from_config(&config);
    mixer.clock = audio.clock_handle();
    (audio, rx, mixer)
}

#[test]
fn command_capture_records_queue_admission_and_actual_dispatch_without_callback_allocations() {
    let (audio, rx, mut mixer) = setup(1);
    let old_sink = audio.command_sink();
    let capture = audio.capture_commands(Default::default()).unwrap();
    begin(&rx, &mut mixer);
    assert!(audio.capture_commands(Default::default()).is_err());
    audio.clock_handle().advance(17);
    old_sink
        .send(AudioCommand::SetMasterVolume { volume: 0.25 })
        .unwrap();
    let returned = audio
        .try_send(AudioCommand::SetMasterVolume { volume: 0.5 })
        .unwrap_err();
    assert!(matches!(
        returned,
        AudioCommand::SetMasterVolume { volume: 0.5 }
    ));
    assert_eq!(capture.snapshot().status.accepted_commands, 1);
    assert_eq!(capture.snapshot().status.queued, 1);
    assert_eq!(audio.diagnostics().commands_dropped, 1);
    let command = rx.recv().unwrap();
    audio.clock_handle().advance(31);
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        mixer.apply_command(command).unwrap();
    });
    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
    assert_eq!(mixer.master_volume, 0.25);
    let snapshot = capture.snapshot();
    assert_eq!(snapshot.commands.len(), 1);
    let record = &snapshot.commands[0];
    assert_eq!(record.submitted_dsp_sample, 17);
    assert_eq!(record.application.unwrap().dsp_sample, 48);
    assert_eq!(record.application.unwrap().render_frame, 0);
    assert_eq!(record.disposition, AudioCommandDisposition::Dispatched);
    assert!(mixer.drain_reclaims() > 0);
    assert_eq!(capture.snapshot().status.discarded, 0);
}

#[test]
fn command_capture_tracks_render_boundaries_through_pause_with_full_width_clock_values() {
    let (audio, rx, mut mixer) = setup(8);
    audio.clock_handle().advance(u64::MAX - 1024);
    let capture = audio.capture_commands(Default::default()).unwrap();
    let mut output = [0.0; 32];
    mixer.render(&mut output, 16, 2, 48000);
    begin(&rx, &mut mixer);
    audio
        .try_send(AudioCommand::SetDspClockPause { paused: true })
        .unwrap();
    mixer.apply_command(rx.recv().unwrap()).unwrap();
    mixer.render(&mut output, 16, 2, 48000);
    audio.clock_handle().advance(16);
    audio
        .try_send(AudioCommand::SetDspClockPause { paused: false })
        .unwrap();
    mixer.apply_command(rx.recv().unwrap()).unwrap();
    capture.stop();
    let snapshot = capture.snapshot();
    assert!(!snapshot.status.recording);
    let pause = snapshot.commands[0].application.unwrap();
    let resume = snapshot.commands[1].application.unwrap();
    assert_eq!(pause.mixer, resume.mixer);
    assert_eq!((pause.order, resume.order), (0, 1));
    assert_eq!((pause.render_block, resume.render_block), (1, 2));
    assert_eq!((pause.render_frame, resume.render_frame), (16, 32));
    assert_eq!(pause.dsp_sample, u64::MAX - 1024);
    assert_eq!(pause.dsp_sample, resume.dsp_sample);
    let bytes = serde_json::to_vec(&snapshot).unwrap();
    let decoded: AudioCommandCaptureLog = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(decoded.commands[1].application, Some(resume));
}

#[test]
fn command_capture_stops_without_detaching_new_capture_and_receipts_survive_stop() {
    let (audio, rx, mut mixer) = setup(8);
    let first = audio.capture_commands(Default::default()).unwrap();
    begin(&rx, &mut mixer);
    audio
        .try_send(AudioCommand::SetMasterVolume { volume: 0.25 })
        .unwrap();
    first.stop();
    let second = audio.capture_commands(Default::default()).unwrap();
    first.stop();
    mixer.apply_command(rx.recv().unwrap()).unwrap();
    assert_eq!(first.snapshot().status.dispatched, 1);
    begin(&rx, &mut mixer);
    audio
        .try_send(AudioCommand::SetMasterVolume { volume: 0.5 })
        .unwrap();
    assert_eq!(second.snapshot().status.queued, 1);
    drop(rx.recv().unwrap());
    assert_eq!(second.snapshot().status.discarded, 1);
    drop(first);
    drop(second);
    audio
        .try_send(AudioCommand::SetMasterVolume { volume: 0.75 })
        .unwrap();
    assert!(matches!(
        rx.recv().unwrap(),
        AudioCommand::SetMasterVolume { volume: 0.75 }
    ));
}

#[test]
fn command_capture_bounds_storage_without_changing_playback_or_hiding_missing_recipes() {
    let (audio, rx, mut mixer) = setup(8);
    let capture = audio
        .capture_commands(AudioCommandCaptureOptions {
            max_commands: 2,
            max_payload_bytes: 256,
            ..Default::default()
        })
        .unwrap();
    let oversized = AudioCommand::SetVoiceEffectParam {
        voice_id: VoiceId(0),
        slot: 0,
        index: 0,
        value: acacia_audio_effects::dsp::DspValue::from(&[7; 1024][..])
            .prepare(&audio.memory())
            .unwrap(),
    };
    begin(&rx, &mut mixer);
    audio.try_send(oversized).unwrap();
    assert!(matches!(
        rx.recv().unwrap(),
        AudioCommand::SetVoiceEffectParam { .. }
    ));
    audio
        .try_send(AudioCommand::SetVoicePan {
            voice_id: VoiceId(0),
            pan: f32::NAN,
        })
        .unwrap();
    assert!(matches!(rx.recv().unwrap(), AudioCommand::SetVoicePan { pan, .. } if pan.is_nan()));
    audio
        .try_send(AudioCommand::SetBusAnalyzer {
            bus: acacia_audio_core::BusId(0),
            slot: 0,
            analyzer: None,
        })
        .unwrap();
    audio
        .try_send(AudioCommand::SetMasterVolume { volume: 0.25 })
        .unwrap();
    audio
        .try_send(AudioCommand::SetMasterVolume { volume: 0.5 })
        .unwrap();
    let snapshot = capture.snapshot();
    assert_eq!(snapshot.status.accepted_commands, 5);
    assert_eq!(snapshot.status.missed_commands, 3);
    assert_eq!(snapshot.status.unavailable, 0);
    assert!(snapshot.status.payload_bytes <= 256);
    assert_eq!(snapshot.commands.len(), 2);
    assert_eq!(snapshot.commands[0].sequence, 2);
    assert!(
        matches!(&snapshot.commands[0].command, RecordedAudioCommand::Analyzer { command } if command.analyzer.is_none())
    );
    let mut last = None;
    while let Ok(command) = rx.try_recv() {
        last = Some(command);
    }
    assert!(matches!(
        last,
        Some(AudioCommand::SetMasterVolume { volume: 0.5 })
    ));
}

#[test]
fn command_capture_cloned_producers_preserve_queue_order() {
    let (audio, rx, mut mixer) = setup(128);
    let capture = audio.capture_commands(Default::default()).unwrap();
    begin(&rx, &mut mixer);
    std::thread::scope(|scope| {
        for producer in 0..4 {
            let sink = audio.command_sink();
            scope.spawn(move || {
                for value in 0..16 {
                    sink.send(AudioCommand::SetMasterVolume {
                        volume: (producer * 16 + value) as f32,
                    })
                    .unwrap();
                }
            });
        }
    });
    let pending = capture.snapshot();
    for (index, command) in rx.try_iter().enumerate() {
        mixer.apply_command(command).unwrap();
        let RecordedAudioCommand::SetMasterVolume { volume } = pending.commands[index].command
        else {
            panic!("wrong payload")
        };
        assert_eq!(mixer.master_volume, volume);
        mixer.drain_reclaims();
    }
    let snapshot = capture.snapshot();
    assert_eq!(snapshot.status.dispatched, 64);
    for (index, record) in snapshot.commands.iter().enumerate() {
        assert_eq!(record.sequence, index as u64);
        assert_eq!(record.application.unwrap().order, index as u64);
    }
}

#[test]
fn command_capture_reclaim_backpressure_preserves_pending_command_for_retry() {
    let (audio, rx, mut mixer) = setup(512);
    let capture = audio.capture_commands(Default::default()).unwrap();
    begin(&rx, &mut mixer);
    for _ in 0..256 {
        audio
            .try_send(AudioCommand::SetMasterVolume { volume: 0.25 })
            .unwrap();
    }
    let mut dispatched = 0;
    let refused = loop {
        match mixer.apply_command(rx.recv().unwrap()) {
            Ok(()) => dispatched += 1,
            Err(command) => break command,
        }
    };
    let snapshot = capture.snapshot();
    assert_eq!(snapshot.status.dispatched, dispatched);
    assert_eq!(snapshot.status.queued, 256 - dispatched);
    assert_eq!(snapshot.status.discarded, 0);
    assert!(mixer.drain_reclaims() > 0);
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        mixer.apply_command(refused).unwrap();
    });
    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
    assert_eq!(capture.snapshot().status.dispatched, dispatched + 1);
    assert_eq!(
        capture.snapshot().commands[dispatched]
            .application
            .unwrap()
            .order,
        dispatched as u64
    );
}

#[test]
fn command_capture_runtime_retirement_and_dropped_queues_are_explicit() {
    let (audio, rx, _) = setup(4);
    let capture = audio.capture_commands(Default::default()).unwrap();
    audio
        .try_send(AudioCommand::SetMasterVolume { volume: 0.25 })
        .unwrap();
    drop(audio);
    let snapshot = capture.snapshot();
    assert!(!snapshot.status.recording);
    assert!(snapshot.status.runtime_changed);
    assert_eq!(snapshot.status.queued, 1);
    drop(rx);
    assert_eq!(capture.snapshot().status.discarded, 1);
}

#[path = "command_capture/replay.rs"]
mod replay;

#[path = "command_capture/capture_memory.rs"]
mod capture_memory;

fn begin(rx: &crossbeam_channel::Receiver<AudioCommand>, mixer: &mut MixerEngine) {
    let command = rx.recv().unwrap();
    assert!(matches!(&command, AudioCommand::Captured(value) if value.command.is_none()));
    let memory = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        mixer.apply_command(command).unwrap()
    });
    assert_eq!((memory.allocations, memory.deallocations), (0, 0));
    mixer.drain_reclaims();
}
