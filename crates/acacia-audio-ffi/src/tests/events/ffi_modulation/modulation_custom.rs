use super::*;
use crate::events::modulator_control::acacia_audio_bus_set_modulator;
use acacia_audio_core::BusId;
use acacia_audio_core::clip::AudioClip;
use acacia_audio_device::AudioMixer;
use acacia_audio_device::AudioState;
use acacia_audio_effects::dsp::DspEffectKind;
use acacia_audio_mixer::state::options::PlayOptions;

use acacia_audio_mixer_control::test_effect as fixture;

#[test]
fn custom_modulation_ffi_validates_live_descriptors_and_roundtrips_both_owners() {
    let (mut world, receiver) = super::super::support::mixer_world();
    let clip = AudioClip::buffered(Arc::from([1.0; 4]), 48_000, 1, 4, 4.0 / 48_000.0);
    let voice = world
        .resource_mut::<AudioState>()
        .play(&clip, &PlayOptions::default())
        .unwrap();
    enter_world(&mut world, |scope| {
        for bus in [false, true] {
            let effect = scope
                .with_mut(|world| {
                    if bus {
                        world
                            .resource_mut::<AudioMixer>()
                            .add_custom_effect(BusId(0), |_, _, _| {
                                Box::new(fixture::TypedEffect::new())
                            })
                    } else {
                        world
                            .resource_mut::<AudioState>()
                            .add_custom_effect(voice, |_, _, _| {
                                Box::new(fixture::TypedEffect::new())
                            })
                    }
                })
                .unwrap();
            receiver.try_iter().for_each(drop);
            let set = |definition: &FfiAudioModulator, before: FfiAudioModulatorHandle| {
                kept(before, |out| {
                    if bus {
                        acacia_audio_bus_set_modulator(0, 0, Some(definition), out)
                    } else {
                        acacia_audio_voice_set_modulator(voice.0, 0, Some(definition), out)
                    }
                })
            };
            let mut definition = FfiAudioModulator {
                kind: 3,
                target: 3,
                target_slot: effect.slot as u8,
                target_effect: DspEffectKind::Custom as u8,
                target_parameter: 0,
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
                definition.target_parameter = parameter;
                let (status, current) = set(&definition, handle);
                assert_eq!(status, StatusCode::InvalidArgument);
                assert_eq!(current.id, handle.id);
                assert!(receiver.is_empty());
            }
            let out = super::definition(handle);
            assert_eq!(
                out.map(|out| (out.target_effect, out.target_parameter, out.amount)),
                Ok((DspEffectKind::Custom as u8, 0, 0.5))
            );
            scope
                .with_mut(|world| {
                    if bus {
                        world.resource_mut::<AudioMixer>().remove_effect(effect)
                    } else {
                        world.resource_mut::<AudioState>().remove_effect(effect)
                    }
                })
                .unwrap();
            receiver.recv().unwrap();
            assert_eq!(
                super::definition(handle).map(|_| ()),
                Err(StatusCode::InvalidArgument)
            );
            definition.target_parameter = 0;
            assert_eq!(set(&definition, handle).0, StatusCode::InvalidArgument);
            assert!(receiver.is_empty());
        }
    })
    .expect("no world is bound");
}
