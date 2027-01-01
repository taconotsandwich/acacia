use crate::{Audio, AudioMixer, AudioState};
use acacia_audio_core::RenderLimits;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_core::{AudioBusId, AudioClip, AudioSpeaker, AudioSpeakerLayout};
use acacia_audio_effects::effects::{AudioEffectConfig, AudioEffectProcessor};
use acacia_audio_mixer::command::AudioCommand;
use acacia_audio_mixer::config::AudioMixerSettings;
use acacia_audio_mixer::effects::chain::impulse_response::prepare_impulse_clip;
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;
use acacia_core::AssetId;
use acacia_loader::Handle;
use std::sync::Arc;

fn convolution() -> AudioEffectConfig {
    AudioEffectConfig::ConvolutionReverb {
        ir: "room".into(),
        mix: 1.0,
        gain_db: 0.0,
    }
}

fn impulse(layout: &AudioSpeakerLayout) -> AudioClip {
    let channels = layout.channels();
    let samples: Vec<_> = (0..2)
        .flat_map(|_| {
            (0..channels).map(|index| {
                layout
                    .speakers()
                    .map_or(index + 1, |speakers| speakers[index] as usize + 1) as f32
                    * 0.01
            })
        })
        .collect();
    AudioClip::buffered(samples.into(), 24_000, channels as u16, 2, 2.0 / 24_000.0)
        .with_speaker_layout(layout.clone())
        .unwrap()
        .into()
}

fn verify(effect: &mut dyn AudioEffectProcessor, layout: &AudioSpeakerLayout) {
    let channels = layout.channels();
    let mut samples = vec![0.0; 8 * channels];
    samples[..channels].fill(1.0);
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        for chunk in samples.chunks_mut(3 * channels) {
            effect.process(chunk, chunk.len() / channels, channels, 48_000, None);
        }
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    for (frame, samples) in samples.chunks_exact(channels).enumerate() {
        for (channel, actual) in samples.iter().enumerate() {
            let expected = if frame < 4 {
                layout
                    .speakers()
                    .map_or(channel + 1, |speakers| speakers[channel] as usize + 1) as f32
                    * 0.01
            } else {
                0.0
            };
            assert!(
                (actual - expected).abs() < 1e-5,
                "{frame}/{channel}: {actual} != {expected}"
            );
        }
    }
}

#[test]
fn impulse_preparation_resamples_and_reorders_named_channels() {
    for source in [
        AudioSpeakerLayout::stereo(),
        AudioSpeakerLayout::surround_7_1_4(),
        AudioSpeakerLayout::discrete(64).unwrap(),
    ] {
        let destination = source.speakers().map_or_else(
            || source.clone(),
            |speakers| AudioSpeakerLayout::new(speakers.iter().rev().copied().collect()).unwrap(),
        );
        let mut effect = prepare_impulse_clip(
            &convolution(),
            &impulse(&source),
            RenderLimits::new(8, destination.channels()),
            48_000,
            &destination,
            &acacia_audio_core::AudioMemory::default(),
        )
        .unwrap();
        verify(effect.processor.as_mut(), &destination);
    }
    let stereo = impulse(&AudioSpeakerLayout::stereo());
    let limits = RenderLimits::new(8, 2);
    for layout in [
        AudioSpeakerLayout::mono(),
        AudioSpeakerLayout::new(vec![AudioSpeaker::FrontCenter, AudioSpeaker::LowFrequency]).unwrap(),
    ] {
        assert!(
            prepare_impulse_clip(
                &convolution(),
                &stereo,
                limits,
                48_000,
                &layout,
                &acacia_audio_core::AudioMemory::default()
            )
            .is_err()
        );
    }
}

