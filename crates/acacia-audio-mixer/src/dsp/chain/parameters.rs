use super::*;

use acacia_audio_voice::voice::effect_modulation::Modulators;

use acacia_audio_voice::voice::modulation::block::ModulationBlock;

use acacia_audio_core::memory::buffer::DspBuffer;
use acacia_audio_core::{AudioError, AudioMemory};
use acacia_audio_effects::DspSidechainInternal;

#[derive(Debug)]
pub(super) struct ParameterState {
    base: Option<f32>,
    modulated: bool,
    curve: acacia_audio_clock::AutomationCurve,
}

/// Processor and its control state, prepared together outside the callback.
#[derive(Debug)]
pub struct PreparedEffect {
    #[cfg(feature = "test-support")]
    pub processor: Box<dyn DspEffect>,
    #[cfg(not(feature = "test-support"))]
    pub(crate) processor: Box<dyn DspEffect>,
    pub(super) parameters: DspBuffer<ParameterState>,
    pub(crate) reload: bool,
    #[cfg(feature = "test-support")]
    pub preparation: Option<super::preparation::RetainedPreparation>,
    #[cfg(not(feature = "test-support"))]
    pub(crate) preparation: Option<super::preparation::RetainedPreparation>,
    #[cfg(feature = "test-support")]
    pub processed: bool,
    #[cfg(not(feature = "test-support"))]
    pub(crate) processed: bool,
}

impl PreparedEffect {
    pub fn new(processor: Box<dyn DspEffect>, memory: &AudioMemory) -> Result<Self, AudioError> {
        let parameters = DspBuffer::try_from_fn(processor.params().len(), memory, |index| {
            Ok(ParameterState {
                base: processor.param(index).and_then(|value| value.float()),
                modulated: false,
                curve: Default::default(),
            })
        })?;
        Ok(Self {
            processor,
            parameters,
            reload: false,
            preparation: None,
            processed: false,
        })
    }

    pub fn effect(&self) -> &dyn DspEffect {
        self.processor.as_ref()
    }

    pub(crate) fn parameter_states(
        &self,
    ) -> impl Iterator<Item = (Option<f32>, bool, &acacia_audio_clock::AutomationCurve)> {
        self.parameters
            .iter()
            .map(|parameter| (parameter.base, parameter.modulated, &parameter.curve))
    }

    pub(crate) fn restore_parameter_state(
        &mut self,
        index: usize,
        base: f32,
        modulated: bool,
        curve: acacia_audio_clock::AutomationCurve,
    ) {
        self.parameters[index] = ParameterState {
            base: Some(base),
            modulated,
            curve,
        };
    }

    /// Return ownership on the control thread after a rejected installation.
    pub fn into_effect(self) -> Box<dyn DspEffect> {
        self.processor
    }

    pub(super) fn preserves_identity_of(&self, previous: &Self) -> bool {
        self.reload
            && self.processor.kind() == previous.processor.kind()
            && self.processor.params() == previous.processor.params()
    }

    pub(super) fn inherit_automation(&mut self, previous: &mut Self) {
        if self.preserves_identity_of(previous) {
            for (next, previous) in self.parameters.iter_mut().zip(&mut previous.parameters) {
                std::mem::swap(&mut next.curve, &mut previous.curve);
            }
        }
        self.reload = false;
    }
    test_access! {

        pub(crate) fn replace_automation(&mut self, index: usize, curve: &mut acacia_audio_clock::AutomationCurve) {
            if let Some(parameter) = self.parameters.get_mut(index) {
                std::mem::swap(&mut parameter.curve, curve);
                if parameter.curve.bounds().is_none()
                    && !parameter.modulated
                    && let Some(value) = parameter.base
                {
                    self.processor.set_param(index, value.into());
                }
            }
        }
    }

    pub(super) fn disable_automation(&mut self) {
        for (index, parameter) in self.parameters.iter_mut().enumerate() {
            parameter.curve.disable();
            if !parameter.modulated
                && let Some(value) = parameter.base
            {
                self.processor.set_param(index, value.into());
            }
        }
    }

