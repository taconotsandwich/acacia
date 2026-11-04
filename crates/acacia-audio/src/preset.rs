use crate::dsp::chain::{EffectChain, MAX_EFFECTS};
use crate::mixer::control::EffectControl;
use crate::voice::routing::{MAX_VOICE_SENDS, update_send};
use crate::{AudioError, AudioMemory, AudioPreset, Modulator, VoiceSend};

pub(crate) mod effect;

pub(crate) trait PlayPresetOptions: std::borrow::Borrow<crate::PlayOptions> {
    fn preset_parameters(&self) -> Option<&[effect::PresetParameters]> {
        None
    }
    fn virtualization(&self) -> crate::event::VirtualSettings {
        Default::default()
    }
}

impl PlayPresetOptions for crate::PlayOptions {}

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
        mut prepare_effect: impl FnMut(
            usize,
            &crate::EffectPreset,
        ) -> Result<crate::dsp::chain::PreparedEffect, AudioError>,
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
            }
            prepared.modulators[slot] = *modulator;
        }
        validate_sends(&preset.sends)?;
        for send in &preset.sends {
            update_send(&mut prepared.sends, *send)?;
        }
        for (slot, preset) in preset.effects.iter().enumerate() {
            let effect = prepare_effect(slot, preset)?;
            let mut control = EffectControl::from_effect(effect.effect(), memory)?;
            control.bypass = preset.bypass;
            prepared.controls[slot] = Some(control);
            prepared.chain.install(slot, Some(effect));
            prepared.chain.bypass[slot] = preset.bypass;
        }
        for modulator in prepared.modulators.iter().flatten() {
            modulator.validate_custom_target(|slot| {
                let effect = prepared.chain.slots.get(slot)?.as_ref()?.effect();
                (effect.kind() == crate::DspEffectKind::Custom).then(|| effect.params())
            })?;
        }
        Ok(prepared)
    }
}

#[cfg(feature = "convolution")]
pub(crate) fn needs_assets(preset: &AudioPreset) -> bool {
    preset.effects.iter().any(|effect| {
        matches!(
            effect.effect.builtin(),
            Some(crate::DspEffectConfig::ConvolutionReverb { .. })
        )
    })
}

fn invalid(reason: &'static str) -> AudioError {
    AudioError::InvalidParameter {
        name: "audio preset",
        reason,
    }
}
