use super::*;
use crate::ffi::modulator_control::acacia_audio_bus_get_modulator;
use crate::ffi::modulator_control::acacia_audio_bus_set_modulator;
use acacia_audio_core::clip::AudioClip;
use acacia_audio_device::AudioState;
use acacia_audio_device::ffi::effects::acacia_audio_bus_add_effect;
use acacia_audio_device::ffi::effects::acacia_audio_effect_remove;
use acacia_audio_device::ffi::effects::voice::acacia_audio_voice_add_effect;
use acacia_audio_effects::dsp::DspEffectKind;
use acacia_audio_mixer::state::options::PlayOptions;
use acacia_scripting_core::FfiAudioEffectHandle;

#[test]
fn effect_modulation_lifetime_ffi_rejects_handles_after_effect_slot_reuse() {
    let (mut world, receiver) = super::super::support::mixer_world();
    let clip = AudioClip::buffered(Arc::from([1.0; 4]), 48_000, 1, 4, 4.0 / 48_000.0);
    let voice = world
        .resource_mut::<AudioState>()
        .play(&clip, &PlayOptions::default())
        .unwrap();
    enter_world(&mut world, |_| {
        for bus in [false, true] {
            let blank = FfiAudioEffectHandle {
                generation: 0,
                target_id: 0,
                slot: 0,
                target_kind: 0,
            };
            let add = || {
                kept(blank, |out| {
                    if bus {
                        acacia_audio_bus_add_effect(0, DspEffectKind::Gain as u8, out)
                    } else {
                        acacia_audio_voice_add_effect(voice.0, DspEffectKind::Gain as u8, out)
                    }
                })
            };
            let get = || {
                kept(no_handle(), |out| {
                    if bus {
                        acacia_audio_bus_get_modulator(0, 0, out)
                    } else {
                        acacia_audio_voice_get_modulator(voice.0, 0, out)
                    }
                })
            };
            let (status, effect) = add();
            assert_eq!(status, StatusCode::Ok);
            let definition = FfiAudioModulator {
                kind: 3,
                target: 3,
                target_slot: effect.slot as u8,
                target_effect: DspEffectKind::Gain as u8,
                amount: 6.0,
                combination: 1,
                min: 1.0,
                max: 1.0,
                ..modulator(0)
            };
            let (status, handle) = kept(no_handle(), |out| {
                if bus {
                    acacia_audio_bus_set_modulator(0, 0, Some(&definition), out)
                } else {
                    acacia_audio_voice_set_modulator(voice.0, 0, Some(&definition), out)
                }
            });
            assert_eq!(status, StatusCode::Ok);
            assert_eq!(acacia_audio_effect_remove(effect), StatusCode::Ok);
            assert_eq!(add().0, StatusCode::Ok);
            let (status, current) = get();
            assert_eq!(status, StatusCode::Ok);
            assert_eq!(current.id, 0);
            let (status, out) = kept(modulator(255), |out| {
                acacia_audio_modulator_get(Some(&handle), out)
            });
            assert_eq!(status, StatusCode::InvalidArgument);
            assert_eq!(out.kind, 255);
            assert_eq!(
                acacia_audio_modulator_remove(Some(&handle)),
                StatusCode::InvalidArgument
            );
            assert_eq!(
                acacia_audio_modulator_restart(Some(&handle)),
                StatusCode::InvalidArgument
            );
            assert_eq!(
                acacia_audio_modulator_release(Some(&handle)),
                StatusCode::InvalidArgument
            );
            receiver.try_iter().for_each(drop);
        }
    })
    .expect("no world is bound");
}
