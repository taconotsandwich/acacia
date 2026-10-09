use crate::dsp::chain::{EffectChain, MAX_EFFECTS, PreparedEffect};
use crate::mixer::control::EffectControl;
use crate::voice::routing::{MAX_VOICE_SENDS, update_send};
use crate::{AudioError, AudioMemory, AudioPreset, Modulator, RenderLimits, VoiceSend};

#[cfg(feature = "convolution")]
pub(crate) mod assets;

pub(crate) struct PreparedPreset {
    pub modulators: [Option<Modulator>; crate::MAX_MODULATORS],
    pub chain: EffectChain,
    pub controls: [Option<EffectControl>; MAX_EFFECTS],
    pub sends: [Option<VoiceSend>; MAX_VOICE_SENDS],
}

impl Default for PreparedPreset {
    fn default() -> Self {
        Self {
            modulators: [None; crate::MAX_MODULATORS],
            chain: EffectChain::default(),
            controls: std::array::from_fn(|_| None),
            sends: [None; MAX_VOICE_SENDS],
        }
    }
}

impl PreparedPreset {
    pub(crate) fn new(
        preset: &AudioPreset,
        limits: RenderLimits,
        rate: u32,
        memory: &AudioMemory,
        mut validate_modulator: impl FnMut(&Modulator) -> Result<(), AudioError>,
        validate_sends: impl FnOnce(&[VoiceSend]) -> Result<(), AudioError>,
    ) -> Result<Self, AudioError> {
        if preset.effects.len() > MAX_EFFECTS
            || preset.sends.len() > MAX_VOICE_SENDS
            || preset.modulators.len() > crate::MAX_MODULATORS
        {
            return Err(invalid(
                "at most eight effects, eight sends and eight modulators are supported",
            ));
        }
        let mut prepared = Self::default();
        for (slot, modulator) in preset.modulators.iter().enumerate() {
            if let Some(modulator) = modulator {
                validate_modulator(modulator)?;
                modulator.validate_custom_target(|_| None)?;
            }
            prepared.modulators[slot] = *modulator;
        }
        validate_sends(&preset.sends)?;
        for send in &preset.sends {
            update_send(&mut prepared.sends, *send)?;
        }
        for (slot, preset) in preset.effects.iter().enumerate() {
            let values = preset.parameter_values()?;
            let mut effect = PreparedEffect::from_config(&preset.effect, limits, rate, memory)?;
            for (index, value) in values.into_iter().enumerate() {
                if !effect.set_param(index, value.into()) {
                    return Err(invalid("prepared effect rejected preset parameters"));
                }
            }
            let mut control = EffectControl::from_effect(effect.effect(), memory)?;
            control.bypass = preset.bypass;
            prepared.controls[slot] = Some(control);
            prepared.chain.install(slot, Some(effect));
            prepared.chain.bypass[slot] = preset.bypass;
        }
        Ok(prepared)
    }
}

#[cfg(feature = "convolution")]
pub(crate) fn needs_assets(preset: &AudioPreset) -> bool {
    preset.effects.iter().any(|effect| {
        matches!(
            effect.effect,
            crate::DspEffectConfig::ConvolutionReverb { .. }
        )
    })
}

fn invalid(reason: &'static str) -> AudioError {
    AudioError::InvalidParameter {
        name: "audio preset",
        reason,
    }
}
