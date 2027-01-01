use super::*;
use crate::device::effects::acacia_audio_bus_add_effect;
use crate::device::effects::acacia_audio_effect_remove;
use crate::device::effects::parameters::param;
use crate::device::effects::voice::{acacia_audio_voice_add_effect, acacia_audio_voice_get_effect};
use crate::device::preset::acacia_audio_voice_apply_preset;
use crate::events::modulator_control::acacia_audio_bus_get_modulator;
use crate::events::modulator_control::acacia_audio_bus_set_modulator;
use crate::ffi_types::{FfiAudioEffectHandle, FfiAudioEffectPreset, FfiAudioPreset};
use acacia_audio_core::clip::AudioClip;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_device::{Audio, AudioState};
use acacia_audio_effects::effects::AudioEffectKind;
use acacia_audio_mixer::state::options::AudioPlayOptions;

#[test]
fn effect_modulation_lifetime_ffi_rejects_handles_after_effect_slot_reuse() {
    let (mut world, receiver) = super::super::support::mixer_world();
    let clip = AudioClip::buffered(Arc::from([1.0; 4]), 48_000, 1, 4, 4.0 / 48_000.0);
    let voice = AudioState::of_mut(&mut world.resource_mut::<Audio>())
        .play(&clip, &AudioPlayOptions::default())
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
                        acacia_audio_bus_add_effect(0, AudioEffectKind::Gain as u8, out)
                    } else {
                        acacia_audio_voice_add_effect(voice.raw(), AudioEffectKind::Gain as u8, out)
                    }
                })
            };
            let get = || {
                kept(no_handle(), |out| {
                    if bus {
                        acacia_audio_bus_get_modulator(0, 0, out)
                    } else {
                        acacia_audio_voice_get_modulator(voice.raw(), 0, out)
                    }
                })
            };
            let definition = FfiAudioModulator {
                kind: 3,
                target: 3,
                target_slot: 0,
                target_parameter: param(AudioEffectKind::Gain, 0),
                amount: 6.0,
                combination: 1,
                min: 1.0,
                max: 1.0,
                ..modulator(0)
            };
            let (effect, handle) = if bus {
                let (status, effect) = add();
                assert_eq!(status, StatusCode::Ok);
                let (status, handle) = kept(no_handle(), |out| {
                    acacia_audio_bus_set_modulator(0, 0, Some(&definition), out)
                });
                assert_eq!(status, StatusCode::Ok);
                (effect, handle)
            } else {
                let effect_preset = FfiAudioEffectPreset {
                    parameters: std::ptr::null(),
                    impulse: std::ptr::null(),
                    processor: std::ptr::null(),
                    processor_length: 0,
                    parameter_count: 0,
                    impulse_length: 0,
                    kind: AudioEffectKind::Gain as u8,
                    bypass: 0,
                    has_sidechain: 0,
                    sidechain: 0,
                };
                let preset = FfiAudioPreset {
                    effects: &effect_preset,
                    sends: std::ptr::null(),
                    effect_count: 1,
                    send_count: 0,
                    modulators: &definition,
                    modulator_count: 1,
                };
                // SAFETY: `effect_preset` and `definition` live for the call.
                let status = unsafe { acacia_audio_voice_apply_preset(voice.raw(), Some(&preset)) };
                assert_eq!(status, StatusCode::Ok);
                let (status, effect) = kept(blank, |out| acacia_audio_voice_get_effect(voice.raw(), 0, out));
                assert_eq!(status, StatusCode::Ok);
                let (status, handle) = get();
                assert_eq!(status, StatusCode::Ok);
                (effect, handle)
            };
            assert_eq!(acacia_audio_effect_remove(effect), StatusCode::Ok);
            assert_eq!(add().0, StatusCode::Ok);
            let (status, current) = get();
            assert_eq!(status, StatusCode::Ok);
            assert_eq!(current.id, 0);
            let (status, out) = kept(modulator(255), |out| acacia_audio_modulator_get(Some(&handle), out));
            assert_eq!(status, StatusCode::InvalidArgument);
            assert_eq!(out.kind, 255);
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
