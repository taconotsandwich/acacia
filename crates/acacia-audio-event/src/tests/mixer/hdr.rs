use acacia_audio_clock::Fade;
use acacia_audio_clock::SendTap;
use acacia_audio_core::{AudioError, BusId, VoiceId};
use acacia_audio_device::{AudioMixer, AudioState};
use acacia_audio_mixer::config::SendConfig;
#[cfg(test)]
use acacia_audio_mixer::mixer::state::MixerEngine;
use acacia_audio_mixer::mixer::state::delivery::MixerDeliveryInternal;
use acacia_audio_mixer::{
    command::AudioCommand, config::AudioConfig, schema::hdr::HdrConfig,
    schema::hdr::HdrReleaseMode, state::options::PlayOptions,
};
use acacia_audio_voice::voice::oscillator::OscillatorOptions;

/// A full-scale voice sits 12 dB over this window, so it holds 9 dB.
const WINDOW: HdrConfig = HdrConfig {
    threshold_db: -12.0,
    ratio: 4.0,
    attack_seconds: 0.0,
    release_seconds: 0.0,
    release_mode: HdrReleaseMode::Exponential,
};
const FULL_SCALE_REDUCTION_DB: f32 = 9.0;
const MASTER: BusId = BusId(0);
const MUSIC: BusId = BusId(1);
const SFX: BusId = BusId(2);

struct Mix {
    audio: AudioState,
    mixer: MixerEngine,
    receiver: crossbeam_channel::Receiver<AudioCommand>,
}

impl Mix {
    fn new() -> Self {
        Self::configured(Default::default())
    }

    fn configured(config: AudioConfig) -> Self {
        let config = AudioConfig {
            buffer_size: 1024,
            ..config
        };
        let (sender, receiver) = crossbeam_channel::bounded(64);
        let mut mixer = MixerEngine::new_from_config(&config);
        let audio = AudioState::new(sender, &config);
        mixer.clock = audio.clock_handle();
        Self {
            audio,
            mixer,
            receiver,
        }
    }

    fn tone(&mut self, frequency: f64, volume: f32, bus: BusId) -> VoiceId {
        self.audio
            .play_oscillator(
                OscillatorOptions {
                    frequency,
                    ..Default::default()
                },
                &PlayOptions {
                    volume,
                    bus,
                    ..Default::default()
                },
            )
            .unwrap()
    }

    fn render(&mut self, frames: usize, block: usize) -> Vec<f32> {
        let mut output = Vec::with_capacity(frames * 2);
        while output.len() < frames * 2 {
            while let Ok(command) = self.receiver.try_recv() {
                self.mixer.apply_command(command).unwrap();
            }
            self.mixer.prepare_delivery_render(block).unwrap();
            let mut chunk = vec![0.0; block * 2];
            self.mixer.render(&mut chunk, block, 2, 48_000);
            self.mixer.advance_clock(block as u64);
            output.extend_from_slice(&chunk);
        }
        output
    }

    fn reduction(&self, bus: BusId) -> f32 {
        let index = self.mixer.graph.layout.index(bus).unwrap();
        self.mixer.graph.hdr.reduction_db(index)
    }
}

fn gain(reduction_db: f32) -> f32 {
    10.0_f32.powf(-reduction_db / 20.0)
}

fn assert_close(actual: &[f32], expected: &[f32], tolerance: f32) {
    assert_eq!(actual.len(), expected.len());
    for (index, (actual, expected)) in actual.iter().zip(expected).enumerate() {
        assert!(
            (actual - expected).abs() <= tolerance,
            "sample {index}: {actual} against {expected}"
        );
    }
}

/// What a voice added on top of the same mix without it.
fn difference(mix: &[f32], without: &[f32]) -> Vec<f32> {
    mix.iter().zip(without).map(|(a, b)| a - b).collect()
}

