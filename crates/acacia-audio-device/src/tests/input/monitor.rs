use acacia_audio_core::AudioError;
use acacia_audio_io::engine::monitor_input;
use acacia_audio_io::engine::monitor_voice;
use acacia_audio_pcm::engine::pcm_stream_voice;

use acacia_audio_io::{AudioInputMonitorOptions, AudioInputSession};
use acacia_audio_mixer::input::types::AudioInputDiagnostics;
use crossbeam_channel::Receiver;

use super::*;
use crate::{Audio, AudioState};
use acacia_audio_clock::AudioFade;
use acacia_audio_core::AudioVoiceId;
use acacia_audio_mixer::command::AudioCommand;
use acacia_audio_mixer::config::AudioMixerSettings;
use acacia_audio_mixer::mixer::state::MixerEngine;
use acacia_audio_voice::voice::source::AudioPlaybackState;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

const RATE: u32 = 48_000;
const LATENCY_MS: u32 = 10;
/// What `LATENCY_MS` comes to at the output rate.
const LATENCY_FRAMES: usize = 480;
const BLOCK: usize = 96;
/// Frames the test ring holds at the device rate.
const RING_FRAMES: usize = 4_800;

#[test]
fn protected_monitoring_shares_pcm_limits_but_allows_explicit_replacement() {
    let mut rig = rig(RATE, 1);
    rig.audio
        .configure_concurrency(
            "live",
            acacia_audio_mixer::event::concurrency::AudioConcurrencySettings {
                rule: acacia_audio_mixer::event::concurrency::AudioConcurrencyRule::StopOldest,
                ..Default::default()
            },
        )
        .unwrap();
    let concurrency = acacia_audio_core::AudioConcurrencyOptions {
        groups: vec!["live".into()],
        protected: true,
        ..Default::default()
    };
    let options = AudioInputMonitorOptions {
        concurrency: concurrency.clone(),
        ..Default::default()
    };
    let first = monitor_input(&mut rig.input, &mut rig.audio, &options).unwrap();
    rig.apply_commands();
    assert!(
        rig.audio
            .play_pcm_stream(acacia_audio_pcm::push::AudioPcmStreamOptions {
                concurrency: acacia_audio_core::AudioConcurrencyOptions {
                    protected: false,
                    ..concurrency.clone()
                },
                ..Default::default()
            })
            .is_err()
    );
    assert_eq!(monitor_voice(&rig.input), Some(first));
    let second = monitor_input(&mut rig.input, &mut rig.audio, &options).unwrap();
    assert_ne!(first, second);
    rig.apply_commands();
    assert!(rig.audio.remove_concurrency("live").is_err());
    rig.input.stop_monitor(&mut rig.audio, AudioFade::IMMEDIATE).unwrap();
    rig.apply_commands();
    let stream = rig
        .audio
        .play_pcm_stream(acacia_audio_pcm::push::AudioPcmStreamOptions {
            concurrency,
            ..Default::default()
        })
        .unwrap();
    assert_ne!(pcm_stream_voice(&stream), second);
    assert!(rig.input.is_capturing());
}

/// The game side, the device callback, and the mixer of one capture.
pub(super) struct Rig {
    pub(super) input: AudioInputSession,
    pub(super) writer: CaptureWriter,
    pub(super) audio: Audio,
    commands: Receiver<AudioCommand>,
    pub(super) mixer: MixerEngine,
}

pub(super) fn rig(device_sample_rate: u32, device_channels: u16) -> Rig {
    let config = AudioMixerSettings {
        mix_layout: Some(acacia_audio_core::AudioSpeakerLayout::for_channels(device_channels).unwrap()),
        buffer_size: BLOCK as u32,
        ..Default::default()
    };
    let (sender, commands) = crossbeam_channel::bounded(8);
    let (writer, reader) = ring(RING_FRAMES, usize::from(device_channels), &clock(RATE));
    let input = AudioInputSession::with_capture(reader, format(device_sample_rate, device_channels, RATE, 1)).unwrap();
    Rig {
        input,
        writer,
        audio: AudioState::new(sender, &config).into_audio(),
        commands,
        mixer: MixerEngine::new_from_config(&config),
    }
}

