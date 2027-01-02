use crate::AudioState;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_core::{
    AudioVoiceId, channels::AudioChannelMixMatrix, channels::AudioSpeaker, channels::AudioSpeakerLayout,
    clip::AudioClip,
};
use acacia_audio_spatial::SpatialParams;

#[cfg(test)]
use acacia_audio_mixer::mixer::state::MixerEngine;
use acacia_audio_mixer::{command::AudioCommand, config::AudioMixerSettings, state::options::AudioPlayOptions};
use acacia_audio_spatial::spatial::hrtf::BuiltInSpatializer;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;
use glam::Vec3;

struct Harness {
    audio: AudioState,
    engine: MixerEngine,
    receiver: crossbeam_channel::Receiver<AudioCommand>,
    voice: AudioVoiceId,
}

impl Harness {
    fn new(layout: AudioSpeakerLayout, kind: BuiltInSpatializer, spatial: bool, explicit: bool) -> Self {
        let config = AudioMixerSettings {
            buffer_size: 16,
            physical_voices: 1,
            virtual_voices: 1,
            mix_layout: Some(layout.clone()),
            spatializer: kind.into(),
            ..Default::default()
        };
        let (sender, receiver) = crossbeam_channel::bounded(16);
        let mut audio = AudioState::new(sender.clone(), &config);
        let mut engine = MixerEngine::new_from_config(&config);
        engine.clock = audio.clock_handle();
        let source = AudioClip::buffered(
            (0..128)
                .flat_map(|frame| [if frame == 0 { 0.75 } else { 0.0 }, (frame as f32 * 0.13).sin() * 0.25])
                .collect(),
            48_000,
            2,
            128,
            128.0 / 48_000.0,
        );
        let voice = audio
            .play(
                &source,
                &AudioPlayOptions {
                    mix_matrix: explicit
                        .then(|| AudioChannelMixMatrix::for_layouts(&AudioSpeakerLayout::stereo(), &layout)),
                    ..Default::default()
                },
            )
            .unwrap();
        if spatial {
            sender
                .send(AudioCommand::SetVoiceSpatial {
                    voice_id: voice,
                    spatial: SpatialParams {
                        position: Vec3::new(1.0, 0.0, -1.0),
                        ..Default::default()
                    },
                })
                .unwrap();
        }
        Self {
            audio,
            engine,
            receiver,
            voice,
        }
    }

    fn render(&mut self, frames: usize) -> Vec<f32> {
        let mut output = vec![0.0; frames * 2];
        let memory = measure_memory_operations(|| {
            while let Ok(command) = self.receiver.try_recv() {
                self.engine.apply_command(command).unwrap();
            }
            self.engine.render(&mut output, frames, 2, 48_000);
            self.engine.advance_clock(frames as u64);
        });
        assert_eq!((memory.allocations, memory.deallocations), (0, 0));
        output
    }
}

fn compare_layouts(kind: BuiltInSpatializer, spatial: bool, explicit: bool) {
    let mut canonical = Harness::new(AudioSpeakerLayout::stereo(), kind, spatial, explicit);
    let reversed = AudioSpeakerLayout::new(vec![AudioSpeaker::FrontRight, AudioSpeaker::FrontLeft]).unwrap();
    let mut reordered = Harness::new(reversed, kind, spatial, explicit);
    let mut energy = 0.0;
    for pan in [-1.0, 0.0, 0.5, 1.0] {
        for h in [&mut canonical, &mut reordered] {
            h.audio.set_pan(h.voice, pan).unwrap();
        }
        let a = canonical.render(19);
        let b = reordered.render(19);
        for (a, b) in a.as_chunks::<2>().0.iter().zip(b.as_chunks::<2>().0) {
            assert_eq!(*a, [b[1], b[0]]);
            energy += a[0].abs() + a[1].abs();
        }
    }
    assert!(energy > 0.01);
    for _ in 0..32 {
        let a = canonical.render(16);
        let b = reordered.render(16);
        for (a, b) in a.as_chunks::<2>().0.iter().zip(b.as_chunks::<2>().0) {
            assert_eq!(*a, [b[1], b[0]]);
        }
    }
    assert!(canonical.engine.active_voices.is_empty());
    assert!(reordered.engine.active_voices.is_empty());
}

#[test]
fn pan_and_spatial_panning_follow_speaker_order_with_default_and_explicit_matrices() {
    for spatial in [false, true] {
        for explicit in [false, true] {
            compare_layouts(BuiltInSpatializer::Panning, spatial, explicit);
        }
    }
}

#[cfg(feature = "hrtf")]
#[test]
fn hrtf_ears_and_tails_follow_the_declared_stereo_order() {
    for explicit in [false, true] {
        compare_layouts(BuiltInSpatializer::Hrtf, true, explicit);
    }
}

#[test]
fn two_channels_with_other_roles_are_not_assumed_to_be_front_stereo() {
    let layout = AudioSpeakerLayout::new(vec![AudioSpeaker::FrontCenter, AudioSpeaker::LowFrequency]).unwrap();
    let config = AudioMixerSettings {
        mix_layout: Some(layout.clone()),
        ..Default::default()
    };
    let (sender, receiver) = crossbeam_channel::bounded(8);
    let mut audio = AudioState::new(sender, &config);
    let mut engine = MixerEngine::new_from_config(&config);
    let source = AudioClip::buffered(vec![0.25, 0.5].into(), 48_000, 2, 1, 1.0 / 48_000.0)
        .with_speaker_layout(layout)
        .unwrap();
    audio
        .play(
            &source,
            &AudioPlayOptions {
                pan: 1.0,
                ..Default::default()
            },
        )
        .unwrap();
    while let Ok(command) = receiver.try_recv() {
        engine.apply_command(command).unwrap();
    }
    let mut output = [0.0; 2];
    engine.render(&mut output, 1, 2, 48_000);
    assert_eq!(output, [0.25, 0.5]);
}
