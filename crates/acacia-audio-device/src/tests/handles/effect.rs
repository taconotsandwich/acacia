use super::*;
use acacia_audio_clock::AudioEffect;
use acacia_audio_effects::effects::params::AudioLowPassParam;
use acacia_audio_effects::effects::{
    AudioEffectConfig, AudioEffectKind, AudioEffectParameterId, AudioEffectParameterShape,
};
use acacia_audio_mixer_control::control::AudioEffectLoadState;

fn typed(rig: &mut Rig) -> AudioEffect {
    rig.ctx(|ctx| {
        ctx.resource_mut::<AudioMixer>()
            .unwrap()
            .add_custom_effect(AudioBusId::MASTER, |_, _, _| Box::new(TypedEffect::new()))
            .unwrap();
        AudioMixer::master_bus().get_effect(ctx, 0).unwrap()
    })
}

/// The parameter at `index` of [`TypedEffect`].
fn at(index: usize) -> AudioEffectParameterId {
    acacia_audio_effects::engine::effect_parameter(AudioEffectKind::Custom, index)
}

fn stale<T: std::fmt::Debug>(result: Result<T, AudioError>) {
    match result {
        Err(AudioError::InvalidParameter { name: "effect", .. }) => {}
        other => panic!("expected the stale effect error, got {other:?}"),
    }
}

#[test]
fn a_script_reads_and_sets_every_parameter_type() {
    let mut rig = Rig::new();
    let effect = typed(&mut rig);
    rig.ctx(|ctx| {
        assert_eq!(effect.bus().unwrap(), AudioMixer::master_bus());
        assert!(effect.voice().is_err());
        assert_eq!(effect.position(ctx).unwrap(), 0);
        assert_eq!(effect.latency_frames(ctx).unwrap(), 0);
        assert_eq!(effect.kind(ctx).unwrap(), AudioEffectKind::Custom);
        assert_eq!(effect.sidechain(ctx).unwrap(), None);
        assert_eq!(effect.load_state(ctx).unwrap(), AudioEffectLoadState::Ready);
        assert_eq!(effect.load_error(ctx).unwrap(), "");
        assert_eq!(effect.parameters(ctx).unwrap(), [at(0), at(1), at(2), at(3)]);
        assert_eq!(effect.find_parameter(ctx, "steps").unwrap(), Some(at(1)));
        assert_eq!(effect.find_parameter(ctx, "speed").unwrap(), None);
        assert_eq!(effect.get_parameter_info(ctx, at(1)).unwrap().name, "steps");
        assert!(matches!(
            effect.get_parameter_info(ctx, at(3)).unwrap().shape,
            AudioEffectParameterShape::Data { max_bytes: 16, .. }
        ));
        effect.set_parameter(ctx, at(0), 2.5).unwrap();
        assert_eq!(effect.get_parameter(ctx, at(0)).unwrap(), 2.5);
        effect.set_integer_parameter(ctx, at(1), 99).unwrap();
        assert_eq!(effect.get_integer_parameter(ctx, at(1)).unwrap(), 4);
        effect.set_boolean_parameter(ctx, at(2), false).unwrap();
        assert!(!effect.get_boolean_parameter(ctx, at(2)).unwrap());
        effect.set_data_parameter(ctx, at(3), &[3, 7]).unwrap();
        assert_eq!(effect.get_data_parameter(ctx, at(3), false).unwrap(), [3, 7]);
        assert_eq!(effect.get_data_parameter(ctx, at(3), true).unwrap(), [1]);
        let mut small = [9];
        assert_eq!(effect.read_data_parameter(ctx, at(3), &mut small, false).unwrap(), 2);
        assert_eq!(small, [9]);
        let mut large = [9; 3];
        assert_eq!(effect.read_data_parameter(ctx, at(3), &mut large, false).unwrap(), 2);
        assert_eq!(large, [3, 7, 9]);
        effect.set_bypass(ctx, true).unwrap();
        assert!(effect.bypass(ctx).unwrap());
    });
}

#[test]
fn a_parameter_of_another_type_or_index_is_refused() {
    let mut rig = Rig::new();
    let effect = typed(&mut rig);
    rig.ctx(|ctx| {
        assert!(effect.get_parameter(ctx, at(1)).is_err());
        assert!(effect.get_integer_parameter(ctx, at(0)).is_err());
        assert!(effect.get_boolean_parameter(ctx, at(0)).is_err());
        assert!(effect.get_data_parameter(ctx, at(0), false).is_err());
        assert!(effect.get_data_parameter(ctx, at(4), false).is_err());
        assert!(effect.get_parameter_info(ctx, at(4)).is_err());
        assert!(effect.set_parameter(ctx, at(1), 1.0).is_err());
    });
}

#[test]
fn a_removed_effect_leaves_a_stale_handle() {
    let mut rig = Rig::new();
    let effect = typed(&mut rig);
    rig.ctx(|ctx| {
        ctx.resource_mut::<AudioMixer>().unwrap().remove_effect(effect).unwrap();
        stale(effect.position(ctx));
        stale(effect.latency_frames(ctx));
        stale(effect.kind(ctx));
        stale(effect.bypass(ctx));
        assert!(effect.set_bypass(ctx, true).is_err());
        assert!(effect.set_parameter(ctx, at(0), 1.0).is_err());
    });
}

#[test]
fn a_voice_effect_reads_through_its_voice() {
    let mut rig = Rig::new();
    let voice = rig.play();
    rig.ctx(|ctx| {
        {
            let mut audio = ctx.resource_mut::<Audio>().unwrap();
            let config = AudioEffectConfig::for_kind(AudioEffectKind::LowPass).unwrap();
            AudioState::of_mut(&mut audio).add_effect(voice.id(), &config).unwrap();
        }
        assert_eq!(voice.effect_count(ctx).unwrap(), 1);
        let effect = voice.get_effect(ctx, 0).unwrap();
        assert_eq!(effect.voice().unwrap(), voice);
        assert!(effect.bus().is_err());
        assert_eq!(effect.kind(ctx).unwrap(), AudioEffectKind::LowPass);
        assert!(effect.set_parameter(ctx, at(0), 500.0).is_err());
        effect.set_parameter(ctx, AudioLowPassParam::Cutoff, 500.0).unwrap();
        assert_eq!(effect.get_parameter(ctx, AudioLowPassParam::Cutoff).unwrap(), 500.0);
        effect.set_bypass(ctx, true).unwrap();
        assert!(effect.bypass(ctx).unwrap());
    });
}
