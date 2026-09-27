use super::support::{audio_world, kept, make_audio_handle, written};
use acacia_audio::ffi::*;
use acacia_audio::{AudioCommand, DspEffectKind};
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::{
    FfiAudioEffectHandle, FfiAudioEffectParameter, FfiAudioEffectPreset, FfiAudioVoicePreset,
    FfiAudioVoiceSend, StatusCode,
};

#[test]
fn ffi_playback_installs_preset_in_one_command_and_rejects_invalid_replacements() {
    let (mut world, rx) = audio_world();
    let parameter = FfiAudioEffectParameter {
        index: 0,
        value: -6.0,
    };
    let mut effect = FfiAudioEffectPreset {
        parameters: &parameter,
        parameter_count: 1,
        impulse: std::ptr::null(),
        impulse_length: 0,
        kind: DspEffectKind::Gain as u8,
        bypass: 1,
    };
    let send = FfiAudioVoiceSend {
        bus: 0,
        level: 0.5,
        pre_fader: 1,
    };
    let mut preset = FfiAudioVoicePreset {
        effects: &effect,
        effect_count: 1,
        sends: &send,
        send_count: 1,
    };
    enter_world(&mut world, |_| {
        let voice = written(|out| {
            // SAFETY: the spatializer name is null with a zero length, and the
            // preset's arrays point at the locals above for their counts.
            unsafe {
                acacia_audio_play(
                    make_audio_handle(),
                    None,
                    std::ptr::null(),
                    0,
                    Some(&preset),
                    out,
                )
            }
        })
        .unwrap();
        assert!(
            matches!(rx.recv().unwrap(), AudioCommand::PlayVoice { voice_id, .. } if voice_id.0 == voice)
        );
        assert!(rx.is_empty());
        let blank = FfiAudioEffectHandle {
            generation: 0,
            target_id: 0,
            slot: 0,
            target_kind: 0,
        };
        let (status, handle) = kept(blank, |out| acacia_audio_voice_get_effect(voice, 0, out));
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(acacia_audio_effect_get_param(handle, 0), -6.0);
        assert_eq!(acacia_audio_effect_get_bypass(handle), 1);
        assert_eq!(acacia_audio_voice_get_send(voice, 0, 1), 0.5);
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
        assert_eq!(acacia_audio_effect_get_param(handle, 0), -6.0);
        preset.effect_count = 0;
        preset.send_count = 0;
        assert_eq!(
            // SAFETY: both counts are zero, so no array is read.
            unsafe { acacia_audio_voice_apply_preset(voice, Some(&preset)) },
            StatusCode::Ok
        );
        assert!(
            matches!(rx.recv().unwrap(), AudioCommand::SetVoicePreset { voice_id, .. } if voice_id.0 == voice)
        );
        assert_eq!(acacia_audio_voice_get_effect_count(voice), 0);
        assert_eq!(acacia_audio_voice_get_send(voice, 0, 1), 0.0);
        assert_eq!(
            acacia_audio_effect_remove(handle),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            // SAFETY: a null preset is refused before anything is read.
            unsafe { acacia_audio_voice_apply_preset(voice, None) },
            StatusCode::InvalidArgument
        );
    })
    .expect("no world is bound");
}
