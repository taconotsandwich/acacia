use crate::AudioError;
use crate::dsp::chain::{EffectChain, EffectPreparation, MAX_EFFECTS, PreparedEffect};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordedEffect {
    pub preparation: EffectPreparation,
    pub parameters: Vec<f32>,
    pub reload: bool,
}

#[derive(Serialize)]
pub(super) struct BorrowedEffect<'a> {
    preparation: &'a EffectPreparation,
    parameters: Vec<f32>,
    reload: bool,
}

impl<'a> BorrowedEffect<'a> {
    pub(super) fn capture(effect: &'a PreparedEffect) -> Option<Self> {
        if effect.processed || effect.has_automation() {
            return None;
        }
        let preparation = effect.preparation.as_deref()?;
        let parameters = (0..effect.effect().params().len())
            .map(|index| effect.effect().param(index)?.float())
            .collect::<Option<Vec<_>>>()?;
        Some(Self {
            preparation,
            parameters,
            reload: effect.reload,
        })
    }
}

impl RecordedEffect {
    pub(super) fn validate(&self) -> Result<(), AudioError> {
        self.preparation.validate()?;
        let params = self.preparation.config.kind().params();
        if self.parameters.len() != params.len()
            || self.parameters.iter().any(|value| !value.is_finite())
            || (self.reload
                && self.preparation.config.kind() != crate::DspEffectKind::ConvolutionReverb)
        {
            return Err(super::replay::invalid("invalid recorded effect parameters"));
        }
        Ok(())
    }

    pub(super) fn prepare(self) -> Result<PreparedEffect, AudioError> {
        self.validate()?;
        let mut effect = self.preparation.build()?;
        for (index, value) in self.parameters.into_iter().enumerate() {
            if !effect.set_param(index, value.into()) {
                return Err(super::replay::invalid(
                    "effect rejected a recorded parameter",
                ));
            }
        }
        effect.reload = self.reload;
        Ok(effect)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordedEffectChain {
    pub slots: [Option<RecordedEffect>; MAX_EFFECTS],
    pub order: Vec<usize>,
    pub bypass: [bool; MAX_EFFECTS],
}

#[derive(Serialize)]
pub(super) struct BorrowedEffectChain<'a> {
    slots: [Option<BorrowedEffect<'a>>; MAX_EFFECTS],
    order: &'a [usize],
    bypass: [bool; MAX_EFFECTS],
}

impl<'a> BorrowedEffectChain<'a> {
    pub(super) fn capture(chain: &'a EffectChain) -> Option<Self> {
        let mut slots = std::array::from_fn(|_| None);
        for (destination, effect) in slots.iter_mut().zip(&chain.slots) {
            if let Some(effect) = effect {
                *destination = Some(BorrowedEffect::capture(effect)?);
            }
        }
        Some(Self {
            slots,
            order: chain.order.slots(),
            bypass: chain.bypass,
        })
    }
}

impl RecordedEffectChain {
    pub(super) fn validate(&self) -> Result<(), AudioError> {
        let mut seen = [false; MAX_EFFECTS];
        for &slot in &self.order {
            if slot >= MAX_EFFECTS || seen[slot] || self.slots[slot].is_none() {
                return Err(super::replay::invalid("invalid recorded effect order"));
            }
            seen[slot] = true;
        }
        for (slot, effect) in self.slots.iter().enumerate() {
            if effect.is_some() != seen[slot] {
                return Err(super::replay::invalid(
                    "effect order omits an occupied slot",
                ));
            }
            if let Some(effect) = effect {
                effect.validate()?;
            }
        }
        Ok(())
    }

    pub(super) fn prepare(self) -> Result<EffectChain, AudioError> {
        self.validate()?;
        let mut chain = EffectChain::default();
        for (slot, effect) in self.slots.into_iter().enumerate() {
            if let Some(effect) = effect {
                chain.install(slot, Some(effect.prepare()?));
            }
        }
        for (position, slot) in self.order.into_iter().enumerate() {
            chain.order.move_to(slot, position)?;
        }
        chain.bypass = self.bypass;
        Ok(chain)
    }
}