    pub(crate) fn sync_modulation(&mut self, slot: usize, modulators: &Modulators) {
        for (index, parameter) in self.parameters.iter_mut().enumerate() {
            let modulated = parameter.base.is_some()
                && acacia_audio_voice::voice::effect_modulation::has_target(
                    modulators,
                    slot,
                    self.processor.kind(),
                    index,
                );
            if parameter.modulated
                && !modulated
                && parameter.curve.bounds().is_none()
                && let Some(value) = parameter.base
            {
                self.processor.set_param(index, value.into());
            }
            parameter.modulated = modulated;
        }
    }

    pub fn set_param(
        &mut self,
        index: usize,
        value: acacia_audio_effects::dsp::DspValue<'_>,
    ) -> bool {
        let Some(parameter) = self.parameters.get_mut(index) else {
            return false;
        };
        if let Some(base) =
            acacia_audio_effects::dsp::clamp_param(self.processor.params(), index, value.borrowed())
        {
            parameter.base = Some(base);
            if parameter.modulated || parameter.curve.bounds().is_some() {
                return true;
            }
        }
        self.processor.set_param(index, value)
    }
    test_access! {

        pub(crate) fn process(
            &mut self,
            buffer: &mut [f32],
            block: ProcessBlock,
            modulation: Option<(usize, &ModulationBlock)>,
            sidechain: Option<acacia_audio_effects::DspSidechain<'_>>,
        ) {
            self.processed = true;
            let ProcessBlock {
                frames,
                channels,
                sample_rate: rate,
                dsp_sample,
            } = block;
            if !self
                .parameters
                .iter()
                .any(|p| p.curve.bounds().is_some() || (modulation.is_some() && p.modulated))
            {
                self.processor
                    .process(buffer, frames, channels, rate, sidechain);
                return;
            }
            for (frame, samples) in buffer[..frames * channels]
                .chunks_exact_mut(channels)
                .enumerate()
            {
                for (index, parameter) in self
                    .parameters
                    .iter()
                    .enumerate()
                    .filter(|(_, p)| p.curve.bounds().is_some() || p.modulated)
                {
                    let Some((min, max, _)) = self.processor.params()[index].float_bounds() else {
                        continue;
                    };
                    let base = parameter
                        .curve
                        .value_at(dsp_sample.saturating_add(frame as u64))
                        .or(parameter.base)
                        .expect("float automation or modulation");
                    let value = modulation
                        .map_or(f64::from(base), |(slot, block)| {
                            block.apply_effect(slot, self.processor.kind(), index, frame, base)
                        })
                        .clamp(f64::from(min), f64::from(max)) as f32;
                    if self.processor.param(index).and_then(|value| value.float()) != Some(value) {
                        self.processor.set_param(index, value.into());
                    }
                }
                self.processor.process(
                    samples,
                    1,
                    channels,
                    rate,
                    sidechain.map(|input| input.at(frame)),
                );
            }
        }
    }

    pub(crate) fn tail_samples(&self, slot: usize, modulators: &Modulators) -> usize {
        let mut ranges = [acacia_audio_effects::dsp::DspParamRange {
            index: 0,
            min: 0.0,
            max: 0.0,
        }; acacia_audio_effects::dsp::MAX_DSP_PARAMETERS];
        let mut count = 0;
        for (index, parameter) in self
            .parameters
            .iter()
            .enumerate()
            .filter(|(_, p)| p.modulated || p.curve.bounds().is_some())
        {
            let Some((min, max, _)) = self.processor.params()[index].float_bounds() else {
                continue;
            };
            let base = parameter.base.expect("float automation or modulation");
            let (low, high) = acacia_audio_voice::voice::effect_modulation::bounds(
                modulators,
                slot,
                self.processor.kind(),
                index,
                parameter.curve.bounds().unwrap_or((base, base)),
            );
            ranges[count] = acacia_audio_effects::dsp::DspParamRange {
                index,
                min: low.clamp(f64::from(min), f64::from(max)) as f32,
                max: high.clamp(f64::from(min), f64::from(max)) as f32,
            };
            count += 1;
        }
        self.processor.tail_samples_with_params(&ranges[..count])
    }
}

pub trait PreparedEffectInternal: Sized {
    #[cfg(feature = "convolution")]
    fn reload(self) -> Self;
}

impl PreparedEffectInternal for PreparedEffect {
    #[cfg(feature = "convolution")]
    fn reload(mut self) -> Self {
        self.reload = true;
        self
    }
}
