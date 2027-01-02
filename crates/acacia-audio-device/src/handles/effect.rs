//! The script calls of one installed effect, `AudioEffect`.

use acacia_audio_clock::{AudioEffect, AudioEffectTargetKind};
use acacia_audio_core::{AudioBusId, AudioClip, AudioError};
use acacia_audio_effects::AudioEffectParameterIdInternal as _;
use acacia_audio_effects::effects::{
    AudioEffectKind, AudioEffectParameterId, AudioEffectParameterInfo, AudioEffectParameterValue,
};
use acacia_audio_effects::engine::{default_value, effect_parameter, float_value};
use acacia_audio_mixer_control::control::AudioEffectLoadState;
use acacia_audio_mixer_control::control::effect_control::EffectControl;
use acacia_audio_mixer_control::control::internal::AudioMixerInternal;
use acacia_script_host::ctx::{AssetHandle, ScriptCtx};

use super::sealed::Sealed;
use super::{AudioBus, AudioVoice};
use crate::engine::access::{read_audio, read_mixer, resolve_loaded_asset, write_audio, write_mixer};

/// The error of a handle whose effect is gone.
pub(super) fn stale() -> AudioError {
    AudioError::InvalidParameter {
        name: "effect",
        reason: "no effect in slot",
    }
}

fn mismatch() -> AudioError {
    AudioError::InvalidParameter {
        name: "effect parameter",
        reason: "unknown parameter or parameter type mismatch",
    }
}

/// Reads through whichever resource holds the effect.
macro_rules! read_owner {
    ($effect:expr, $ctx:expr, |$owner:ident| $read:expr) => {
        match $effect.target_kind() {
            AudioEffectTargetKind::Bus(_) => read_mixer($ctx, |$owner| $read),
            AudioEffectTargetKind::Voice(_) => read_audio($ctx, |$owner| $read),
        }
    };
}

/// Writes through whichever resource holds the effect.
macro_rules! write_owner {
    ($effect:expr, $ctx:expr, |$owner:ident| $write:expr) => {
        match $effect.target_kind() {
            AudioEffectTargetKind::Bus(_) => write_mixer($ctx, |$owner| $write),
            AudioEffectTargetKind::Voice(_) => write_audio($ctx, |$owner| $write),
        }
    };
}

fn control<R>(
    effect: AudioEffect,
    ctx: &ScriptCtx<'_>,
    read: impl FnOnce(&EffectControl) -> Result<R, AudioError>,
) -> Result<R, AudioError> {
    read_owner!(effect, ctx, |owner| read(owner.effect(effect).ok_or_else(stale)?))
}

/// The place of `parameter` on the effect, refused when it is of another kind.
fn place(
    effect: AudioEffect,
    ctx: &ScriptCtx<'_>,
    parameter: impl Into<AudioEffectParameterId>,
) -> Result<usize, AudioError> {
    control(effect, ctx, |control| parameter.into().index_on(control.kind))
}

/// Hands `read` the bytes of a data parameter.
fn data<R>(
    effect: AudioEffect,
    ctx: &ScriptCtx<'_>,
    parameter: impl Into<AudioEffectParameterId>,
    default: bool,
    read: impl FnOnce(&[u8]) -> R,
) -> Result<R, AudioError> {
    control(effect, ctx, |control| {
        let index = parameter.into().index_on(control.kind)?;
        let parameter = control.parameters.get(index).ok_or_else(mismatch)?;
        let value = if default {
            default_value(parameter)
        } else {
            control.values.get(index).ok_or_else(mismatch)?.borrowed()
        };
        match value {
            AudioEffectParameterValue::Data(bytes) => Ok(read(&bytes)),
            _ => Err(mismatch()),
        }
    })
}

impl Sealed for AudioEffect {}

/// The script calls of an installed [`AudioEffect`], the Rust twins of the
/// members of C# `AudioEffect`. A handle whose effect was removed or replaced
/// answers an error.
///
/// An effect lives on a bus or on a voice. Declared-access scripts declare the
/// handle they got it from: `call_read(AudioBus)` or `call_read(AudioVoice)`
/// for the calls that take `&ScriptCtx`, `call_write` of the same for the rest.
pub trait AudioEffectScriptExt: Sealed {
    /// The bus this effect runs on; an error for a voice effect.
    fn bus(&self) -> Result<AudioBus, AudioError>;

