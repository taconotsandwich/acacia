use super::voice::with_audio_state_mut;
use crate::{DirectionalCone, OcclusionParams, VoiceId};
use acacia_scripting_core::abi::In;
use acacia_scripting_core::{FfiAudioCone, StatusCode};

pub(super) fn cone(value: FfiAudioCone) -> DirectionalCone {
    DirectionalCone {
        inner_angle: value.inner_angle,
        outer_angle: value.outer_angle,
        outer_gain: value.outer_gain,
        forward: glam::Vec3::new(value.forward_x, value.forward_y, value.forward_z),
    }
}

/// A null `value` clears the cone.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_set_cone(
    voice: u32,
    value: In<'_, FfiAudioCone>,
) -> StatusCode {
    let value = value.copied().map(cone);
    with_audio_state_mut(|audio| audio.set_cone(VoiceId(voice), value))
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_set_occlusion(
    voice: u32,
    occlusion: f32,
    obstruction: f32,
) -> StatusCode {
    with_audio_state_mut(|audio| {
        audio.set_occlusion(
            VoiceId(voice),
            OcclusionParams {
                occlusion,
                obstruction,
            },
        )
    })
}
