use acacia_audio::{
    Audio, AudioBusId, AudioClip, AudioCommand, AudioEffectConfig, AudioMixer, AudioMixerSettings, AudioPlayOptions,
    AudioSpeakerLayout, engine::AudioState,
};
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_ffi::conversions::IntoFfi;
use acacia_audio_ffi::{acacia_audio_effect_get_load_state, acacia_audio_effect_set_impulse_response};
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;
use acacia_core::AssetId;
use acacia_loader::handle::{Handle, UntypedHandle};
use acacia_scripting_core::{
    StatusCode,
    assets::{alloc_asset_handle, release_asset_handle},
    ffi::world_ptr::enter_world,
};

#[test]
fn wide_impulses_cross_the_abi_and_outlive_the_clip_handle() {
    for source in [
        AudioSpeakerLayout::surround_7_1_4(),
        AudioSpeakerLayout::discrete(64).unwrap(),
    ] {
        let layout = source.speakers().map_or_else(
            || source.clone(),
            |speakers| AudioSpeakerLayout::new(speakers.iter().rev().copied().collect()).unwrap(),
        );
        let channels = layout.channels();
        for bus in [false, true] {
            let config = AudioMixerSettings {
                mix_layout: Some(layout.clone()),
                buffer_size: 8,
                ..Default::default()
            };
            let (mut world, receiver) = super::support::audio_world_with_config(config);
            let samples: Vec<_> = (0..channels).map(|channel| (channel + 1) as f32 * 0.01).collect();
            let clip: AudioClip =
                AudioClip::buffered(samples.clone().into(), 48_000, channels as u16, 1, 1.0 / 48_000.0)
                    .with_speaker_layout(source.clone())
                    .unwrap()
                    .into();
            let voice = AudioState::of_mut(&mut world.resource_mut::<Audio>())
                .play(&clip, &AudioPlayOptions::default())
                .unwrap();
            let config = AudioEffectConfig::ConvolutionReverb {
                ir: String::new(),
                mix: 1.0,
                gain_db: 0.0,
            };
            let handle = if bus {
                world
                    .resource_mut::<AudioMixer>()
                    .add_effect(AudioBusId::MASTER, &config)
            } else {
                AudioState::of_mut(&mut world.resource_mut::<Audio>()).add_effect(voice, &config)
            }
            .unwrap();
            while receiver.try_recv().is_ok() {}
            let asset = Handle::new(AssetId::new());
            acacia_loader::engine::handle_set_loading(&asset);
            assert!(acacia_loader::engine::handle_set_loaded(&asset, clip));
            let asset = alloc_asset_handle(UntypedHandle::from_typed(&asset));
            enter_world(&mut world, |_| {
                assert_eq!(
                    acacia_audio_effect_set_impulse_response(handle.into_ffi(), asset),
                    StatusCode::Ok
                );
                assert_eq!(acacia_audio_effect_get_load_state(handle.into_ffi()), 0);
                release_asset_handle(asset).unwrap();
                assert_eq!(
                    acacia_audio_effect_set_impulse_response(handle.into_ffi(), asset),
                    StatusCode::InvalidArgument
                );
                assert_eq!(acacia_audio_effect_get_load_state(handle.into_ffi()), 0);
            })
            .expect("no world is bound");
            let mut effect = match receiver.recv().unwrap() {
                AudioCommand::SetBusEffect {
                    effect: Some(effect), ..
                }
                | AudioCommand::SetVoiceEffect {
                    effect: Some(effect), ..
                } => effect.into_effect(),
                _ => panic!("prepared convolution command"),
            };
            assert!(receiver.is_empty());
            let mut signal = vec![0.0; channels * 3];
            signal[..channels].fill(1.0);
            effect.process(&mut signal, 3, channels, 48_000, None);
            for (channel, actual) in signal[..channels].iter().enumerate() {
                let source_channel = source.speakers().map_or(channel, |_| channels - channel - 1);
                assert!((actual - samples[source_channel]).abs() < 1e-5);
            }
            assert!(signal[channels..].iter().all(|sample| sample.abs() < 1e-5));
        }
    }
}
