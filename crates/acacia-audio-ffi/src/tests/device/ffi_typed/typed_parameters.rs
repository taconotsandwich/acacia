use crate::conversions::IntoFfi;
use crate::device::effects::acacia_audio_effect_get_param;
use crate::device::effects::acacia_audio_effect_remove;
use crate::device::effects::acacia_audio_effect_set_param;
use crate::device::effects::parameters::acacia_audio_effect_get_param_bool;
use crate::device::effects::parameters::acacia_audio_effect_get_param_count;
use crate::device::effects::parameters::acacia_audio_effect_get_param_data;
use crate::device::effects::parameters::acacia_audio_effect_get_param_info;
use crate::device::effects::parameters::acacia_audio_effect_get_param_int;
use crate::device::effects::parameters::acacia_audio_effect_get_param_name;
use crate::device::effects::parameters::acacia_audio_effect_set_param_bool;
use crate::device::effects::parameters::acacia_audio_effect_set_param_data;
use crate::device::effects::parameters::acacia_audio_effect_set_param_int;
use crate::device::effects::parameters::param;
use crate::device::memory::acacia_audio_set_memory_limit;
use crate::ffi_types::FfiAudioEffectParameterInfo;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;

use crate::ffi_types::FfiAudioEffectHandle;
use acacia_audio_core::{AudioBusId, clip::AudioClip};
use acacia_audio_device::{AudioMixer, AudioState};
use acacia_audio_mixer::{config::AudioMixerSettings, state::options::AudioPlayOptions};
use acacia_ecs::World;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::ffi::world_ptr::enter_world;

use super::support::kept;

/// What a descriptor output holds before an export writes it.
const BLANK: FfiAudioEffectParameterInfo = FfiAudioEffectParameterInfo {
    shape: u32::MAX,
    float_min: 0.0,
    float_max: 0.0,
    float_default: 0.0,
    int_min: 0,
    int_max: 0,
    int_default: 0,
    data_max_bytes: 0,
    bool_default: 0,
};

use acacia_audio_mixer_control::test_effect::TypedEffect;

#[test]
fn typed_parameters_round_trip_on_buses_and_voices_and_leave_failed_outputs_untouched() {
    for on_voice in [false, true] {
        let config = AudioMixerSettings::default();
        let (sender, _receiver) = crossbeam_channel::bounded(64);
        let mut audio = AudioState::new(sender, &config);
        let mut mixer = AudioMixer::new(audio.mixer_parts(), &config).unwrap();
        let effect = if on_voice {
            let clip = AudioClip::buffered(std::sync::Arc::from([1.0; 4]), 48_000, 1, 4, 4.0 / 48_000.0);
            let voice = audio
                .play(
                    &clip,
                    &AudioPlayOptions {
                        looping: true,
                        ..Default::default()
                    },
                )
                .unwrap();
            audio
                .add_custom_effect(voice, |_, _, _| Box::new(TypedEffect::new()))
                .unwrap()
        } else {
            mixer
                .add_custom_effect(AudioBusId::MASTER, |_, _, _| Box::new(TypedEffect::new()))
                .unwrap()
        };
        let effect: FfiAudioEffectHandle = effect.into_ffi();
        let memory = audio.memory();
        let mut world = World::new();
        world.insert_resource(audio.into_audio());
        world.insert_resource(mixer);
        enter_world(&mut world, |_| check(effect, &memory)).expect("no world is bound");
    }
}