impl Rig {
    fn monitor(&mut self, latency_ms: u32) -> AudioVoiceId {
        let options = AudioInputMonitorOptions {
            latency_ms,
            ..AudioInputMonitorOptions::default()
        };
        let voice = monitor_input(&mut self.input, &mut self.audio, &options).unwrap();
        self.apply_commands();
        voice
    }

    pub(super) fn apply_commands(&mut self) {
        while let Ok(command) = self.commands.try_recv() {
            assert!(self.mixer.apply_command(command).is_ok());
        }
    }

    fn render(&mut self, frames: usize, channels: usize) -> Vec<f32> {
        let mut output = vec![0.0; frames * channels];
        self.mixer.render(&mut output, frames, channels, RATE);
        output
    }
}

#[test]
fn the_monitor_voice_plays_the_microphone_one_latency_behind() {
    const BLOCKS: usize = 20;
    let mut rig = rig(RATE, 1);
    let signal = sine(BLOCKS * BLOCK, 440.0, RATE, 1);
    let voice = rig.monitor(LATENCY_MS);

    let mut output = Vec::new();
    for block in signal.chunks(BLOCK) {
        rig.writer.write(block);
        output.extend(rig.render(BLOCK, 1));
    }

    // The write that fills one latency starts the voice, and the render of
    // that same period already plays it: one block less than the latency.
    let delay = LATENCY_FRAMES - BLOCK;
    assert_eq!(monitor_voice(&rig.input), Some(voice));
    assert_eq!(
        AudioState::of(&rig.audio).voice_state(voice),
        AudioPlaybackState::Playing
    );
    assert!(output[..delay].iter().all(|sample| *sample == 0.0));
    assert_eq!(output[delay..], signal[..signal.len() - delay]);
    let mut read = vec![0.0; signal.len()];
    let mut offset = 0;
    while offset < read.len() {
        let result = rig.input.read(&mut read[offset..]).unwrap();
        assert!(result.frames > 0);
        offset += result.frames;
    }
    assert_eq!(read, signal);
    assert_eq!(rig.input.diagnostics(), AudioInputDiagnostics::default());
}

#[test]
fn stopping_the_monitor_ends_the_voice_and_frees_the_ring() {
    let mut rig = rig(RATE, 1);
    let voice = rig.monitor(LATENCY_MS);
    rig.writer.write(&sine(LATENCY_FRAMES, 440.0, RATE, 1));
    rig.render(BLOCK, 1);

    rig.input.stop_monitor(&mut rig.audio, AudioFade::IMMEDIATE).unwrap();
    rig.apply_commands();
    rig.render(240, 1);
    let output = rig.render(BLOCK, 1);

    assert_eq!(monitor_voice(&rig.input), None);
    assert!(rig.input.is_capturing());
    assert!(output.iter().all(|sample| *sample == 0.0));
    assert!(!rig.mixer.active_voices.contains_key(&voice));
    AudioState::of_mut(&mut rig.audio).reconcile_voices();
    assert_eq!(
        AudioState::of(&rig.audio).voice_state(voice),
        AudioPlaybackState::Invalid
    );
    acacia_audio_io::engine::lock_input_session(&rig.input).reap_monitor();
    assert_eq!(
        acacia_audio_io::engine::lock_input_session(&rig.input).retired.len(),
        1,
        "the mixer still holds the ring"
    );
    assert_eq!(rig.mixer.drain_reclaims(), 1);
    acacia_audio_io::engine::lock_input_session(&rig.input).reap_monitor();
    assert!(
        acacia_audio_io::engine::lock_input_session(&rig.input)
            .retired
            .is_empty()
    );
    rig.writer.write(&[0.5; BLOCK]);
    assert_eq!(rig.input.diagnostics().monitor_overflow_frames, 0);
}

