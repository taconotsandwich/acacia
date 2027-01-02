use super::bus_path;
use crate::*;
use acacia_audio_clock::AudioFade;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;

use acacia_audio_core::{AudioBusId, AudioVoiceId, clip::AudioClip};
use acacia_audio_device::{AudioMixer, AudioState};
use acacia_audio_spatial::SpatialParams;

use acacia_audio_effects::effects::AudioEffectConfig;
#[cfg(test)]
use acacia_audio_mixer::mixer::state::MixerEngine;
use acacia_audio_mixer::mixer::state::delivery::MixerDeliveryInternal;
use acacia_audio_mixer::{
    command::AudioCommand, command::VoiceStart, config::AudioBusConfig, config::AudioMixerSettings,
    schema::hdr::AudioHdrConfig, schema::hdr::AudioHdrReleaseMode, state::options::AudioPlayOptions,
};
use acacia_audio_spatial::spatial::listeners::AudioListener;
use acacia_audio_voice::voice::monitor::AudioVoiceMonitorInternal;
use acacia_audio_voice::{
    voice::monitor::AudioVoiceMonitor, voice::oscillator::AudioOscillatorOptions, voice::source::VoiceSource,
};
use glam::Vec3;
use std::f32::consts::FRAC_1_SQRT_2;
use std::sync::Arc;

const MASTER: AudioBusId = AudioBusId::MASTER;
const BLOCK: usize = 480;
/// The peak of a sine oscillator's own output.
const OSCILLATOR: f32 = 0.5;

struct Mix {
    audio: AudioState,
    mixer: AudioMixer,
    engine: MixerEngine,
    receiver: crossbeam_channel::Receiver<AudioCommand>,
}

impl Mix {
    fn new() -> Self {
        Self::configured(Default::default())
    }

    fn configured(config: AudioMixerSettings) -> Self {
        let config = AudioMixerSettings {
            buffer_size: 1024,
            ..config
        };
        let (sender, receiver) = crossbeam_channel::bounded(64);
        let audio = AudioState::new(sender, &config);
        let mixer = AudioMixer::new(audio.mixer_parts(), &config).unwrap();
        let mut engine = MixerEngine::new_from_config(&config);
        engine.clock = audio.clock_handle();
        Self {
            audio,
            mixer,
            engine,
            receiver,
        }
    }

    fn commands(&mut self) {
        while let Ok(command) = self.receiver.try_recv() {
            self.engine.apply_command(command).unwrap();
        }
    }

    fn render(&mut self, frames: usize) -> Vec<f32> {
        self.commands();
        self.engine.prepare_delivery_render(frames).unwrap();
        let mut output = vec![0.0; frames * 2];
        self.engine.render(&mut output, frames, 2, 48_000);
        self.engine.advance_clock(frames as u64);
        output
    }

    fn hold(&mut self, level: f32, options: AudioPlayOptions) -> AudioVoiceId {
        let clip = AudioClip::buffered(
            Arc::from([level; BLOCK]),
            48_000,
            1,
            BLOCK as u64,
            BLOCK as f64 / 48_000.0,
        );
        self.audio
            .play(
                &clip,
                &AudioPlayOptions {
                    looping: true,
                    ..options
                },
            )
            .unwrap()
    }

    fn section(&self) -> Option<MixInspection> {
        AudioInspection::capture(&self.audio, &self.mixer, None, None).mix
    }

    fn reading(&self, voice: AudioVoiceId) -> VoiceContributionInspection {
        self.section()
            .expect("a voice is sounding")
            .voices
            .into_iter()
            .find(|reading| reading.voice == voice)
            .expect("the voice is listed")
    }
}

fn close(actual: f32, expected: f32) {
    assert!((actual - expected).abs() < 1e-5, "{actual} against {expected}");
}

fn assert_reads(reading: &VoiceContributionInspection, gain: f32, peak: f32, rms: f32) {
    close(reading.rendered_gain, gain);
    close(reading.peak, peak);
    close(reading.rms, rms);
}

fn assert_silent(reading: &VoiceContributionInspection) {
    assert_reads(reading, 0.0, 0.0, 0.0);
}

