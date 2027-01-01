use super::AudioEffectKind;
use super::params::*;
use acacia_audio_core::AudioError;

/// Which parameter of an effect a call means. The parameter enum of each
/// built-in effect, such as [`AudioGainParam`], converts to it. The parameters of
/// a custom effect are found by name on the effect itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AudioEffectParameterId {
    kind: AudioEffectKind,
    index: u16,
}

impl AudioEffectParameterId {
    pub(crate) const fn at(kind: AudioEffectKind, index: u16) -> Self {
        Self { kind, index }
    }

    /// The kind of effect that has this parameter.
    pub const fn kind(self) -> AudioEffectKind {
        self.kind
    }
}

/// How the engine numbers the parameters of an effect.
pub trait AudioEffectParameterIdInternal: Sized {
    /// The place in the parameter table of the effect.
    fn index(self) -> usize;

    /// [`Self::index`], for an effect of `kind`; an error for any other.
    fn index_on(self, kind: AudioEffectKind) -> Result<usize, AudioError>;

    /// The C ABI value. Zero names no parameter.
    fn code(self) -> u32;

    fn from_code(code: u32) -> Result<Self, AudioError>;
}

const fn invalid(reason: &'static str) -> AudioError {
    AudioError::InvalidParameter {
        name: "effect parameter",
        reason,
    }
}

impl AudioEffectParameterIdInternal for AudioEffectParameterId {
    fn index(self) -> usize {
        usize::from(self.index)
    }

    fn index_on(self, kind: AudioEffectKind) -> Result<usize, AudioError> {
        if self.kind == kind {
            Ok(self.index())
        } else {
            Err(invalid("belongs to another kind of effect"))
        }
    }

    fn code(self) -> u32 {
        (self.kind as u32 + 1) << 16 | u32::from(self.index)
    }

    fn from_code(code: u32) -> Result<Self, AudioError> {
        let kind = (code >> 16)
            .checked_sub(1)
            .and_then(|kind| u8::try_from(kind).ok())
            .ok_or(invalid("names no parameter"))?;
        Ok(Self {
            kind: AudioEffectKind::try_from(kind)?,
            index: code as u16,
        })
    }
}

macro_rules! parameter_ids {
    ($($kind:ident => $parameter:ident,)*) => {
        $(impl From<$parameter> for AudioEffectParameterId {
            fn from(parameter: $parameter) -> Self {
                Self { kind: AudioEffectKind::$kind, index: parameter as u16 }
            }
        })*
    };
}

parameter_ids! {
    LowPass => AudioLowPassParam,
    HighPass => AudioHighPassParam,
    BandPass => AudioBandPassParam,
    Notch => AudioNotchParam,
    LowShelf => AudioLowShelfParam,
    HighShelf => AudioHighShelfParam,
    Peaking => AudioPeakingParam,
    Gain => AudioGainParam,
    Pan => AudioPanParam,
    Delay => AudioDelayParam,
    Compressor => AudioCompressorParam,
    Limiter => AudioLimiterParam,
    Gate => AudioGateParam,
    Reverb => AudioReverbParam,
    ConvolutionReverb => AudioConvolutionReverbParam,
    Eq => AudioEqParam,
    Chorus => AudioChorusParam,
    Flanger => AudioFlangerParam,
    Phaser => AudioPhaserParam,
    Tremolo => AudioTremoloParam,
    Distortion => AudioDistortionParam,
    Bitcrusher => AudioBitcrusherParam,
    PitchShift => AudioPitchShiftParam,
    Normalize => AudioNormalizeParam,
    MultibandDynamics => AudioMultibandDynamicsParam,
    Harmonizer => AudioHarmonizerParam,
}

#[cfg(test)]
#[path = "../tests/effects/parameter_id.rs"]
mod tests;