#[test]
fn bus_and_voice_impulses_use_the_installed_layout_for_direct_and_asset_loading() {
    let source = AudioSpeakerLayout::surround_7_1_4();
    let layout = AudioSpeakerLayout::new(source.speakers().unwrap().iter().rev().copied().collect()).unwrap();
    for bus in [false, true] {
        for asset in [false, true] {
            let config = AudioMixerSettings {
                mix_layout: Some(layout.clone()),
                buffer_size: 8,
                ..Default::default()
            };
            let (sender, receiver) = crossbeam_channel::bounded(8);
            let mut audio = AudioState::new(sender, &config);
            let mut mixer = AudioMixer::new(audio.mixer_parts(), &config).unwrap();
            let voice = audio
                .play(
                    &AudioClip::buffered(Arc::from([1.0]), 48_000, 1, 1, 1.0 / 48_000.0),
                    &acacia_audio_mixer::state::options::AudioPlayOptions::default(),
                )
                .unwrap();
            let effect = if bus {
                mixer.add_effect(AudioBusId::MASTER, &convolution())
            } else {
                audio.add_effect(voice, &convolution())
            }
            .unwrap();
            while receiver.try_recv().is_ok() {}
            let clip = impulse(&source);
            if asset {
                let handle = Handle::new(AssetId::new());
                acacia_loader::engine::handle_set_loading(&handle);
                acacia_loader::engine::handle_set_loaded(&handle, clip);
                if bus {
                    mixer.update_impulse_responses(|_| Ok(handle.clone()));
                } else {
                    audio.update_impulse_responses(|_| Ok(handle.clone()));
                }
            } else if bus {
                mixer.set_impulse_response(effect, &clip).unwrap();
            } else {
                audio.set_impulse_response(effect, &clip).unwrap();
            }
            let command = receiver.recv().unwrap();
            let mut effect = match command {
                AudioCommand::SetBusEffect {
                    effect: Some(effect), ..
                }
                | AudioCommand::SetVoiceEffect {
                    effect: Some(effect), ..
                } => effect,
                _ => panic!("prepared convolution command"),
            };
            verify(&mut *effect.processor, &layout);
        }
    }
}

#[test]
fn the_impulse_system_resolves_bus_and_voice_references_through_the_asset_server() {
    use acacia_audio_mixer_control::control::AudioEffectLoadState;
    let config = AudioMixerSettings {
        mix_layout: Some(AudioSpeakerLayout::stereo()),
        ..Default::default()
    };
    let (sender, _receiver) = crossbeam_channel::bounded(64);
    let mut audio = AudioState::new(sender, &config);
    let mut mixer = AudioMixer::new(audio.mixer_parts(), &config).unwrap();
    let voice = audio
        .play(
            &AudioClip::buffered(Arc::from([1.0]), 48_000, 1, 1, 1.0 / 48_000.0),
            &acacia_audio_mixer::state::options::AudioPlayOptions::default(),
        )
        .unwrap();
    let missing = AudioEffectConfig::ConvolutionReverb {
        ir: "missing-room".into(),
        mix: 1.0,
        gain_db: 0.0,
    };
    let bus_effect = mixer.add_effect(AudioBusId::MASTER, &missing).unwrap();
    let voice_effect = audio.add_effect(voice, &missing).unwrap();
    let mut world = acacia_ecs::World::new();
    world.insert_resource(mixer);
    world.insert_resource(audio.into_audio());
    world.insert_resource(acacia_loader::AssetServer::new());
    let mut schedule = acacia_ecs::Schedule::new();
    schedule.add_system(acacia_ecs::Phase::Update, crate::mixer::audio_impulse_response_update);

    schedule.run_once(&mut world);

    let failed = |state: &AudioEffectLoadState| match state {
        AudioEffectLoadState::Failed(reason) => reason.contains("missing-room"),
        _ => false,
    };
    let mixer = world.resource::<AudioMixer>();
    let bus_state = &mixer.effect(bus_effect).unwrap().load_state;
    assert!(failed(bus_state), "{bus_state:?}");
    let audio_audio = world.resource::<Audio>();
    let audio = AudioState::of(&audio_audio);
    let voice_state = &audio.effect(voice_effect).unwrap().load_state;
    assert!(failed(voice_state), "{voice_state:?}");
}