/// Peak and RMS of a rendered block, measured without the monitor.
fn measured(output: &[f32]) -> (f32, f32) {
    let peak = output.iter().fold(0.0_f32, |peak, s| peak.max(s.abs()));
    let squares: f32 = output.iter().map(|sample| sample * sample).sum();
    (peak, (squares / output.len() as f32).sqrt())
}

#[test]
fn a_held_signal_reads_its_level_through_the_pan_law() {
    let mut mix = Mix::new();
    let voice = mix.hold(0.5, Default::default());
    let output = mix.render(BLOCK);
    let reading = mix.reading(voice);
    let level = 0.5 * FRAC_1_SQRT_2;
    assert_reads(&reading, FRAC_1_SQRT_2, level, level);
    assert_eq!(reading.bus, MASTER);
    assert_eq!(reading.bus_path, ["Master"]);
    let (peak, rms) = measured(&output);
    close(reading.peak, peak);
    close(reading.rms, rms);
}

#[test]
fn a_sine_reads_its_peak_and_rms() {
    let mut mix = Mix::new();
    let voice = mix
        .audio
        .play_oscillator(
            AudioOscillatorOptions {
                frequency: 1_000.0,
                ..Default::default()
            },
            &AudioPlayOptions::default(),
        )
        .unwrap();
    let output = mix.render(BLOCK);
    let reading = mix.reading(voice);
    close(reading.rendered_gain, FRAC_1_SQRT_2);
    assert!((reading.peak - OSCILLATOR * FRAC_1_SQRT_2).abs() < 1e-3, "{reading:?}");
    assert!((reading.rms - OSCILLATOR * 0.5).abs() < 1e-3, "{reading:?}");
    let (peak, rms) = measured(&output);
    close(reading.peak, peak);
    close(reading.rms, rms);
}

#[test]
fn volume_moves_the_gain_and_the_meter_together() {
    let mut mix = Mix::new();
    let voice = mix.hold(
        0.5,
        AudioPlayOptions {
            volume: 0.25,
            ..Default::default()
        },
    );
    mix.render(BLOCK);
    let quiet = 0.25 * FRAC_1_SQRT_2;
    assert_reads(&mix.reading(voice), quiet, 0.5 * quiet, 0.5 * quiet);

    mix.audio.set_volume(voice, 0.5, AudioFade::IMMEDIATE).unwrap();
    mix.render(BLOCK);
    let louder = 0.5 * FRAC_1_SQRT_2;
    assert_reads(&mix.reading(voice), louder, 0.5 * louder, 0.5 * louder);
}

#[test]
fn a_hard_pan_keeps_the_gain_and_the_rms_and_raises_the_peak() {
    let mut mix = Mix::new();
    let voice = mix.hold(
        0.5,
        AudioPlayOptions {
            pan: -1.0,
            ..Default::default()
        },
    );
    let output = mix.render(BLOCK);
    let rms = 0.5 * FRAC_1_SQRT_2;
    assert_reads(&mix.reading(voice), FRAC_1_SQRT_2, 0.5, rms);
    let (peak, measured_rms) = measured(&output);
    close(peak, 0.5);
    close(measured_rms, rms);
}

#[test]
fn each_voice_reads_its_own_signal_and_the_bus_reads_the_sum() {
    let mut mix = Mix::new();
    let loud = mix.hold(0.5, Default::default());
    let quiet = mix.hold(0.125, Default::default());
    mix.render(BLOCK);
    let level = FRAC_1_SQRT_2;
    assert_reads(&mix.reading(loud), level, 0.5 * level, 0.5 * level);
    assert_reads(&mix.reading(quiet), level, 0.125 * level, 0.125 * level);
    assert_eq!(mix.section().unwrap().voices.len(), 2);
    let bus = mix.engine.graph.buses[0].meter.read();
    close(bus.peak[0], 0.625 * level);
}