    /// The voice this effect runs on; an error for a bus effect.
    fn voice(&self) -> Result<AudioVoice, AudioError>;

    /// Zero-based processing position among the occupied effects.
    fn position(&self, ctx: &ScriptCtx<'_>) -> Result<usize, AudioError>;

    /// The processing delay in output frames.
    fn latency_frames(&self, ctx: &ScriptCtx<'_>) -> Result<usize, AudioError>;

    /// What the effect does.
    fn kind(&self, ctx: &ScriptCtx<'_>) -> Result<AudioEffectKind, AudioError>;

    /// The bus whose signal drives the detector, or `None` for its own input.
    fn sidechain(&self, ctx: &ScriptCtx<'_>) -> Result<Option<AudioBusId>, AudioError>;

    /// Whether the effect passes its input through.
    fn bypass(&self, ctx: &ScriptCtx<'_>) -> Result<bool, AudioError>;

    /// Pass the input through, or process it again.
    fn set_bypass(&self, ctx: &mut ScriptCtx<'_>, bypass: bool) -> Result<(), AudioError>;

    /// How far the assets of the effect are loaded.
    fn load_state(&self, ctx: &ScriptCtx<'_>) -> Result<AudioEffectLoadState, AudioError>;

    /// Why loading failed, empty while it did not.
    fn load_error(&self, ctx: &ScriptCtx<'_>) -> Result<String, AudioError>;

    /// Give a convolution effect the impulse response in `clip`.
    fn set_impulse_response(&self, ctx: &mut ScriptCtx<'_>, clip: &AssetHandle<AudioClip>) -> Result<(), AudioError>;

    /// Every parameter of the effect, in the order of its parameter enum. A
    /// custom effect lists the ones its processor declares.
    fn parameters(&self, ctx: &ScriptCtx<'_>) -> Result<Vec<AudioEffectParameterId>, AudioError>;

    /// The parameter called `name`, or `None` when the effect has no such one.
    fn find_parameter(&self, ctx: &ScriptCtx<'_>, name: &str) -> Result<Option<AudioEffectParameterId>, AudioError>;

    /// The name, type, range and default of a parameter.
    fn get_parameter_info(
        &self,
        ctx: &ScriptCtx<'_>,
        parameter: impl Into<AudioEffectParameterId>,
    ) -> Result<AudioEffectParameterInfo, AudioError>;

    /// The value of a float parameter.
    fn get_parameter(
        &self,
        ctx: &ScriptCtx<'_>,
        parameter: impl Into<AudioEffectParameterId>,
    ) -> Result<f32, AudioError>;

    /// Set a float parameter, clamped to its range.
    fn set_parameter(
        &self,
        ctx: &mut ScriptCtx<'_>,
        parameter: impl Into<AudioEffectParameterId>,
        value: f32,
    ) -> Result<(), AudioError>;

    /// The value of an integer parameter.
    fn get_integer_parameter(
        &self,
        ctx: &ScriptCtx<'_>,
        parameter: impl Into<AudioEffectParameterId>,
    ) -> Result<i32, AudioError>;

    /// Set an integer parameter, clamped to its range.
    fn set_integer_parameter(
        &self,
        ctx: &mut ScriptCtx<'_>,
        parameter: impl Into<AudioEffectParameterId>,
        value: i32,
    ) -> Result<(), AudioError>;

    /// The value of a boolean parameter.
    fn get_boolean_parameter(
        &self,
        ctx: &ScriptCtx<'_>,
        parameter: impl Into<AudioEffectParameterId>,
    ) -> Result<bool, AudioError>;

    /// Set a boolean parameter.
    fn set_boolean_parameter(
        &self,
        ctx: &mut ScriptCtx<'_>,
        parameter: impl Into<AudioEffectParameterId>,
        value: bool,
    ) -> Result<(), AudioError>;

    /// A copy of a data parameter, of its default with `default_value`.
    fn get_data_parameter(
        &self,
        ctx: &ScriptCtx<'_>,
        parameter: impl Into<AudioEffectParameterId>,
        default_value: bool,
    ) -> Result<Vec<u8>, AudioError>;

    /// Copy a data parameter into `destination` and return its byte count. A
    /// destination that is too small is left untouched.
    fn read_data_parameter(
        &self,
        ctx: &ScriptCtx<'_>,
        parameter: impl Into<AudioEffectParameterId>,
        destination: &mut [u8],
        default_value: bool,
    ) -> Result<usize, AudioError>;

    /// Set a data parameter.
    fn set_data_parameter(
        &self,
        ctx: &mut ScriptCtx<'_>,
        parameter: impl Into<AudioEffectParameterId>,
        value: &[u8],
    ) -> Result<(), AudioError>;
}

impl AudioEffectScriptExt for AudioEffect {
    fn bus(&self) -> Result<AudioBus, AudioError> {
        match self.target_kind() {
            AudioEffectTargetKind::Bus(id) => Ok(AudioBus::of(id)),
            AudioEffectTargetKind::Voice(_) => Err(AudioError::InvalidParameter {
                name: "effect",
                reason: "belongs to a voice",
            }),
        }
    }

    fn voice(&self) -> Result<AudioVoice, AudioError> {
        match self.target_kind() {
            AudioEffectTargetKind::Voice(id) => Ok(AudioVoice::of(id)),
            AudioEffectTargetKind::Bus(_) => Err(AudioError::InvalidParameter {
                name: "effect",
                reason: "belongs to a bus",
            }),
        }
    }

    fn position(&self, ctx: &ScriptCtx<'_>) -> Result<usize, AudioError> {
        read_owner!(self, ctx, |owner| owner.effect_position(*self).ok_or_else(stale))
    }

    fn latency_frames(&self, ctx: &ScriptCtx<'_>) -> Result<usize, AudioError> {
        read_owner!(self, ctx, |owner| owner.effect_latency_frames(*self).ok_or_else(stale))
    }

    fn kind(&self, ctx: &ScriptCtx<'_>) -> Result<AudioEffectKind, AudioError> {
        control(*self, ctx, |control| Ok(control.kind))
    }

    fn sidechain(&self, ctx: &ScriptCtx<'_>) -> Result<Option<AudioBusId>, AudioError> {
        control(*self, ctx, |control| Ok(control.sidechain))
    }

    fn bypass(&self, ctx: &ScriptCtx<'_>) -> Result<bool, AudioError> {
        control(*self, ctx, |control| Ok(control.bypass))
    }

    fn set_bypass(&self, ctx: &mut ScriptCtx<'_>, bypass: bool) -> Result<(), AudioError> {
        write_owner!(self, ctx, |owner| owner.set_effect_bypass(*self, bypass))
    }

    fn load_state(&self, ctx: &ScriptCtx<'_>) -> Result<AudioEffectLoadState, AudioError> {
        control(*self, ctx, |control| Ok(control.load_state.clone()))
    }

    fn load_error(&self, ctx: &ScriptCtx<'_>) -> Result<String, AudioError> {
        control(*self, ctx, |control| {
            Ok(match &control.load_state {
                AudioEffectLoadState::Failed(message) => message.to_string(),
                _ => String::new(),
            })
        })
    }

    fn set_impulse_response(&self, ctx: &mut ScriptCtx<'_>, clip: &AssetHandle<AudioClip>) -> Result<(), AudioError> {
        let clip = resolve_loaded_asset(clip, "impulse response")?;
        write_owner!(self, ctx, |owner| owner.set_impulse_response(*self, &clip))
    }

    fn parameters(&self, ctx: &ScriptCtx<'_>) -> Result<Vec<AudioEffectParameterId>, AudioError> {
        control(*self, ctx, |control| {
            Ok((0..control.parameters.len())
                .map(|index| effect_parameter(control.kind, index))
                .collect())
        })
    }

    fn find_parameter(&self, ctx: &ScriptCtx<'_>, name: &str) -> Result<Option<AudioEffectParameterId>, AudioError> {
        control(*self, ctx, |control| {
            let index = control.parameters.iter().position(|parameter| parameter.name == name);
            Ok(index.map(|index| effect_parameter(control.kind, index)))
        })
    }

    fn get_parameter_info(
        &self,
        ctx: &ScriptCtx<'_>,
        parameter: impl Into<AudioEffectParameterId>,
    ) -> Result<AudioEffectParameterInfo, AudioError> {
        control(*self, ctx, |control| {
            let index = parameter.into().index_on(control.kind)?;
            control.parameters.get(index).cloned().ok_or_else(mismatch)
        })
    }

    fn get_parameter(
        &self,
        ctx: &ScriptCtx<'_>,
        parameter: impl Into<AudioEffectParameterId>,
    ) -> Result<f32, AudioError> {
        let index = place(*self, ctx, parameter)?;
        read_owner!(self, ctx, |owner| owner
            .effect_param(*self, index)
            .and_then(|value| float_value(&value))
            .ok_or_else(mismatch))
    }

    fn set_parameter(
        &self,
        ctx: &mut ScriptCtx<'_>,
        parameter: impl Into<AudioEffectParameterId>,
        value: f32,
    ) -> Result<(), AudioError> {
        let index = place(*self, ctx, parameter)?;
        write_owner!(self, ctx, |owner| owner.set_effect_param(*self, index, value))
    }

    fn get_integer_parameter(
        &self,
        ctx: &ScriptCtx<'_>,
        parameter: impl Into<AudioEffectParameterId>,
    ) -> Result<i32, AudioError> {
        let index = place(*self, ctx, parameter)?;
        read_owner!(self, ctx, |owner| match owner.effect_param(*self, index) {
            Some(AudioEffectParameterValue::Integer(value)) => Ok(value),
            _ => Err(mismatch()),
        })
    }

    fn set_integer_parameter(
        &self,
        ctx: &mut ScriptCtx<'_>,
        parameter: impl Into<AudioEffectParameterId>,
        value: i32,
    ) -> Result<(), AudioError> {
        let index = place(*self, ctx, parameter)?;
        write_owner!(self, ctx, |owner| owner.set_effect_param(*self, index, value))
    }

    fn get_boolean_parameter(
        &self,
        ctx: &ScriptCtx<'_>,
        parameter: impl Into<AudioEffectParameterId>,
    ) -> Result<bool, AudioError> {
        let index = place(*self, ctx, parameter)?;
        read_owner!(self, ctx, |owner| match owner.effect_param(*self, index) {
            Some(AudioEffectParameterValue::Boolean(value)) => Ok(value),
            _ => Err(mismatch()),
        })
    }

    fn set_boolean_parameter(
        &self,
        ctx: &mut ScriptCtx<'_>,
        parameter: impl Into<AudioEffectParameterId>,
        value: bool,
    ) -> Result<(), AudioError> {
        let index = place(*self, ctx, parameter)?;
        write_owner!(self, ctx, |owner| owner.set_effect_param(*self, index, value))
    }

    fn get_data_parameter(
        &self,
        ctx: &ScriptCtx<'_>,
        parameter: impl Into<AudioEffectParameterId>,
        default_value: bool,
    ) -> Result<Vec<u8>, AudioError> {
        data(*self, ctx, parameter, default_value, <[u8]>::to_vec)
    }

    fn read_data_parameter(
        &self,
        ctx: &ScriptCtx<'_>,
        parameter: impl Into<AudioEffectParameterId>,
        destination: &mut [u8],
        default_value: bool,
    ) -> Result<usize, AudioError> {
        data(*self, ctx, parameter, default_value, |bytes| {
            if let Some(destination) = destination.get_mut(..bytes.len()) {
                destination.copy_from_slice(bytes);
            }
            bytes.len()
        })
    }

    fn set_data_parameter(
        &self,
        ctx: &mut ScriptCtx<'_>,
        parameter: impl Into<AudioEffectParameterId>,
        value: &[u8],
    ) -> Result<(), AudioError> {
        let index = place(*self, ctx, parameter)?;
        write_owner!(self, ctx, |owner| owner.set_effect_param(*self, index, value))
    }
}
