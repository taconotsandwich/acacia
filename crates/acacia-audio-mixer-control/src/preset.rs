use crate::control::EffectControl;
use acacia_audio_core::{AudioError, AudioMemory};
use acacia_audio_effects::MAX_EFFECTS;
use acacia_audio_mixer::effects::chain::EffectChain;
use acacia_audio_mixer::effects::chain::EffectChainInternal;
use acacia_audio_voice::voice::modulation::ModulatorInternal;
use acacia_audio_voice::voice::routing::{MAX_VOICE_SENDS, update_send};
use acacia_audio_voice::{voice::modulation::AudioModulator, voice::preset::AudioPreset, voice::routing::VoiceSend};

pub trait PlayPresetOptions: std::borrow::Borrow<acacia_audio_mixer::state::options::AudioPlayOptions> {
    fn preset(&self) -> Option<&AudioPreset> {
        None
    }
    fn preset_parameters(&self) -> Option<&[acacia_audio_source_graph::PresetParameters]> {
        None
    }
    fn virtualization(&self) -> acacia_audio_mixer::event::virtual_behavior::VirtualSettings {
        Default::default()
    }
}

impl PlayPresetOptions for acacia_audio_mixer::state::options::AudioPlayOptions {}

/// Play options paired with an engine-owned initial voice preset.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PresetPlayOptions {
    pub options: acacia_audio_mixer::state::options::AudioPlayOptions,
    pub preset: Option<AudioPreset>,
}

impl std::borrow::Borrow<acacia_audio_mixer::state::options::AudioPlayOptions> for PresetPlayOptions {
    fn borrow(&self) -> &acacia_audio_mixer::state::options::AudioPlayOptions {
        &self.options
    }
}

impl PlayPresetOptions for PresetPlayOptions {
    fn preset(&self) -> Option<&AudioPreset> {
        self.preset.as_ref()
    }
}

#[cfg(feature = "convolution")]
pub mod assets;
pub struct PreparedPreset {
    pub modulators: [Option<AudioModulator>; acacia_audio_voice::voice::modulation::MAX_MODULATORS],
    pub chain: EffectChain,
    pub controls: [Option<EffectControl>; MAX_EFFECTS],
    pub sends: [Option<VoiceSend>; MAX_VOICE_SENDS],
}

impl Default for PreparedPreset {
    fn default() -> Self {
        Self {
            modulators: [None; acacia_audio_voice::voice::modulation::MAX_MODULATORS],
            chain: EffectChain::default(),
            controls: std::array::from_fn(|_| None),
            sends: [None; MAX_VOICE_SENDS],
        }
    }
}

impl PreparedPreset {
    pub fn new(
        preset: &AudioPreset,
        mut prepare_effect: impl FnMut(
            usize,
            &acacia_audio_voice::voice::preset::AudioEffectPreset,
        ) -> Result<acacia_audio_mixer::effects::chain::PreparedEffect, AudioError>,
        memory: &AudioMemory,
        mut validate_modulator: impl FnMut(&AudioModulator) -> Result<(), AudioError>,
        validate_sends: impl FnOnce(&[VoiceSend]) -> Result<(), AudioError>,
    ) -> Result<Self, AudioError> {
        if preset.effects.len() > MAX_EFFECTS
            || preset.sends.len() > MAX_VOICE_SENDS
            || preset.modulators.len() > acacia_audio_voice::voice::modulation::MAX_MODULATORS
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
            prepared.chain.bypass_mut()[slot] = preset.bypass;
        }
        for modulator in prepared.modulators.iter().flatten() {
            modulator.validate_custom_target(|slot| {
                let effect = prepared.chain.slots().get(slot)?.as_ref()?.effect();
                (effect.kind() == acacia_audio_effects::effects::AudioEffectKind::Custom).then(|| effect.params())
            })?;
        }
        Ok(prepared)
    }
}
#[cfg(feature = "convolution")]
pub fn needs_assets(preset: &AudioPreset) -> bool {
    preset.effects.iter().any(|effect| {
        matches!(
            effect.effect.builtin(),
            Some(acacia_audio_effects::effects::AudioEffectConfig::ConvolutionReverb { .. })
        )
    })
}

fn invalid(reason: &'static str) -> AudioError {
    AudioError::InvalidParameter {
        name: "audio preset",
        reason,
    }
}