#[test]
fn a_lone_voice_reads_what_its_bus_reads_at_any_block_size() {
    // Loud for 512 frames, then silent, so peak falls and RMS goes to zero.
    let level = 0.5 * FRAC_1_SQRT_2;
    let falling = level * 10.0_f32.powf(-12.0 * 512.0 / 48_000.0 / 20.0);
    for block in [64, 256] {
        let mut samples = [0.0; 2_048];
        samples[..512].fill(0.5);
        let clip = AudioClip::buffered(Arc::from(samples), 48_000, 1, 2_048, 2_048.0 / 48_000.0);
        let mut mix = Mix::new();
        let voice = mix
            .audio
            .play(
                &clip,
                &AudioPlayOptions {
                    looping: true,
                    ..Default::default()
                },
            )
            .unwrap();
        for _ in 0..1_024 / block {
            mix.render(block);
            let reading = mix.reading(voice);
            let bus = mix.engine.graph.buses[0].meter.read();
            close(reading.peak, bus.peak[0]);
            close(reading.rms, bus.rms[0]);
        }
        // A silent block says nothing about gain, so the last one stands.
        assert_reads(&mix.reading(voice), FRAC_1_SQRT_2, falling, 0.0);
    }
}

#[test]
fn a_voice_that_has_only_played_silence_has_no_section() {
    let mut mix = Mix::new();
    mix.hold(0.0, Default::default());
    mix.render(BLOCK);
    assert!(mix.section().is_none());
}

#[test]
fn an_hdr_window_lands_in_the_gain_and_the_meter() {
    // Full-scale controls sit 12 dB over this window, so it holds 9 dB.
    let window = AudioHdrConfig {
        threshold_db: -12.0,
        ratio: 4.0,
        attack_seconds: 0.0,
        release_seconds: 0.0,
        release_mode: AudioHdrReleaseMode::Exponential,
    };
    let mut mix = Mix::new();
    mix.audio.set_bus_hdr(MASTER, Some(window)).unwrap();
    let voice = mix.hold(0.5, Default::default());
    mix.render(BLOCK);
    let output = mix.render(BLOCK);
    close(mix.engine.graph.hdr.reduction_db(0), 9.0);
    let window_gain = 10.0_f32.powf(-9.0 / 20.0);
    let reading = mix.reading(voice);
    close(reading.rendered_gain, FRAC_1_SQRT_2 * window_gain);
    close(reading.rms, 0.5 * FRAC_1_SQRT_2 * window_gain);
    close(reading.rms, measured(&output).1);
}

#[test]
fn a_voice_effect_moves_the_meter_and_not_the_gain() {
    let mut mix = Mix::new();
    let voice = mix.hold(0.5, Default::default());
    mix.render(BLOCK);
    mix.audio
        .add_effect(voice, &AudioEffectConfig::Gain { gain_db: -6.0 })
        .unwrap();
    mix.render(BLOCK);
    let output = mix.render(BLOCK);
    let reading = mix.reading(voice);
    close(reading.rendered_gain, FRAC_1_SQRT_2);
    let expected = 0.5 * FRAC_1_SQRT_2 * 10.0_f32.powf(-6.0 / 20.0);
    close(reading.rms, expected);
    close(reading.rms, measured(&output).1);
}

#[test]
fn a_spatial_voice_reads_what_the_listener_path_rendered() {
    let gain_at = |volume: f32| {
        let mut mix = Mix::new();
        mix.engine
            .apply_command(AudioCommand::SetListener {
                index: 0,
                listener: Some(AudioListener {
                    volume,
                    ..Default::default()
                }),
            })
            .unwrap();
        let monitor = AudioVoiceMonitor::default();
        let start = VoiceStart {
            monitor: Some(monitor.clone()),
            spatial: Some(SpatialParams {
                position: Vec3::ZERO,
                ..Default::default()
            }),
            ..Default::default()
        };
        mix.engine
            .apply_command(AudioCommand::PlayVoice {
                voice_id: AudioVoiceId::from_raw(1),
                source: VoiceSource::Buffer,
                clip_data: Arc::from([0.5; 4_800]),
                clip_sample_rate: 48_000,
                clip_channels: 1,
                start,
            })
            .unwrap();
        let output = mix.render(BLOCK);
        let energy: f32 = output.iter().map(|sample| sample * sample).sum();
        let input = 2.0 * BLOCK as f32 * 0.25;
        let gain = monitor.contribution().rendered_gain;
        close(gain, (energy / input).sqrt());
        gain
    };
    let unit = gain_at(1.0);
    assert!(unit > 0.1, "{unit}");
    close(gain_at(0.5), unit * 0.5);
}