fn check(effect: FfiAudioEffectHandle, memory: &acacia_audio_core::AudioMemory) {
    assert_eq!(acacia_audio_effect_get_param_count(effect), 4);
    for (index, name) in ["gain", "steps", "enabled", "curve"].into_iter().enumerate() {
        let (status, info) = kept(BLANK, |out| {
            acacia_audio_effect_get_param_info(
                effect,
                param(acacia_audio_effects::effects::AudioEffectKind::Custom, index),
                out,
            )
        });
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(info.shape, index as u32);
        match index {
            0 => assert_eq!((info.float_min, info.float_max, info.float_default), (0.0, 4.0, 1.0)),
            1 => assert_eq!((info.int_min, info.int_max, info.int_default), (-4, 4, 1)),
            2 => assert_eq!(info.bool_default, 1),
            _ => assert_eq!(info.data_max_bytes, 16),
        }
        let mut bytes = [0; 32];
        // SAFETY: `bytes` is writable for the capacity passed with it.
        let len = unsafe {
            acacia_audio_effect_get_param_name(
                effect,
                param(acacia_audio_effects::effects::AudioEffectKind::Custom, index),
                bytes.as_mut_ptr(),
                32,
            )
        };
        assert_eq!(&bytes[..len as usize], name.as_bytes());
    }
    assert_eq!(
        acacia_audio_effect_set_param_int(
            effect,
            param(acacia_audio_effects::effects::AudioEffectKind::Custom, 1),
            i32::MIN
        ),
        StatusCode::Ok
    );
    assert_eq!(
        kept(99, |out| acacia_audio_effect_get_param_int(
            effect,
            param(acacia_audio_effects::effects::AudioEffectKind::Custom, 1),
            out
        )),
        (StatusCode::Ok, -4)
    );
    assert_eq!(
        kept(-4, |out| acacia_audio_effect_get_param_int(
            effect,
            param(acacia_audio_effects::effects::AudioEffectKind::Custom, 0),
            out
        )),
        (StatusCode::InvalidArgument, -4)
    );
    assert_eq!(
        acacia_audio_effect_set_param(
            effect,
            param(acacia_audio_effects::effects::AudioEffectKind::Custom, 1),
            2.0
        ),
        StatusCode::InvalidArgument
    );
    assert_eq!(
        acacia_audio_effect_set_param_int(
            effect,
            param(acacia_audio_effects::effects::AudioEffectKind::Custom, 0),
            2
        ),
        StatusCode::InvalidArgument
    );
    assert!(
        acacia_audio_effect_get_param(effect, param(acacia_audio_effects::effects::AudioEffectKind::Custom, 1))
            .is_nan()
    );
    assert_eq!(
        acacia_audio_effect_set_param_bool(
            effect,
            param(acacia_audio_effects::effects::AudioEffectKind::Custom, 2),
            0
        ),
        StatusCode::Ok
    );
    assert_eq!(
        acacia_audio_effect_set_param_bool(
            effect,
            param(acacia_audio_effects::effects::AudioEffectKind::Custom, 2),
            2
        ),
        StatusCode::InvalidArgument
    );
    assert_eq!(
        kept(99, |out| acacia_audio_effect_get_param_bool(
            effect,
            param(acacia_audio_effects::effects::AudioEffectKind::Custom, 2),
            out
        )),
        (StatusCode::Ok, 0)
    );
    assert_eq!(
        kept(0, |out| acacia_audio_effect_get_param_bool(
            effect,
            param(acacia_audio_effects::effects::AudioEffectKind::Custom, 1),
            out
        )),
        (StatusCode::InvalidArgument, 0)
    );

    let mut bytes = [3, 4, 5];
    assert_eq!(
        // SAFETY: `bytes` is readable for the length passed with it.
        unsafe {
            acacia_audio_effect_set_param_data(
                effect,
                param(acacia_audio_effects::effects::AudioEffectKind::Custom, 3),
                bytes.as_ptr(),
                3,
            )
        },
        StatusCode::Ok
    );
    bytes.fill(99);
    assert_eq!(
        // SAFETY: `bytes` is writable for the capacity passed with it.
        unsafe {
            acacia_audio_effect_get_param_data(
                effect,
                param(acacia_audio_effects::effects::AudioEffectKind::Custom, 3),
                0,
                bytes.as_mut_ptr(),
                2,
            )
        },
        3
    );
    assert_eq!(bytes, [99; 3]);
    assert_eq!(
        // SAFETY: `bytes` is writable for the capacity passed with it.
        unsafe {
            acacia_audio_effect_get_param_data(
                effect,
                param(acacia_audio_effects::effects::AudioEffectKind::Custom, 3),
                0,
                bytes.as_mut_ptr(),
                3,
            )
        },
        3
    );
    assert_eq!(bytes, [3, 4, 5]);
    assert_eq!(
        // SAFETY: `bytes` is writable for the capacity passed with it.
        unsafe {
            acacia_audio_effect_get_param_data(
                effect,
                param(acacia_audio_effects::effects::AudioEffectKind::Custom, 3),
                1,
                bytes.as_mut_ptr(),
                3,
            )
        },
        1
    );
    assert_eq!(bytes, [1, 4, 5]);
    let baseline = memory.usage(None).reserved_bytes;
    let owner = super::support::runtime_memory();
    assert_eq!(acacia_audio_set_memory_limit(owner.0, -1, baseline), StatusCode::Ok);
    assert_eq!(
        // SAFETY: the array is readable for the length passed with it.
        unsafe {
            acacia_audio_effect_set_param_data(
                effect,
                param(acacia_audio_effects::effects::AudioEffectKind::Custom, 3),
                [7; 3].as_ptr(),
                3,
            )
        },
        StatusCode::PoolFull
    );
    assert_eq!(memory.usage(None).reserved_bytes, baseline);
    assert_eq!(
        // SAFETY: `bytes` is writable for the capacity passed with it.
        unsafe {
            acacia_audio_effect_get_param_data(
                effect,
                param(acacia_audio_effects::effects::AudioEffectKind::Custom, 3),
                0,
                bytes.as_mut_ptr(),
                3,
            )
        },
        3
    );
    assert_eq!(bytes, [3, 4, 5]);
    assert_eq!(acacia_audio_set_memory_limit(owner.0, -1, u64::MAX), StatusCode::Ok);
    bytes[0] = 1;
    assert_eq!(
        // SAFETY: the array is readable for the length passed with it.
        unsafe {
            acacia_audio_effect_set_param_data(
                effect,
                param(acacia_audio_effects::effects::AudioEffectKind::Custom, 3),
                [0; 17].as_ptr(),
                17,
            )
        },
        StatusCode::InvalidArgument
    );
    assert_eq!(
        // SAFETY: a null pointer with a nonzero length is refused unread.
        unsafe {
            acacia_audio_effect_set_param_data(
                effect,
                param(acacia_audio_effects::effects::AudioEffectKind::Custom, 3),
                std::ptr::null(),
                1,
            )
        },
        StatusCode::InvalidArgument
    );
    assert_eq!(
        // SAFETY: `bytes` is writable for the capacity passed with it.
        unsafe {
            acacia_audio_effect_get_param_data(
                effect,
                param(acacia_audio_effects::effects::AudioEffectKind::Custom, 3),
                2,
                bytes.as_mut_ptr(),
                3,
            )
        },
        -1
    );
    assert_eq!(
        // SAFETY: `bytes` is writable for the capacity passed with it.
        unsafe {
            acacia_audio_effect_get_param_data(
                effect,
                param(acacia_audio_effects::effects::AudioEffectKind::Custom, 1),
                0,
                bytes.as_mut_ptr(),
                3,
            )
        },
        -1
    );
    assert_eq!(bytes, [1, 4, 5]);
    assert_eq!(
        // SAFETY: an empty buffer is never read.
        unsafe {
            acacia_audio_effect_set_param_data(
                effect,
                param(acacia_audio_effects::effects::AudioEffectKind::Custom, 3),
                std::ptr::null(),
                0,
            )
        },
        StatusCode::Ok
    );
    assert_eq!(
        // SAFETY: `bytes` is writable for the capacity passed with it.
        unsafe {
            acacia_audio_effect_get_param_data(
                effect,
                param(acacia_audio_effects::effects::AudioEffectKind::Custom, 3),
                0,
                bytes.as_mut_ptr(),
                3,
            )
        },
        0
    );
    assert_eq!(bytes, [1, 4, 5]);
    assert_eq!(acacia_audio_effect_remove(effect), StatusCode::Ok);
    assert_eq!(acacia_audio_effect_get_param_count(effect), -1);
    assert_eq!(
        kept(-4, |out| acacia_audio_effect_get_param_int(
            effect,
            param(acacia_audio_effects::effects::AudioEffectKind::Custom, 1),
            out
        )),
        (StatusCode::InvalidArgument, -4)
    );
}