#[test]
fn hdr_loud_voice_lowers_a_quiet_voice_by_the_window() {
    let render = |loud: bool, quiet: bool, window: Option<HdrConfig>| {
        let mut mix = Mix::new();
        mix.audio.set_bus_hdr(MASTER, window).unwrap();
        if loud {
            mix.tone(1_000.0, 1.0, MASTER);
        }
        if quiet {
            mix.tone(300.0, 0.1, MASTER);
        }
        let output = mix.render(1_024, 64);
        (output, mix.reduction(MASTER))
    };
    let (both, reduction) = render(true, true, Some(WINDOW));
    let (loud, _) = render(true, false, Some(WINDOW));
    let (quiet, _) = render(false, true, None);
    assert_eq!(reduction, FULL_SCALE_REDUCTION_DB);
    assert!(quiet.iter().any(|sample| sample.abs() > 0.01));

    // The first hop is the attack. The window has arrived by frame 32.
    let settled: Vec<_> = quiet[64..]
        .iter()
        .map(|sample| sample * gain(FULL_SCALE_REDUCTION_DB))
        .collect();
    assert_close(&difference(&both, &loud)[64..], &settled, 1e-5);
}

#[test]
fn hdr_window_reads_the_loudest_voice_and_not_the_sum() {
    let mut mix = Mix::new();
    mix.audio.set_bus_hdr(MASTER, Some(WINDOW)).unwrap();
    for frequency in [200.0, 300.0, 500.0, 700.0] {
        mix.tone(frequency, 1.0, MASTER);
    }
    mix.render(256, 64);
    assert_eq!(mix.reduction(MASTER), FULL_SCALE_REDUCTION_DB);
}

#[test]
fn hdr_window_below_threshold_or_absent_leaves_output_bit_identical() {
    let render = |window: Option<HdrConfig>, set: bool| {
        let mut mix = Mix::new();
        if set {
            mix.audio.set_bus_hdr(MASTER, window).unwrap();
        }
        mix.tone(300.0, 0.1, MASTER);
        mix.render(1_024, 64)
    };
    let untouched = render(None, false);
    assert_eq!(render(None, true), untouched);
    assert_eq!(render(Some(WINDOW), true), untouched);
}

#[test]
fn hdr_window_leaves_a_sibling_bus_alone() {
    let render = |music: bool, sfx: bool| {
        let mut mix = Mix::new();
        mix.audio.set_bus_hdr(MUSIC, Some(WINDOW)).unwrap();
        if music {
            mix.tone(1_000.0, 1.0, MUSIC);
        }
        if sfx {
            mix.tone(300.0, 0.1, SFX);
        }
        mix.render(1_024, 64)
    };
    assert_close(
        &difference(&render(true, true), &render(true, false)),
        &render(false, true),
        1e-6,
    );
}

#[test]
fn hdr_nested_window_reads_the_reduction_held_below_it() {
    let mut mix = Mix::new();
    mix.audio.set_bus_hdr(SFX, Some(WINDOW)).unwrap();
    mix.audio
        .set_bus_hdr(
            MASTER,
            Some(HdrConfig {
                threshold_db: -18.0,
                ratio: 2.0,
                ..WINDOW
            }),
        )
        .unwrap();
    mix.tone(1_000.0, 1.0, SFX);
    mix.render(256, 64);
    assert_eq!(mix.reduction(SFX), FULL_SCALE_REDUCTION_DB);
    // Nine decibels above -18 dB at a ratio of two.
    assert!((mix.reduction(MASTER) - 4.5).abs() < 1e-4);
}

#[test]
fn hdr_muted_bus_does_not_move_the_window_above_it() {
    let mut mix = Mix::new();
    mix.audio.set_bus_hdr(MASTER, Some(WINDOW)).unwrap();
    mix.tone(1_000.0, 1.0, MUSIC);
    let music = mix.mixer.graph.layout.index(MUSIC).unwrap();
    mix.mixer.graph.buses[music].muted = true;
    mix.render(256, 64);
    assert_eq!(mix.reduction(MASTER), 0.0);
}