#[test]
fn a_virtual_voice_reads_zero_and_its_level_again_on_return() {
    let mut mix = Mix::configured(AudioMixerSettings {
        physical_voices: 1,
        virtual_voices: 4,
        ..Default::default()
    });
    let low = mix.hold(
        0.5,
        AudioPlayOptions {
            priority: acacia_audio_core::AudioPriority::new(1),
            ..Default::default()
        },
    );
    mix.render(BLOCK);
    let level = 0.5 * FRAC_1_SQRT_2;
    assert_reads(&mix.reading(low), FRAC_1_SQRT_2, level, level);

    let high = mix.hold(
        0.25,
        AudioPlayOptions {
            priority: acacia_audio_core::AudioPriority::new(255),
            ..Default::default()
        },
    );
    mix.render(BLOCK);
    assert_silent(&mix.reading(low));
    let quieter = 0.25 * FRAC_1_SQRT_2;
    assert_reads(&mix.reading(high), FRAC_1_SQRT_2, quieter, quieter);

    mix.audio.stop_at(high, 0.into(), AudioFade::IMMEDIATE).unwrap();
    mix.render(BLOCK);
    assert_reads(&mix.reading(low), FRAC_1_SQRT_2, level, level);
}

#[test]
fn a_paused_voice_reads_zero_until_it_resumes() {
    let mut mix = Mix::new();
    let paused = mix.hold(0.5, Default::default());
    let playing = mix.hold(0.25, Default::default());
    mix.render(BLOCK);
    mix.audio.pause(paused).unwrap();
    mix.render(BLOCK);
    mix.render(BLOCK);
    assert_silent(&mix.reading(paused));
    let level = 0.25 * FRAC_1_SQRT_2;
    assert_reads(&mix.reading(playing), FRAC_1_SQRT_2, level, level);

    mix.audio.resume(paused).unwrap();
    mix.render(BLOCK);
    mix.render(BLOCK);
    let reading = mix.reading(paused);
    close(reading.rendered_gain, FRAC_1_SQRT_2);
    close(reading.rms, 0.5 * FRAC_1_SQRT_2);
}

#[test]
fn a_voice_on_a_paused_bus_reads_zero() {
    let mut mix = Mix::configured(AudioMixerSettings {
        buses: vec![AudioBusConfig {
            name: "Sfx".into(),
            ..Default::default()
        }],
        ..Default::default()
    });
    let sfx = mix.mixer.find_bus("Sfx").unwrap();
    let held = mix.hold(
        0.5,
        AudioPlayOptions {
            bus: sfx,
            ..Default::default()
        },
    );
    let free = mix.hold(0.25, Default::default());
    mix.render(BLOCK);
    assert!(mix.reading(held).rms > 0.0);
    mix.engine
        .apply_command(AudioCommand::SetBusPause {
            bus_id: sfx,
            paused: true,
        })
        .unwrap();
    mix.render(BLOCK);
    assert_silent(&mix.reading(held));
    assert!(mix.reading(free).rms > 0.0);
}

#[test]
fn the_bus_path_climbs_from_the_voice_bus_to_master() {
    let mut mix = Mix::configured(AudioMixerSettings {
        buses: vec![
            AudioBusConfig {
                name: "Music".into(),
                ..Default::default()
            },
            AudioBusConfig {
                name: "Music/Stems".into(),
                ..Default::default()
            },
            AudioBusConfig {
                name: "Duck".into(),
                parent: Some("Music".into()),
                ..Default::default()
            },
        ],
        ..Default::default()
    });
    let stems = mix.mixer.find_bus("Music/Stems").unwrap();
    let duck = mix.mixer.find_bus("Duck").unwrap();
    let on = |bus| AudioPlayOptions {
        bus,
        ..Default::default()
    };
    let stem_voice = mix.hold(0.5, on(stems));
    let duck_voice = mix.hold(0.5, on(duck));
    mix.render(BLOCK);
    let reading = mix.reading(stem_voice);
    assert_eq!(reading.bus, stems);
    assert_eq!(reading.bus_path, ["Music/Stems", "Music", "Master"]);
    assert_eq!(mix.reading(duck_voice).bus_path, ["Duck", "Music", "Master"]);
    assert_eq!(bus_path(&mix.mixer, AudioBusId::from_raw(99)), ["Master"]);
}