#[test]
fn stopping_the_capture_lets_the_voice_play_out_its_queue() {
    let mut rig = rig(RATE, 1);
    let voice = rig.monitor(LATENCY_MS);
    let signal = sine(LATENCY_FRAMES, 440.0, RATE, 1);
    rig.writer.write(&signal);
    rig.input.stop();

    let output = rig.render(LATENCY_FRAMES + BLOCK, 1);

    assert!(!rig.input.is_capturing());
    assert_eq!(monitor_voice(&rig.input), None);
    assert_eq!(output[..LATENCY_FRAMES], signal[..]);
    assert!(output[LATENCY_FRAMES..].iter().all(|sample| *sample == 0.0));
    assert!(!rig.mixer.active_voices.contains_key(&voice));
    assert_eq!(acacia_audio_io::engine::lock_input_session(&rig.input).retired.len(), 1);
    assert_eq!(rig.mixer.drain_reclaims(), 1);
    acacia_audio_io::engine::lock_input_session(&rig.input).reap_monitor();
    assert!(
        acacia_audio_io::engine::lock_input_session(&rig.input)
            .retired
            .is_empty()
    );
}

#[test]
fn a_lost_device_ends_the_monitor_with_the_capture() {
    let mut rig = rig(RATE, 1);
    let voice = rig.monitor(LATENCY_MS);
    rig.writer.shared().report_lost("unplugged".to_string());

    assert!(acacia_audio_io::engine::lock_input_session(&rig.input).take_lost());
    assert!(!rig.input.is_capturing());
    assert_eq!(monitor_voice(&rig.input), None);
    assert_eq!(acacia_audio_io::engine::lock_input_session(&rig.input).retired.len(), 1);
    rig.render(BLOCK, 1);
    assert!(!rig.mixer.active_voices.contains_key(&voice));
    assert_eq!(rig.mixer.drain_reclaims(), 1);
    acacia_audio_io::engine::lock_input_session(&rig.input).reap_monitor();
    assert!(
        acacia_audio_io::engine::lock_input_session(&rig.input)
            .retired
            .is_empty()
    );
}

#[test]
fn the_watch_system_lets_go_of_a_voice_the_mixer_ended() {
    let mut rig = rig(RATE, 1);
    let voice = rig.monitor(LATENCY_MS);
    AudioState::of_mut(&mut rig.audio)
        .stop(voice, AudioFade::IMMEDIATE)
        .unwrap();
    rig.apply_commands();
    rig.render(BLOCK, 1);
    assert_eq!(rig.mixer.drain_reclaims(), 1);
    assert_eq!(monitor_voice(&rig.input), Some(voice));

    let Rig { input, .. } = rig;
    let mut app = watched_session(&input);
    app.update();

    assert_eq!(monitor_voice(&input), None);
    assert!(acacia_audio_io::engine::lock_input_session(&input).retired.is_empty());
    assert!(input.is_capturing());
}

#[test]
fn a_monitor_needs_a_capture_that_the_mixer_can_play() {
    let config = AudioMixerSettings::default();
    let (sender, commands) = crossbeam_channel::bounded(8);
    let mut audio = AudioState::new(sender, &config).into_audio();
    let options = AudioInputMonitorOptions::default();

    let mut idle = idle_session();
    assert!(matches!(
        monitor_input(&mut idle, &mut audio, &options),
        Err(AudioError::InvalidParameter { name: "input", .. })
    ));
    assert_eq!(monitor_voice(&idle), None);
    idle.stop_monitor(&mut audio, AudioFade::IMMEDIATE).unwrap();

    let (_writer, reader) = ring(RING_FRAMES, 1, &clock(RATE));
    let mut input = AudioInputSession::with_capture(reader, format(RATE, 1, RATE, 1)).unwrap();
    assert!(matches!(
        monitor_input(
            &mut input,
            &mut audio,
            &AudioInputMonitorOptions {
                latency_ms: 0,
                ..options.clone()
            }
        ),
        Err(AudioError::InvalidParameter { name: "latency_ms", .. })
    ));

    let (_writer, reader) = ring(RING_FRAMES, 65, &clock(RATE));
    assert!(matches!(
        AudioInputSession::with_capture(reader, format(RATE, 65, RATE, 65)),
        Err(AudioError::InvalidParameter { name: "format", .. })
    ));
    assert!(commands.try_recv().is_err(), "nothing reached the mixer");
}

