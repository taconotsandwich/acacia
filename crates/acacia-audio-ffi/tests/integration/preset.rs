use super::support::{audio_world, kept, make_audio_handle, param, written};
use acacia_audio::{AudioCommand, AudioEffectKind};
use acacia_audio_core::engine::RawId as _;
use acacia_audio_ffi::ffi_types::{
    FfiAudioEffectHandle, FfiAudioModulator, FfiAudioModulatorHandle, FfiAudioVoiceSend,
};
use acacia_audio_ffi::ffi_types::{FfiAudioEffectParameter, FfiAudioEffectPreset, FfiAudioPreset};
use acacia_audio_ffi::*;
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::ffi::world_ptr::enter_world;

#[test]
fn ffi_playback_installs_preset_in_one_command_and_rejects_invalid_replacements() {
    let (mut world, rx) = audio_world();
    let parameter = FfiAudioEffectParameter {
        index: 0,
        value: acacia_audio_ffi::ffi_types::FfiAudioEffectParameterValueView {
            kind: 0,
            float_value: -6.0,
            int_value: 0,
            bool_value: 0,
            data: std::ptr::null(),
            data_len: 0,
        },
    };
    let mut effect = FfiAudioEffectPreset {
        processor: std::ptr::null(),
        processor_length: 0,
        parameters: &parameter,
        parameter_count: 1,
        impulse: std::ptr::null(),
        impulse_length: 0,
        kind: AudioEffectKind::Gain as u8,
        bypass: 1,
        has_sidechain: 0,
        sidechain: 0,
    };
    let send = FfiAudioVoiceSend {
        bus: 0,
        level: 0.5,
        pre_fader: 1,
    };
    let modulator = FfiAudioModulator {
        combination: 0,
        seed: 123,
        kind: 3,
        waveform: 0,
        target: 0,
        target_pre_fader: 0,
        target_slot: 0,
        target_parameter: 0,
        amount: 0.0,
        source_bus: 0,
        source_inverted: 0,
        floor_db: 0.0,
        ceiling_db: 0.0,
        target_bus: 0,
        min: 0.25,
        max: 0.25,
        rate_hz: 0.0,
        phase: 0.0,
        attack: 0.0,
        hold: 0.0,
        decay: 0.0,
        sustain: 0.0,
        release: 0.0,
    };
    let mut preset = FfiAudioPreset {
        modulators: &modulator,
        modulator_count: 1,
        effects: &effect,
        effect_count: 1,
        sends: &send,
        send_count: 1,
    };
    enter_world(&mut world, |_| {
        let voice = written(|out| {
            // SAFETY: the spatializer name, the markers and the curve are null
            // with zero lengths, and the preset's arrays point at the locals
            // above for their counts.
            unsafe {
                acacia_audio_play(
                    make_audio_handle(),
                    None,
                    std::ptr::null(),
                    0,
                    Some(&preset),
                    std::ptr::null(),
                    0,
                    None,
                    None,
                    None,
                    std::ptr::null(),
                    0,
                    out,
                )
            }
        })
        .unwrap();
        assert!(matches!(rx.recv().unwrap(), AudioCommand::PlayVoice { voice_id, .. } if voice_id.raw() == voice));
        assert!(rx.is_empty());
        let blank = FfiAudioEffectHandle {
            generation: 0,
            target_id: 0,
            slot: 0,
            target_kind: 0,
        };
        let (status, handle) = kept(blank, |out| acacia_audio_voice_get_effect(voice, 0, out));
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(
            acacia_audio_effect_get_param(handle, param(AudioEffectKind::Gain, 0)),
            -6.0
        );
        assert_eq!(acacia_audio_effect_get_bypass(handle), 1);
        assert_eq!(acacia_audio_voice_get_send(voice, 0, 1), 0.5);
        let empty = FfiAudioModulator {
            seed: 0,
            kind: 0,
            min: 0.0,
            max: 0.0,
            ..modulator
        };
        let empty_handle = FfiAudioModulatorHandle {
            id: 0,
            owner: 0,
            kind: 0,
            slot: 0,
        };
        let (status, modulator_handle) = kept(empty_handle, |out| acacia_audio_voice_get_modulator(voice, 0, out));
        assert_eq!(status, StatusCode::Ok);
        let (status, copied) = kept(empty, |out| acacia_audio_modulator_get(Some(&modulator_handle), out));
        assert_eq!(status, StatusCode::Ok);
        assert_eq!((copied.kind, copied.min, copied.seed), (3, 0.25, 123));
        preset.modulator_count = 9;
        assert_eq!(
            // SAFETY: the export refuses the oversized modulator count before
            // reading any array.
            unsafe { acacia_audio_voice_apply_preset(voice, Some(&preset)) },
            StatusCode::InvalidArgument
        );
        preset.modulator_count = 1;
        effect.parameter_count = 65;
        preset.effects = &effect;
        assert_eq!(
            // SAFETY: the preset's arrays point at the locals above; the
            // export refuses the oversized parameter count before reading it.
            unsafe { acacia_audio_voice_apply_preset(voice, Some(&preset)) },
            StatusCode::InvalidArgument
        );
        preset.effects = std::ptr::null();
        assert_eq!(
            // SAFETY: the export refuses the null effect array before reading it.
            unsafe { acacia_audio_voice_apply_preset(voice, Some(&preset)) },
            StatusCode::InvalidArgument
        );
        assert!(rx.is_empty());
        assert_eq!(
            acacia_audio_effect_get_param(handle, param(AudioEffectKind::Gain, 0)),
            -6.0
        );
        preset.effect_count = 0;
        preset.send_count = 0;
        // A zero-kind slot leaves a hole without renumbering subsequent entries.
        let sparse = [empty, modulator];
        preset.modulators = sparse.as_ptr();
        preset.modulator_count = 2;
        assert_eq!(
            // SAFETY: the effect and send counts are zero, and the modulator
            // array points at the two entries of `sparse`.
            unsafe { acacia_audio_voice_apply_preset(voice, Some(&preset)) },
            StatusCode::Ok
        );
        let AudioCommand::SetVoicePreset { modulators, .. } = rx.recv().unwrap() else {
            panic!("preset command");
        };
        assert_eq!(modulators[0], None);
        assert!(matches!(
            modulators[1],
            Some(acacia_audio::AudioModulator::Random { seed: 123, .. })
        ));
        preset.modulator_count = 0;
        assert_eq!(
            // SAFETY: every count is zero, so no array is read.
            unsafe { acacia_audio_voice_apply_preset(voice, Some(&preset)) },
            StatusCode::Ok
        );
        assert!(matches!(rx.recv().unwrap(), AudioCommand::SetVoicePreset { voice_id, .. } if voice_id.raw() == voice));
        assert_eq!(acacia_audio_voice_get_effect_count(voice), 0);
        assert_eq!(acacia_audio_voice_get_send(voice, 0, 1), 0.0);
        assert_eq!(acacia_audio_effect_remove(handle), StatusCode::InvalidArgument);
        assert_eq!(
            // SAFETY: a null preset is refused before anything is read.
            unsafe { acacia_audio_voice_apply_preset(voice, None) },
            StatusCode::InvalidArgument
        );
    })
    .expect("no world is bound");
}

