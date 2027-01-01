use super::super::support::param;
use super::*;
use acacia_audio_core::engine::AudioClipInternal;

#[test]
fn event_effect_ffi_validates_ownership_and_updates_the_initial_voice_preset() {
    let (mut world, receiver) = audio_world();
    let events = AudioEvents::new(AudioState::of(&world.resource::<Audio>()), 512, 0x6163_6163_6961).unwrap();
    world.insert_resource(events);
    let asset = asset_with_effects(vec![AudioEffectConfig::Gain { gain_db: -6.0 }.into()]);
    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(
        &handle,
        AudioClip::buffered(std::sync::Arc::from([0.5; 128]), 48_000, 1, 128, 128.0 / 48_000.0),
    );
    let clip = alloc_asset_handle(UntypedHandle::from_typed(&handle));
    let id = enter_world(&mut world, |scope| {
        let id = create(asset);
        assert_eq!(acacia_audio_event_get_effect_count(id), 1);
        assert_eq!(acacia_audio_event_get_effect_kind(id, 0), AudioEffectKind::Gain as i32);
        assert_eq!(
            acacia_audio_event_get_effect_param(id, 0, param(AudioEffectKind::Gain, 0)),
            -6.0
        );
        assert_eq!(
            acacia_audio_event_set_effect_param(id, 0, param(AudioEffectKind::Gain, 0), -12.0),
            StatusCode::Ok
        );
        assert_eq!(acacia_audio_event_set_effect_bypass(id, 0, 1), StatusCode::Ok);
        assert_eq!(acacia_audio_event_get_effect_bypass(id, 0), 1);
        for (slot, index, value) in [(8, 0, 0.0), (0, 1, 0.0), (0, 0, f32::NAN)] {
            assert_eq!(
                acacia_audio_event_set_effect_param(id, slot, param(AudioEffectKind::Gain, index), value),
                StatusCode::InvalidArgument
            );
        }
        assert_eq!(
            acacia_audio_event_set_effect_bypass(id, 0, 2),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_event_get_effect_param(id, 0, param(AudioEffectKind::Gain, 0)),
            -12.0
        );
        assert_eq!(acacia_audio_event_get_effect_kind(id, 8), -1);
        assert!(acacia_audio_event_get_effect_param(id, 0, param(AudioEffectKind::Gain, 1)).is_nan());
        assert_eq!(acacia_audio_event_get_effect_bypass(id, 8), 255);

        assert_eq!(acacia_audio_event_set_programmer_clip(id, clip), StatusCode::Ok);
        assert_eq!(acacia_audio_event_start(id, 0, 1), StatusCode::Ok);
        scope.with_mut(tick);
        let command = receiver.recv().unwrap();
        assert!(matches!(&command, AudioCommand::PlayVoice { .. }));
        {
            let mut engine =
                acacia_audio_mixer::mixer::state::MixerEngine::new_from_config(&AudioMixerSettings::default());
            engine.apply_command(command).unwrap();
            let mut output = [0.0; 8];
            engine.render(&mut output, 4, 2, 48_000);
            assert!(
                output
                    .iter()
                    .all(|sample| (*sample - 0.5 * std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-6)
            );
        }

        assert_eq!(acacia_audio_event_release(id), StatusCode::Ok);
        assert_eq!(acacia_audio_event_get_effect_count(id), -1);
        assert_eq!(acacia_audio_event_get_effect_kind(id, 0), -1);
        assert!(acacia_audio_event_get_effect_param(id, 0, param(AudioEffectKind::Gain, 0)).is_nan());
        assert_eq!(acacia_audio_event_get_effect_bypass(id, 0), 255);
        assert_eq!(
            acacia_audio_event_set_effect_param(id, 0, param(AudioEffectKind::Gain, 0), 0.0),
            StatusCode::InvalidArgument
        );
        id
    })
    .expect("no world is bound");
    assert_eq!(acacia_audio_event_get_effect_count(id), -1);
    release_asset_handle(clip).unwrap();
    release_asset_handle(asset).unwrap();
}