#[test]
fn hdr_attack_and_release_follow_their_time_constants_at_any_block_size() {
    let config = HdrConfig {
        attack_seconds: 0.01,
        release_seconds: 0.05,
        ..WINDOW
    };
    for block in [16, 64, 256] {
        let mut mix = Mix::new();
        mix.audio.set_bus_hdr(MASTER, Some(config)).unwrap();
        let voice = mix.tone(1_000.0, 1.0, MASTER);
        mix.render(256, block);
        let expected = FULL_SCALE_REDUCTION_DB * (1.0 - (-(256.0 / 48_000.0) / 0.01_f32).exp());
        assert!(
            (mix.reduction(MASTER) - expected).abs() < 1e-3,
            "attack at block {block}: {} against {expected}",
            mix.reduction(MASTER)
        );
        mix.render(9_600, block);
        assert_eq!(mix.reduction(MASTER), FULL_SCALE_REDUCTION_DB);

        mix.audio.stop(voice, Fade::NONE).unwrap();
        mix.render(256, block);
        let start = mix.reduction(MASTER);
        assert!(start < FULL_SCALE_REDUCTION_DB && start > 0.0);
        mix.render(1_024, block);
        let expected = start * (-(1_024.0 / 48_000.0) / 0.05_f32).exp();
        assert!(
            (mix.reduction(MASTER) - expected).abs() < 1e-3,
            "release at block {block}: {} against {expected}",
            mix.reduction(MASTER)
        );
    }
}

#[test]
fn hdr_linear_release_falls_at_a_fixed_rate() {
    let mut mix = Mix::new();
    mix.audio
        .set_bus_hdr(
            MASTER,
            Some(HdrConfig {
                release_seconds: 0.1,
                release_mode: HdrReleaseMode::Linear,
                ..WINDOW
            }),
        )
        .unwrap();
    let voice = mix.tone(1_000.0, 1.0, MASTER);
    mix.render(256, 64);
    mix.audio.stop(voice, Fade::NONE).unwrap();
    mix.render(256, 64);
    let start = mix.reduction(MASTER);
    assert!(start < FULL_SCALE_REDUCTION_DB);
    mix.render(960, 64);
    // Ten decibels every 100 ms, across 20 ms.
    assert!((mix.reduction(MASTER) - (start - 2.0)).abs() < 1e-3);
    mix.render(9_600, 64);
    assert_eq!(mix.reduction(MASTER), 0.0);
}

#[test]
fn hdr_output_returns_to_bit_identical_once_the_window_has_released() {
    let render = |window: Option<HdrConfig>| {
        let mut mix = Mix::new();
        mix.audio.set_bus_hdr(MASTER, window).unwrap();
        let loud = mix.tone(1_000.0, 1.0, MASTER);
        mix.tone(300.0, 0.1, MASTER);
        mix.render(256, 64);
        mix.audio.stop(loud, Fade::NONE).unwrap();
        mix.render(4_800, 64);
        mix.render(1_024, 64)
    };
    let released = HdrConfig {
        release_seconds: 0.001,
        ..WINDOW
    };
    assert_eq!(render(Some(released)), render(None));
}

#[test]
fn hdr_clearing_a_window_lets_go_within_one_hop() {
    let mut mix = Mix::new();
    mix.audio
        .set_bus_hdr(
            MASTER,
            Some(HdrConfig {
                release_seconds: 100.0,
                ..WINDOW
            }),
        )
        .unwrap();
    mix.tone(1_000.0, 1.0, MASTER);
    mix.render(256, 64);
    assert_eq!(mix.reduction(MASTER), FULL_SCALE_REDUCTION_DB);
    mix.audio.set_bus_hdr(MASTER, None).unwrap();
    let output = mix.render(64, 64);
    assert_eq!(mix.reduction(MASTER), 0.0);
    // The step down is spread across the hop, not taken in one sample.
    let largest_step = output
        .as_chunks::<2>()
        .0
        .iter()
        .map(|frame| frame[0])
        .collect::<Vec<_>>()
        .windows(2)
        .map(|pair| (pair[1] - pair[0]).abs())
        .fold(0.0, f32::max);
    assert!(largest_step < 0.5);
    // The ramp ends with this chunk, and the next one finds nothing to do.
    assert!(mix.mixer.graph.hdr.active());
    mix.render(64, 64);
    assert!(!mix.mixer.graph.hdr.active());
}

