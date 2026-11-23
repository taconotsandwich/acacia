use acacia_audio_core::{channels::Speaker, channels::SpeakerLayout, clip::AudioClip};
use acacia_audio_mixer::{schema::output::AmbisonicOrder, state::options::PlayOptions};
use crossbeam_channel::Receiver;

use super::*;
use acacia_audio_mixer::mixer::state::MixerEngine;
use acacia_audio_mixer::{
    channels::soundfield::AmbisonicOptions, command::AudioCommand, config::AudioConfig,
};
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

#[path = "cap.rs"]
mod cap;

struct Harness {
    audio: AudioState,
    mixer: MixerEngine,
    commands: Receiver<AudioCommand>,
    channels: usize,
}

impl Harness {
    fn new(layout: SpeakerLayout) -> Self {
        let channels = layout.channels();
        let config = AudioConfig {
            buffer_size: 128,
            mix_layout: Some(layout),
            physical_voices: 2,
            virtual_voices: 4,
            ambisonic_order: AmbisonicOrder(5),
            ..Default::default()
        };
        let (sender, commands) = crossbeam_channel::bounded(16);
        let audio = AudioState::new(sender, &config);
        let mut mixer = MixerEngine::new_from_config(&config);
        mixer.clock = audio.clock_handle();
        Self {
            audio,
            mixer,
            commands,
            channels,
        }
    }

    /// Render `frames` in blocks of `block`, allocating nothing.
    fn render(&mut self, frames: usize, block: usize) -> Vec<f32> {
        let mut output = vec![0.0; frames * self.channels];
        for chunk in output.chunks_mut(block * self.channels) {
            let operations = measure_memory_operations(|| {
                for command in self.commands.try_iter() {
                    self.mixer.apply_command(command).unwrap();
                }
                let frames = chunk.len() / self.channels;
                self.mixer.render(chunk, frames, self.channels, 48_000);
                self.mixer.advance_clock(frames as u64);
            });
            assert_eq!((operations.allocations, operations.deallocations), (0, 0));
        }
        output
    }
}

/// A looping clip of a mono tone encoded at `direction`.
fn encoded_clip(value: AmbisonicOrder, direction: Vec3) -> (AudioClip, Vec<f32>) {
    let frames = 4_800;
    let tone: Vec<f32> = (0..frames)
        .map(|frame| (frame as f32 * 440.0 * std::f32::consts::TAU / 48_000.0).sin() * 0.25)
        .collect();
    let encoder = value.encoding_matrix(direction).unwrap();
    let channels = usize::from(value.channel_count());
    let mut pcm = vec![0.0; frames * channels];
    for (frame, sample) in pcm.chunks_exact_mut(channels).zip(&tone) {
        for (channel, slot) in frame.iter_mut().enumerate() {
            *slot = sample * (encoder).gain(channel, 0).unwrap();
        }
    }
    let clip = AudioClip::buffered(
        pcm.into(),
        48_000,
        value.channel_count(),
        frames as u64,
        frames as f64 / 48_000.0,
    );
    (clip, tone)
}

fn looping() -> PlayOptions {
    PlayOptions {
        looping: true,
        ..Default::default()
    }
}

/// The whole path: a 9 to 36 channel clip through the voice and mix graph, at
/// any block size, ends on the speaker its direction names at the matrix's gain.
#[test]
fn a_higher_order_clip_renders_on_the_speaker_of_its_direction_at_any_block_size() {
    let layout = SpeakerLayout::surround_5_1();
    let speakers = layout.speakers().unwrap();
    let left = speakers
        .iter()
        .position(|speaker| *speaker == Speaker::FrontLeft)
        .unwrap();
    let lfe = speakers
        .iter()
        .position(|speaker| *speaker == Speaker::LowFrequency)
        .unwrap();
    let direction = ambisonic_direction((Speaker::FrontLeft).position(true)).unwrap();
    for value in HIGHER_ORDERS {
        let (clip, tone) = encoded_clip(AmbisonicOrder(value), direction);
        let render = |block: usize| {
            let mut harness = Harness::new(layout.clone());
            harness
                .audio
                .play_soundfield(&clip, AmbisonicOrder(value), &looping())
                .unwrap();
            harness.render(2_048, block)
        };
        let output = render(64);
        assert_eq!(output, render(37), "order {value}");

        let gains = decoded_gains(AmbisonicOrder(value), &layout, direction);
        for (frame, (samples, tone)) in output
            .chunks_exact(layout.channels())
            .zip(&tone)
            .enumerate()
        {
            for (channel, sample) in samples.iter().enumerate() {
                let expected = tone * gains[channel];
                assert!(
                    (sample - expected).abs() < 1e-3,
                    "order {value} frame {frame} channel {channel}: {sample} != {expected}"
                );
            }
            assert_eq!(samples[lfe], 0.0);
        }
        let energy: Vec<f32> = (0..layout.channels())
            .map(|channel| {
                output
                    .iter()
                    .skip(channel)
                    .step_by(layout.channels())
                    .map(|sample| sample * sample)
                    .sum()
            })
            .collect();
        assert_eq!(loudest(&energy), left, "order {value}: {energy:?}");
    }
}