#[test]
fn the_section_stays_out_of_the_json_until_a_voice_sounds() {
    let json = |mix: &Mix| {
        AudioInspection::capture(&mix.audio, &mix.mixer, None, None)
            .to_json()
            .unwrap()
    };
    let has_section = |bytes: &[u8]| bytes.windows(6).any(|window| window == b"\"mix\":");
    let mut mix = Mix::new();
    assert!(!has_section(&json(&mix)));
    let voice = mix.hold(0.5, Default::default());
    assert!(!has_section(&json(&mix)), "queued, not rendered");
    mix.render(BLOCK);

    while mix.receiver.try_recv().is_ok() {}
    let bytes = json(&mix);
    assert!(mix.receiver.is_empty(), "inspection sends no commands");
    assert!(has_section(&bytes));
    let parsed: AudioInspection = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(parsed.mix.unwrap().voices, [mix.reading(voice)]);

    mix.audio.stop(voice, AudioFade::IMMEDIATE).unwrap();
    mix.render(BLOCK);
    assert!(!has_section(&json(&mix)), "a stopped voice is gone");
}

#[test]
fn a_finished_voice_leaves_the_list() {
    let mut mix = Mix::new();
    let clip = AudioClip::buffered(Arc::from([0.5; 64]), 48_000, 1, 64, 64.0 / 48_000.0);
    let done = mix.audio.play(&clip, &AudioPlayOptions::default()).unwrap();
    let held = mix.hold(0.25, Default::default());
    mix.render(BLOCK);
    let voices = mix.section().unwrap().voices;
    assert_eq!(voices.len(), 1, "{voices:?}");
    assert_eq!(voices[0].voice, held);
    assert_ne!(voices[0].voice, done);
}

#[test]
fn a_bad_sample_neither_pins_the_meter_nor_reaches_the_json() {
    let monitor = AudioVoiceMonitor::default();
    monitor.record_contribution(&[1.0, 1.0], &[f32::INFINITY, f32::NAN], 2, 48_000);
    let bad = monitor.contribution();
    assert!(
        [bad.rendered_gain, bad.peak, bad.rms]
            .iter()
            .all(|value| value.is_finite()),
        "{bad:?}"
    );
    monitor.record_contribution(&[1.0, 1.0], &[0.5, 0.5], 2, 48_000);
    let good = monitor.contribution();
    close(good.rendered_gain, 0.5);
    close(good.peak, 0.5);
    close(good.rms, 0.5);
}

#[test]
fn metering_allocates_nothing_on_the_render_path() {
    let mut mix = Mix::configured(AudioMixerSettings {
        physical_voices: 4,
        virtual_voices: 8,
        ..Default::default()
    });
    mix.audio
        .set_bus_hdr(
            MASTER,
            Some(AudioHdrConfig {
                threshold_db: -12.0,
                ratio: 4.0,
                attack_seconds: 0.0,
                release_seconds: 0.1,
                release_mode: AudioHdrReleaseMode::Exponential,
            }),
        )
        .unwrap();
    let voices: Vec<_> = (0..6)
        .map(|priority| {
            mix.hold(
                0.5,
                AudioPlayOptions {
                    priority: acacia_audio_core::AudioPriority::new(priority),
                    ..Default::default()
                },
            )
        })
        .collect();
    mix.render(1_024);
    mix.audio.pause(voices[4]).unwrap();
    mix.audio.stop(voices[5], AudioFade::IMMEDIATE).unwrap();
    let mut output = vec![0.0; 2_048];
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        mix.commands();
        for _ in 0..4 {
            mix.engine.render(&mut output, 1_024, 2, 48_000);
            mix.engine.advance_clock(1_024);
        }
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert!(mix.reading(voices[3]).rms > 0.0, "the meter ran");
    assert_silent(&mix.reading(voices[4]));
    mix.engine.drain_reclaims();
}
