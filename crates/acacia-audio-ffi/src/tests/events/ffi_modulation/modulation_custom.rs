use super::*;
use crate::device::effects::parameters::param;
use crate::events::modulator_control::acacia_audio_bus_set_modulator;
use acacia_audio_clock::AudioEffectInternal as _;
use acacia_audio_core::AudioBusId;
use acacia_audio_device::AudioMixer;
use acacia_audio_effects::effects::AudioEffectKind;
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;

use acacia_audio_mixer_control::test_effect as fixture;

#[test]
fn custom_modulation_ffi_validates_live_descriptors_and_roundtrips_bus_owner() {
    let (mut world, receiver) = super::super::support::mixer_world();
    enter_world(&mut world, |scope| {
        let effect = scope
            .with_mut(|world| {
                world
                    .resource_mut::<AudioMixer>()
                    .add_custom_effect(AudioBusId::MASTER, |_, _, _| Box::new(fixture::TypedEffect::new()))
            })
            .unwrap();
        receiver.try_iter().for_each(drop);
        let set = |definition: &FfiAudioModulator, before: FfiAudioModulatorHandle| {
            kept(before, |out| {
                acacia_audio_bus_set_modulator(0, 0, Some(definition), out)
            })
        };
        let mut definition = FfiAudioModulator {
            kind: 3,
            target: 3,
            target_slot: effect.slot() as u8,
            target_parameter: param(AudioEffectKind::Custom, 0),
            amount: 0.5,
            combination: 1,
            min: 1.0,
            max: 1.0,
            ..modulator(0)
        };
        let (status, handle) = set(&definition, no_handle());
        assert_eq!(status, StatusCode::Ok);
        receiver.recv().unwrap();
        for parameter in [1, 2, 3, 4, 63, 64] {
            definition.target_parameter = param(AudioEffectKind::Custom, parameter);
            let (status, current) = set(&definition, handle);
            assert_eq!(status, StatusCode::InvalidArgument);
            assert_eq!(current.id, handle.id);
            assert!(receiver.is_empty());
        }
        let out = super::definition(handle);
        assert_eq!(
            out.map(|out| (out.target_parameter, out.amount)),
            Ok((param(AudioEffectKind::Custom, 0), 0.5))
        );
        scope
            .with_mut(|world| world.resource_mut::<AudioMixer>().remove_effect(effect))
            .unwrap();
        receiver.recv().unwrap();
        assert_eq!(super::definition(handle).map(|_| ()), Err(StatusCode::InvalidArgument));
        definition.target_parameter = param(AudioEffectKind::Custom, 0);
        assert_eq!(set(&definition, handle).0, StatusCode::InvalidArgument);
        assert!(receiver.is_empty());
    })
    .expect("no world is bound");
}
