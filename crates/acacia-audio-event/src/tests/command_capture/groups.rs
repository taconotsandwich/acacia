use super::*;
use acacia_audio_core::clip::AudioClip;
use acacia_audio_core::clip::Waveform;
use acacia_audio_device::command_capture::AudioCommandCaptureLog;
use acacia_audio_device::command_capture::RecordedAudioCommand;
use acacia_audio_device::state::play::group::AudioStateInternal as _;
use acacia_audio_mixer::command::VoiceGroupStorageInternal;
use acacia_audio_mixer::command_capture::RecordedGroupGate;
use acacia_audio_mixer::config::AudioConfig;
use acacia_audio_mixer::state::options::PlayOptions;
use acacia_audio_mixer::voice::group::GroupStart;
use acacia_audio_mixer::voice::oscillator::OscillatorOptions;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

pub(super) fn oscillator(id: u32, pan: f32) -> AudioCommand {
    AudioCommand::PlayOscillator {
        voice_id: VoiceId(id),
        oscillator: OscillatorOptions::default(),
        start: VoiceStart {
            pan,
            volume: 0.3,
            ..Default::default()
        },
    }
}

pub(super) fn group(run: &Run) -> (Arc<GroupStart>, Arc<AtomicBool>) {
    let ready = Arc::new(AtomicBool::new(false));
    let gate = Arc::new(
        GroupStart::new(
            vec![
                acacia_audio_mixer::voice::stream::manual::PrimingSignal::new(
                    Arc::clone(&ready),
                    None,
                ),
            ],
            &acacia_audio_core::AudioMemory::default(),
        )
        .unwrap(),
    );
    run.audio
        .try_send(AudioCommand::PlayGroup(
            acacia_audio_mixer::command::VoiceGroup {
                _storage: acacia_audio_mixer::command::VoiceGroup::reserve(2, &run.audio.memory())
                    .unwrap(),
                commands: vec![Some(oscillator(40, -0.5)), Some(oscillator(41, 0.5))]
                    .into_boxed_slice(),
                start: Arc::clone(&gate),
            },
        ))
        .unwrap();
    (gate, ready)
}

fn recorded_gate(log: &AudioCommandCaptureLog) -> RecordedGroupGate {
    let RecordedAudioCommand::Group { group } = &log.commands[0].command else {
        panic!("group")
    };
    group.gate
}

#[test]
fn command_capture_replay_keeps_event_layers_in_one_group() {
    let mut run = Run::new();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    let first = clip();
    let second = AudioClip::generated(Waveform::Triangle, 257.0, 0.1, 48000);
    let options = PlayOptions {
        looping: true,
        ..Default::default()
    };
    let (voices, _) = run
        .audio
        .play_event_group(
            &[
                (
                    &first,
                    PlayOptions {
                        pan: -0.7,
                        ..options.clone()
                    },
                ),
                (
                    &second,
                    PlayOptions {
                        pan: 0.6,
                        ..options
                    },
                ),
            ],
            false,
            acacia_audio_mixer::command::DuckingRamp::default(),
        )
        .unwrap();
    run.render(131);
    run.audio.set_pan(voices[0], 0.2).unwrap();
    run.audio.set_playback_rate(voices[1], 0.8).unwrap();
    run.render(513);
    capture.stop();
    let log = capture.snapshot();
    assert_eq!(log.status.unavailable, 0);
    assert!(matches!(
        recorded_gate(&log),
        RecordedGroupGate::Started {
            dsp_sample: 0,
            render_frame: 0
        }
    ));
    let expected = std::mem::take(&mut run.samples);
    drop(run);
    drop(first);
    drop(second);
    assert_eq!(replay(log, &[5, 69, 201]), expected);
}

#[test]
fn command_capture_replay_uses_render_progress_when_group_clock_does_not_advance() {
    let mut run = Run::new();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    let (_, ready) = group(&run);
    for _ in 0..2 {
        run.render(64);
        // Model an offline caller rendering several blocks on one clock sample.
        run.mixer.clock.set_replay_sample(0);
    }
    ready.store(true, Ordering::Release);
    run.render(97);
    capture.stop();
    let log = capture.snapshot();
    assert!(matches!(
        recorded_gate(&log),
        RecordedGroupGate::Started {
            dsp_sample: 0,
            render_frame: 128
        }
    ));
    assert!(run.samples[..256].iter().all(|sample| *sample == 0.0));
    assert!(run.samples[256..].iter().any(|sample| sample.abs() > 0.01));
    assert_eq!(replay(log, &[31, 11]), run.samples);
}

#[test]
fn command_capture_replay_does_not_free_cancelled_group_capacity_before_its_original_render_frame()
{
    let mut run = Run::configured(AudioConfig {
        buffer_size: 64,
        physical_voices: 1,
        virtual_voices: 2,
        ..Default::default()
    });
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    let (gate, _) = group(&run);
    run.render(64);
    run.audio.try_send(oscillator(90, 0.0)).unwrap();
    run.render(32);
    gate.cancel();
    run.render(32);
    run.audio.try_send(oscillator(91, 0.0)).unwrap();
    run.render(97);
    capture.stop();
    let log = capture.snapshot();
    assert!(matches!(
        recorded_gate(&log),
        RecordedGroupGate::Cancelled {
            render_frame: Some(96)
        }
    ));
    assert!(run.samples[..256].iter().all(|sample| *sample == 0.0));
    assert!(run.samples[256..].iter().any(|sample| sample.abs() > 0.01));
    assert_eq!(replay(log, &[23, 41]), run.samples);
}

#[test]
fn command_capture_replay_keeps_a_waiting_group_silent_after_recording_stops() {
    let mut run = Run::new();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    let (_, ready) = group(&run);
    run.render(64);
    run.render(64);
    capture.stop();
    let waiting = capture.snapshot();
    let expected = std::mem::take(&mut run.samples);
    assert!(matches!(
        recorded_gate(&waiting),
        RecordedGroupGate::Waiting
    ));
    ready.store(true, Ordering::Release);
    run.render(64);
    let settled = capture.snapshot();
    assert!(matches!(
        recorded_gate(&settled),
        RecordedGroupGate::Started {
            render_frame: 128,
            ..
        }
    ));
    assert_eq!(waiting.render_blocks, settled.render_blocks);
    assert_eq!(replay(waiting, &[13]), expected);
    assert_eq!(replay(settled, &[17]), expected);
}