#[test]
fn hdr_paused_bus_holds_its_window() {
    let mut mix = Mix::new();
    mix.audio
        .set_bus_hdr(
            MUSIC,
            Some(HdrConfig {
                release_seconds: 0.001,
                ..WINDOW
            }),
        )
        .unwrap();
    mix.tone(1_000.0, 1.0, MUSIC);
    mix.render(256, 64);
    assert_eq!(mix.reduction(MUSIC), FULL_SCALE_REDUCTION_DB);
    let music = mix.mixer.graph.layout.index(MUSIC).unwrap();
    mix.mixer.graph.buses[music].paused = true;
    mix.render(1_024, 64);
    assert_eq!(mix.reduction(MUSIC), FULL_SCALE_REDUCTION_DB);
    mix.mixer.graph.buses[music].paused = false;
    mix.render(1_024, 64);
    assert_eq!(mix.reduction(MUSIC), FULL_SCALE_REDUCTION_DB);
}

#[test]
fn hdr_window_reaches_every_route_of_the_voice() {
    for tap in [SendTap::PreFader, SendTap::PostFader] {
        let render = |window: Option<HdrConfig>| {
            let mut mix = Mix::configured(AudioConfig {
                sends: vec![SendConfig {
                    source: "Music".into(),
                    target: "SFX".into(),
                    level: 1.0,
                    tap,
                }],
                ..Default::default()
            });
            mix.audio.set_bus_hdr(MUSIC, window).unwrap();
            mix.tone(1_000.0, 1.0, MUSIC);
            mix.render(1_024, 64)
        };
        let dry = render(None);
        let windowed = render(Some(WINDOW));
        let settled: Vec<_> = dry[64..]
            .iter()
            .map(|sample| sample * gain(FULL_SCALE_REDUCTION_DB))
            .collect();
        assert_close(&windowed[64..], &settled, 1e-5);
    }
}

#[test]
fn hdr_graph_reset_clears_every_window() {
    let mut mix = Mix::new();
    mix.audio.set_bus_hdr(MASTER, Some(WINDOW)).unwrap();
    mix.tone(1_000.0, 1.0, MASTER);
    mix.render(256, 64);
    assert_eq!(mix.reduction(MASTER), FULL_SCALE_REDUCTION_DB);
    mix.mixer.graph.reset();
    assert_eq!(mix.reduction(MASTER), 0.0);
    assert_eq!(mix.mixer.graph.hdr.config(0), None);
    assert!(!mix.mixer.graph.hdr.active());
}

#[test]
fn hdr_api_refuses_unknown_buses_and_invalid_windows() {
    let mut mix = Mix::new();
    assert!(matches!(
        mix.audio.set_bus_hdr(BusId(999), Some(WINDOW)),
        Err(AudioError::InvalidBus(_))
    ));
    assert!(
        mix.audio
            .set_bus_hdr(
                MASTER,
                Some(HdrConfig {
                    ratio: 0.5,
                    ..WINDOW
                })
            )
            .is_err()
    );
    assert!(mix.receiver.try_recv().is_err());
}

#[test]
fn hdr_live_edit_carries_the_window_on_the_wire() {
    let edit: crate::live_update::AudioLiveEdit = serde_json::from_value(serde_json::json!({
        "operation": "mix",
        "edit": {
            "operation": "bus_hdr",
            "bus": 1,
            "config": { "threshold_db": -6.0, "ratio": 2.0 },
        },
    }))
    .unwrap();
    let mut mix = Mix::new();
    let mut mixer = AudioMixer::new(mix.audio.mixer_parts(), &AudioConfig::default()).unwrap();
    while mix.receiver.try_recv().is_ok() {}
    let result = edit.apply(&mut crate::live_update::AudioLiveContext {
        audio: &mut mix.audio,
        mixer: &mut mixer,
        events: None,
        beat: None,
        input: None,
        processors: None,
        capture: None,
    });
    assert!(matches!(
        result,
        Ok(crate::live_update::AudioLiveEditResult::Accepted)
    ));
    let Ok(AudioCommand::Mix(acacia_audio_mixer::command::MixCommand::SetBusHdr { bus, config })) =
        mix.receiver.try_recv()
    else {
        panic!("the edit did not reach the mixer");
    };
    assert_eq!(bus, MUSIC);
    assert_eq!(
        config,
        Some(HdrConfig {
            threshold_db: -6.0,
            ratio: 2.0,
            ..HdrConfig::default()
        })
    );
}
