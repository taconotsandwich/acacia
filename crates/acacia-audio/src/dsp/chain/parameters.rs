use super::*;
use crate::voice::effect_modulation::{EffectModulationBlock, Modulators};

#[derive(Debug)]
struct ParameterState {
    base: Option<f32>,
    modulated: bool,
}

/// Processor and its control state, prepared together outside the callback.
#[derive(Debug)]
pub struct PreparedEffect {
    pub(crate) processor: Box<dyn DspEffect>,
    parameters: Box<[ParameterState]>,
}

impl PreparedEffect {
    pub fn new(processor: Box<dyn DspEffect>) -> Self {
        let parameters = (0..processor.params().len())
            .map(|index| ParameterState {
                base: processor.param(index).and_then(|value| value.float()),
                modulated: false,
            })
            .collect();
        Self {
            processor,
            parameters,
        }
    }

    pub fn effect(&self) -> &dyn DspEffect {
        self.processor.as_ref()
    }

    /// Return ownership on the control thread after a rejected installation.
    pub fn into_effect(self) -> Box<dyn DspEffect> {
        self.processor
    }

    pub(crate) fn sync_modulation(&mut self, slot: usize, modulators: &Modulators) {
        for (index, parameter) in self.parameters.iter_mut().enumerate() {
            let modulated = parameter.base.is_some()
                && crate::voice::effect_modulation::has_target(
                    modulators,
                    slot,
                    self.processor.kind(),
                    index,
                );
            if parameter.modulated
                && !modulated
                && let Some(value) = parameter.base
            {
                self.processor.set_param(index, value.into());
            }
            parameter.modulated = modulated;
        }
    }

    pub fn set_param(&mut self, index: usize, value: crate::dsp::DspValue<'_>) -> bool {
        let Some(parameter) = self.parameters.get_mut(index) else {
            return false;
        };
        if let Some(base) =
            crate::dsp::clamp_param(self.processor.params(), index, value.borrowed())
        {
            parameter.base = Some(base);
            if parameter.modulated {
                return true;
            }
        }
        self.processor.set_param(index, value)
    }

    pub(crate) fn process(
        &mut self,
        buffer: &mut [f32],
        frames: usize,
        channels: usize,
        rate: u32,
        modulation: Option<(usize, &EffectModulationBlock)>,
    ) {
        let Some((slot, block)) =
            modulation.filter(|_| self.parameters.iter().any(|p| p.modulated))
        else {
            self.processor.process(buffer, frames, channels, rate);
            return;
        };
        for (frame, samples) in buffer[..frames * channels]
            .chunks_exact_mut(channels)
            .enumerate()
        {
            for (index, parameter) in self
                .parameters
                .iter()
                .enumerate()
                .filter(|(_, p)| p.modulated)
            {
                let Some((min, max, _)) = self.processor.params()[index].float_bounds() else {
                    continue;
                };
                let delta = block.offset(slot, self.processor.kind(), index, frame);
                let value = (f64::from(parameter.base.expect("float modulation")) + delta)
                    .clamp(f64::from(min), f64::from(max)) as f32;
                if self.processor.param(index).and_then(|value| value.float()) != Some(value) {
                    self.processor.set_param(index, value.into());
                }
            }
            self.processor.process(samples, 1, channels, rate);
        }
    }

    pub(crate) fn tail_samples(&self, slot: usize, modulators: &Modulators) -> usize {
        let mut ranges = [crate::dsp::DspParamRange {
            index: 0,
            min: 0.0,
            max: 0.0,
        }; crate::dsp::MAX_DSP_PARAMETERS];
        let mut count = 0;
        for (index, parameter) in self
            .parameters
            .iter()
            .enumerate()
            .filter(|(_, p)| p.modulated)
        {
            let Some((min, max, _)) = self.processor.params()[index].float_bounds() else {
                continue;
            };
            let (low, high) = crate::voice::effect_modulation::bounds(
                modulators,
                slot,
                self.processor.kind(),
                index,
            );
            let base = f64::from(parameter.base.expect("float modulation"));
            ranges[count] = crate::dsp::DspParamRange {
                index,
                min: (base + low).clamp(f64::from(min), f64::from(max)) as f32,
                max: (base + high).clamp(f64::from(min), f64::from(max)) as f32,
            };
            count += 1;
        }
        self.processor.tail_samples_with_params(&ranges[..count])
    }
}