fn decoded_gains(value: AmbisonicOrder, layout: &SpeakerLayout, direction: Vec3) -> Vec<f32> {
    let encoded = value.encoding_matrix(direction).unwrap();
    let decoder = value.decoding_matrix(layout).unwrap();
    (0..decoder.output_channels())
        .map(|row| {
            (0..decoder.input_channels())
                .map(|column| {
                    (decoder).gain(row, column).unwrap() * (encoded).gain(column, 0).unwrap()
                })
                .sum()
        })
        .collect()
}

/// A first-order soundfield voice sounds like the native first-order voice, on
/// the layouts where they share a decoder.
#[test]
fn a_first_order_soundfield_renders_like_native_ambisonic_playback() {
    for layout in [SpeakerLayout::stereo(), SpeakerLayout::surround_5_1()] {
        let (clip, _) = encoded_clip(AmbisonicOrder(1), Vec3::new(0.4, 0.8, 0.1));
        let mut native = Harness::new(layout.clone());
        native
            .audio
            .play(
                &clip,
                &PlayOptions {
                    ambisonic: Some(AmbisonicOptions::default()),
                    ..looping()
                },
            )
            .unwrap();
        let mut field = Harness::new(layout.clone());
        field
            .audio
            .play_soundfield(&clip, AmbisonicOrder(1), &looping())
            .unwrap();
        let native = native.render(1_024, 64);
        let field = field.render(1_024, 64);
        assert!(native.iter().any(|sample| sample.abs() > 0.01));
        for (index, (native, field)) in native.iter().zip(&field).enumerate() {
            assert!(
                (native - field).abs() < 1e-5,
                "sample {index}: {native} != {field}"
            );
        }
    }
}

#[test]
fn rotating_a_playing_soundfield_moves_its_output() {
    let layout = SpeakerLayout::surround_7_1();
    let side = layout
        .speakers()
        .unwrap()
        .iter()
        .position(|speaker| *speaker == Speaker::SideLeft)
        .unwrap();
    let (clip, _) = encoded_clip(AmbisonicOrder(3), Vec3::X);
    let mut harness = Harness::new(layout.clone());
    let voice = harness
        .audio
        .play_soundfield(&clip, AmbisonicOrder(3), &looping())
        .unwrap();
    harness.render(512, 64);
    harness
        .audio
        .rotate_soundfield(
            voice,
            AmbisonicOrder(3),
            Quat::from_rotation_z(std::f32::consts::FRAC_PI_2),
        )
        .unwrap();
    let output = harness.render(512, 64);
    let energy: Vec<f32> = (0..layout.channels())
        .map(|channel| {
            output
                .iter()
                .skip(channel)
                .step_by(layout.channels())
                .map(|sample| sample * sample)
                .sum()
        })
        .collect();
    assert_eq!(loudest(&energy), side, "{energy:?}");
}

#[test]
fn soundfield_playback_refuses_what_it_cannot_decode() {
    let mut harness = Harness::new(SpeakerLayout::stereo());
    let (clip, _) = encoded_clip(AmbisonicOrder(3), Vec3::X);
    assert!(
        harness
            .audio
            .play_soundfield(&clip, AmbisonicOrder(2), &looping())
            .is_err()
    );
    assert!(
        harness
            .audio
            .play_soundfield(&clip, AmbisonicOrder(6), &looping())
            .is_err()
    );
    let matrix = AmbisonicOrder(3)
        .decoding_matrix(&SpeakerLayout::stereo())
        .unwrap();
    assert!(
        harness
            .audio
            .play_soundfield(
                &clip,
                AmbisonicOrder(3),
                &PlayOptions {
                    mix_matrix: Some(matrix),
                    ..looping()
                }
            )
            .is_err()
    );
    assert!(
        harness
            .audio
            .play_soundfield(
                &clip,
                AmbisonicOrder(3),
                &PlayOptions {
                    ambisonic: Some(AmbisonicOptions::default()),
                    ..looping()
                }
            )
            .is_err()
    );
    assert!(
        harness
            .audio
            .play_soundfield(
                &clip,
                AmbisonicOrder(3),
                &PlayOptions {
                    spatializer: Some("panning".into()),
                    ..looping()
                }
            )
            .is_err()
    );
    harness
        .audio
        .play_soundfield(&clip, AmbisonicOrder(3), &looping())
        .unwrap();
}