#[cfg(feature = "convolution")]
#[test]
fn ffi_preset_loading_reports_failure_without_replacing_the_active_chain() {
    for bus in [false, true] {
        let apply: unsafe extern "C" fn(u32, Option<&FfiAudioPreset>) -> StatusCode = if bus {
            acacia_audio_bus_apply_preset
        } else {
            acacia_audio_voice_apply_preset
        };
        let load_state: extern "C" fn(u32) -> i32 = if bus {
            acacia_audio_bus_get_preset_load_state
        } else {
            acacia_audio_voice_get_preset_load_state
        };
        let error: unsafe extern "C" fn(u32, *mut u8, i32) -> i32 = if bus {
            acacia_audio_bus_get_preset_error
        } else {
            acacia_audio_voice_get_preset_error
        };
        let (mut world, rx) = audio_world();
        let mut effect = FfiAudioEffectPreset {
            processor: std::ptr::null(),
            processor_length: 0,
            parameters: std::ptr::null(),
            parameter_count: 0,
            impulse: std::ptr::null(),
            impulse_length: 0,
            kind: AudioEffectKind::Gain as u8,
            bypass: 0,
            has_sidechain: 0,
            sidechain: 0,
        };
        let mut preset = FfiAudioPreset {
            modulators: std::ptr::null(),
            modulator_count: 0,
            effects: &effect,
            effect_count: 1,
            sends: std::ptr::null(),
            send_count: 0,
        };
        let target = enter_world(&mut world, |scope| {
            let voice = written(|out| {
                // SAFETY: the spatializer name, the markers and the curve are
                // null with zero lengths, and no preset is passed.
                unsafe {
                    acacia_audio_play(
                        make_audio_handle(),
                        None,
                        std::ptr::null(),
                        0,
                        None,
                        std::ptr::null(),
                        0,
                        None,
                        None,
                        None,
                        std::ptr::null(),
                        0,
                        out,
                    )
                }
            })
            .unwrap();
            rx.recv().unwrap();
            let target = if bus { 0 } else { voice };
            // SAFETY: the effect array points at `effect` and every other
            // count is zero.
            let result = unsafe { apply(target, Some(&preset)) };
            assert_eq!(result, StatusCode::Ok);
            rx.recv().unwrap();
            let blank = FfiAudioEffectHandle {
                generation: 0,
                target_id: 0,
                slot: 0,
                target_kind: 0,
            };
            let (status, handle) = kept(blank, |out| {
                if bus {
                    acacia_audio_bus_get_effect(target, 0, out)
                } else {
                    acacia_audio_voice_get_effect(target, 0, out)
                }
            });
            assert_eq!(status, StatusCode::Ok);
            effect.kind = AudioEffectKind::ConvolutionReverb as u8;
            effect.impulse = b"missing".as_ptr();
            effect.impulse_length = 7;
            preset.effects = &effect;
            // SAFETY: the effect array points at `effect`, whose impulse name
            // is readable for 7 bytes, and every other count is zero.
            let result = unsafe { apply(target, Some(&preset)) };
            assert_eq!(result, StatusCode::Ok);
            assert_eq!(load_state(target), 2);
            assert!(rx.is_empty());
            assert_eq!(
                acacia_audio_effect_get_param(handle, param(AudioEffectKind::ConvolutionReverb, 0)),
                0.0
            );
            let missing = |_: &str| Err(acacia_audio::AudioError::Decode("preset impulse missing".into()));
            scope.with_mut(|world| {
                if bus {
                    world
                        .resource_mut::<acacia_audio::AudioMixer>()
                        .update_impulse_responses(missing);
                } else {
                    acacia_audio::engine::AudioState::of_mut(&mut world.resource_mut::<acacia_audio::Audio>())
                        .update_impulse_responses(missing);
                }
            });
            assert_eq!(load_state(target), 3);
            assert_eq!(
                acacia_audio_effect_get_param(handle, param(AudioEffectKind::ConvolutionReverb, 0)),
                0.0
            );
            assert!(rx.is_empty());
            // SAFETY: a null output with zero capacity only asks for the length.
            let required = unsafe { error(target, std::ptr::null_mut(), 0) };
            assert!(required > 0);
            let mut text = vec![0; required as usize];
            // SAFETY: `text` is writable for `required` bytes.
            let result = unsafe { error(target, text.as_mut_ptr(), required) };
            assert_eq!(result, required);
            assert!(std::str::from_utf8(&text).unwrap().contains("preset impulse missing"));
            preset.effect_count = 0;
            // SAFETY: every count is zero, so no array is read.
            let result = unsafe { apply(target, Some(&preset)) };
            assert_eq!(result, StatusCode::Ok);
            assert_eq!(load_state(target), 0);
            // SAFETY: a null output with zero capacity only asks for the length.
            let result = unsafe { error(target, std::ptr::null_mut(), 0) };
            assert_eq!(result, 0);
            target
        })
        .expect("no world is bound");
        assert_eq!(load_state(target), -1);
        // SAFETY: a null output with zero capacity only asks for the length.
        let result = unsafe { error(target, std::ptr::null_mut(), 0) };
        assert_eq!(result, -1);
    }
}
