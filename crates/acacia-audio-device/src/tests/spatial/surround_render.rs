use acacia_audio_core::channels::SpeakerInternal;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_core::{AudioVoiceId, channels::AudioSpeaker, channels::AudioSpeakerLayout, clip::AudioClip};
use acacia_core::engine::ToScript;

use crate::AudioState;
use acacia_audio_spatial::SpatialParams;

#[cfg(test)]
use acacia_audio_mixer::mixer::state::MixerEngine;
use acacia_audio_mixer::{command::AudioCommand, config::AudioMixerSettings, state::options::AudioPlayOptions};
use acacia_audio_spatial::{
    spatial::hrtf::BuiltInSpatializer, spatial::listeners::AudioListener, spatial::listeners::AudioListenerBlend,
    spatial::listeners::AudioListenerSelection,
};
use acacia_benchmark_support::counting_alloc::measure_memory_operations;
use glam::Vec3;

struct Harness {
    engine: MixerEngine,
    sender: crossbeam_channel::Sender<AudioCommand>,
    receiver: crossbeam_channel::Receiver<AudioCommand>,
    channels: usize,
    voice: AudioVoiceId,
}

impl Harness {
    fn new(layout: &AudioSpeakerLayout, kind: BuiltInSpatializer, named: bool, samples: Vec<f32>) -> Self {
        let config = AudioMixerSettings {
            mix_layout: Some(layout.clone()),
            buffer_size: 16,
            physical_voices: 1,
            virtual_voices: 1,
            spatializer: kind.into(),
            ..Default::default()
        };
        let (sender, receiver) = crossbeam_channel::bounded(16);
        let mut audio = AudioState::new(sender.clone(), &config);
        let frames = samples.len();
        let clip = AudioClip::buffered(samples.into(), 48_000, 1, frames as u64, frames as f64 / 48_000.0);
        let voice = audio
            .play(
                &clip,
                &AudioPlayOptions {
                    spatializer: named.then_some(acacia_audio_spatial::AudioSpatializer::PANNING),
                    ..Default::default()
                },
            )
            .unwrap();
        let mut engine = MixerEngine::new_from_config(&config);
        engine.clock = audio.clock_handle();
        Self {
            engine,
            sender,
            receiver,
            channels: layout.channels(),
            voice,
        }
    }

    fn point(&self, direction: Vec3) {
        self.sender
            .send(AudioCommand::SetVoiceSpatial {
                voice_id: self.voice,
                spatial: SpatialParams {
                    position: Vec3::new(-direction.x, direction.y, direction.z),
                    ..Default::default()
                },
            })
            .unwrap();
    }

    fn pan(&self, pan: f32) {
        self.sender
            .send(AudioCommand::UpdateVoice {
                source_rotation: None,
                voice_id: self.voice,
                listeners: Default::default(),
                volume: 1.0,
                playback_rate: 1.0,
                pan,
                spatial: None,
            })
            .unwrap();
    }

    fn render(&mut self, frames: usize) -> Vec<f32> {
        let mut output = vec![0.0; frames * self.channels];
        let operations = measure_memory_operations(|| {
            while let Ok(command) = self.receiver.try_recv() {
                self.engine.apply_command(command).unwrap();
            }
            self.engine.render(&mut output, frames, self.channels, 48_000);
            self.engine.advance_clock(frames as u64);
        });
        assert_eq!((operations.allocations, operations.deallocations), (0, 0));
        output
    }
}

#[test]
fn spatial_mono_reaches_front_side_rear_and_height_speakers_in_declared_order() {
    let wide = AudioSpeakerLayout::surround_7_1_4();
    for layout in [
        AudioSpeakerLayout::surround_5_1(),
        wide.clone(),
        AudioSpeakerLayout::new(wide.speakers().unwrap().iter().copied().rev().collect()).unwrap(),
    ] {
        for named in [false, true] {
            let mut h = Harness::new(&layout, BuiltInSpatializer::Panning, named, vec![0.25; 512]);
            let speakers = layout.speakers().unwrap();
            let has_rears = speakers.contains(&AudioSpeaker::BackLeft);
            for (channel, speaker) in speakers.iter().enumerate() {
                let Some(direction) = speaker.position(has_rears) else {
                    continue;
                };
                h.point(direction);
                for frame in h.render(7).chunks_exact(layout.channels()) {
                    for (index, sample) in frame.iter().enumerate() {
                        let expected = if index == channel { 0.25 } else { 0.0 };
                        assert!((sample - expected).abs() < 1e-5, "{speaker:?}: {frame:?}");
                    }
                }
            }
        }
    }
}