#[test]
fn a_monitor_voice_has_no_clip_to_seek_or_loop() {
    let mut rig = rig(RATE, 1);
    let voice = rig.monitor(LATENCY_MS);

    for result in [
        AudioState::of_mut(&mut rig.audio).seek(voice, 0.0),
        AudioState::of_mut(&mut rig.audio).set_looping(voice, true),
        AudioState::of_mut(&mut rig.audio).set_loop_region(voice, Some(0..1)),
    ] {
        assert!(matches!(
            result,
            Err(AudioError::InvalidParameter {
                name: "voice",
                reason: "plays a live stream"
            })
        ));
    }
    AudioState::of_mut(&mut rig.audio)
        .set_volume(voice, 0.5, AudioFade::IMMEDIATE)
        .unwrap();
    assert_eq!(
        AudioState::of(&rig.audio).voice_state(voice),
        AudioPlaybackState::Playing
    );
}

#[test]
fn writing_with_a_monitor_never_allocates() {
    let mut rig = rig(RATE, 1);
    rig.monitor(LATENCY_MS);
    let block = sine(BLOCK, 440.0, RATE, 1);
    let flood = sine(RING_FRAMES + 2_880, 440.0, RATE, 1);

    let operations = measure_memory_operations(|| {
        rig.writer.write(&block);
        rig.writer.write(&flood);
    });

    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
    let diagnostics = rig.input.diagnostics();
    assert_eq!(diagnostics.overflow_frames, 2_976);
    assert_eq!(diagnostics.overflows, 1);
    assert_eq!(diagnostics.monitor_overflow_frames, 5_856);
    assert_eq!(diagnostics.monitor_underrun_frames, 0);
}

#[test]
fn the_mixer_converts_a_device_at_another_rate_and_width() {
    const DEVICE_RATE: u32 = 44_100;
    const DEVICE_BLOCK: usize = 441;
    let mut rig = rig(DEVICE_RATE, 2);
    let voice = rig.monitor(40);
    let signal = sine(10 * DEVICE_BLOCK, 440.0, DEVICE_RATE, 2);

    let mut output = Vec::new();
    for block in signal.chunks(DEVICE_BLOCK * 2) {
        rig.writer.write(block);
        output.extend(rig.render(LATENCY_FRAMES, 2));
    }

    let peak = output.iter().fold(0.0_f32, |peak, sample| peak.max(sample.abs()));
    assert!(peak > 0.5, "peak {peak}");
    assert!(rig.mixer.active_voices.contains_key(&voice));
    assert_eq!(rig.input.diagnostics().monitor_underrun_frames, 0);
}

#[test]
fn monitor_budget_rejection_preserves_the_previous_monitor_and_retires_after_reclamation() {
    let mut rig = rig(RATE, 1);
    let first = rig.monitor(LATENCY_MS);
    let memory = rig.audio.memory();
    let bytes = memory.usage(None).reserved_bytes;
    assert!(
        memory
            .usage(Some(acacia_audio_core::AudioMemoryCategory::Streams))
            .reserved_bytes
            > 0
    );
    assert!(
        memory
            .usage(Some(acacia_audio_core::AudioMemoryCategory::Dsp))
            .reserved_bytes
            > 0
    );
    memory.set_limit(None, bytes).unwrap();
    let options = AudioInputMonitorOptions {
        latency_ms: LATENCY_MS,
        ..Default::default()
    };
    assert!(matches!(
        monitor_input(&mut rig.input, &mut rig.audio, &options),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert_eq!(monitor_voice(&rig.input), Some(first));
    assert!(rig.commands.is_empty());
    rig.writer.write(&[0.25; LATENCY_FRAMES]);
    assert_eq!(rig.render(BLOCK, 1), vec![0.25; BLOCK]);
    rig.input.stop_monitor(&mut rig.audio, AudioFade::IMMEDIATE).unwrap();
    rig.apply_commands();
    rig.render(240, 1);
    acacia_audio_io::engine::lock_input_session(&rig.input).reap_monitor();
    assert_eq!(memory.usage(None).reserved_bytes, bytes);
    rig.mixer.drain_reclaims();
    acacia_audio_io::engine::lock_input_session(&rig.input).reap_monitor();
    assert!(memory.usage(None).reserved_bytes > 0);
    AudioState::of_mut(&mut rig.audio).reconcile_voices();
    assert_eq!(
        memory
            .usage(Some(acacia_audio_core::AudioMemoryCategory::Streams))
            .reserved_bytes,
        0
    );
    drop(rig);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}