#[test]
fn two_dimensional_mono_pan_moves_from_center_to_each_side_without_lfe_or_height_energy() {
    let layout = AudioSpeakerLayout::surround_7_1_4();
    let mut h = Harness::new(&layout, BuiltInSpatializer::Panning, false, vec![0.25; 512]);
    for (pan, expected_channel) in [(0.0, 2), (-1.0, 6), (1.0, 7)] {
        h.pan(pan);
        for frame in h.render(17).chunks_exact(layout.channels()) {
            for (channel, sample) in frame.iter().enumerate() {
                let expected = if channel == expected_channel { 0.25 } else { 0.0 };
                assert!((sample - expected).abs() < 1e-5, "pan={pan}: {frame:?}");
            }
        }
    }
    h.pan(-0.5);
    for frame in h.render(17).chunks_exact(layout.channels()) {
        assert!((frame.iter().map(|sample| sample * sample).sum::<f32>() - 0.0625).abs() < 1e-5);
        assert!(frame[0] > 0.0 && frame[6] > 0.0);
        for channel in [1, 2, 3, 4, 5, 7, 8, 9, 10, 11] {
            assert!(frame[channel].abs() < 1e-5);
        }
    }
}

#[cfg(feature = "hrtf")]
#[test]
fn wider_hrtf_outputs_match_stereo_ears_and_keep_the_complete_tail() {
    let stereo = AudioSpeakerLayout::stereo();
    let wide = AudioSpeakerLayout::surround_7_1_4();
    for layout in [
        AudioSpeakerLayout::new(vec![AudioSpeaker::TopFrontRight, AudioSpeaker::TopFrontLeft]).unwrap(),
        AudioSpeakerLayout::new(vec![AudioSpeaker::BackLeft, AudioSpeaker::BackRight]).unwrap(),
        AudioSpeakerLayout::surround_5_1(),
        wide.clone(),
        AudioSpeakerLayout::new(wide.speakers().unwrap().iter().copied().rev().collect()).unwrap(),
    ] {
        let speakers = layout.speakers().unwrap();
        let left = [
            AudioSpeaker::FrontLeft,
            AudioSpeaker::TopFrontLeft,
            AudioSpeaker::BackLeft,
        ]
        .into_iter()
        .find_map(|role| speakers.iter().position(|speaker| *speaker == role))
        .unwrap();
        let right = [
            AudioSpeaker::FrontRight,
            AudioSpeaker::TopFrontRight,
            AudioSpeaker::BackRight,
        ]
        .into_iter()
        .find_map(|role| speakers.iter().position(|speaker| *speaker == role))
        .unwrap();
        let mut reference = Harness::new(&stereo, BuiltInSpatializer::Hrtf, false, vec![0.5]);
        let mut actual = Harness::new(&layout, BuiltInSpatializer::Hrtf, false, vec![0.5]);
        reference.point(Vec3::X);
        actual.point(Vec3::X);
        let mut energy = 0.0;
        for _ in 0..32 {
            let a = reference.render(16);
            let b = actual.render(16);
            for (stereo, frame) in a.as_chunks::<2>().0.iter().zip(b.chunks_exact(layout.channels())) {
                assert!((stereo[0] - frame[left]).abs() < 1e-6);
                assert!((stereo[1] - frame[right]).abs() < 1e-6);
                for (channel, sample) in frame.iter().enumerate() {
                    if channel != left && channel != right {
                        assert_eq!(*sample, 0.0);
                    }
                }
                energy += stereo[0].abs() + stereo[1].abs();
            }
        }
        assert!(energy > 0.1);
        assert!(reference.engine.active_voices.is_empty());
        assert!(actual.engine.active_voices.is_empty());
    }
}

#[test]
fn weighted_listeners_match_independent_surround_renders() {
    let layout = AudioSpeakerLayout::surround_7_1_4();
    let mut blended = Harness::new(&layout, BuiltInSpatializer::Panning, false, vec![0.25; 512]);
    let mut first = Harness::new(&layout, BuiltInSpatializer::Panning, false, vec![0.25; 512]);
    let mut second = Harness::new(&layout, BuiltInSpatializer::Panning, false, vec![0.25; 512]);
    for (h, mask) in [(&mut blended, 3), (&mut first, 1), (&mut second, 2)] {
        for (index, position, weight) in [(0, Vec3::X, 1.0), (1, Vec3::NEG_X, 3.0)] {
            h.sender
                .send(AudioCommand::SetListener {
                    index,
                    listener: Some(AudioListener {
                        position: position.to_script(),
                        weight,
                        ..Default::default()
                    }),
                })
                .unwrap();
        }
        h.sender
            .send(AudioCommand::SetVoiceListeners {
                voice_id: h.voice,
                selection: AudioListenerSelection {
                    mask,
                    blend: AudioListenerBlend::Weighted,
                },
            })
            .unwrap();
        h.point(Vec3::Z);
    }
    for _ in 0..8 {
        let actual = blended.render(17);
        let a = first.render(17);
        let b = second.render(17);
        assert!(actual.iter().any(|sample| *sample > 0.01));
        for (actual, (a, b)) in actual.into_iter().zip(a.into_iter().zip(b)) {
            assert!((actual - (a * 0.25 + b * 0.75)).abs() < 1e-6);
        }
    }
}
