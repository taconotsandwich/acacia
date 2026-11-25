use acacia_audio_clock::{AutomationCurve, AutomationPoint};
use acacia_audio_core::AudioError;
use acacia_audio_effects::MAX_EFFECTS;
use acacia_audio_mixer::dsp::chain::EffectChainInternal;
use acacia_audio_mixer::dsp::chain::{EffectChain, EffectPreparation, PreparedEffect};
use serde::{Deserialize, Serialize};
use serde::{Serializer, ser::SerializeSeq};

use acacia_audio_mixer::processor_snapshot as snapshot;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordedEffectParameter<P = Vec<AutomationPoint>> {
    pub base: f32,
    pub modulated: bool,
    pub automation: P,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordedEffect {
    pub preparation: EffectPreparation,
    pub parameters: Vec<f32>,
    pub controls: Vec<RecordedEffectParameter>,
    pub reload: bool,
    pub sidechain: Option<acacia_audio_core::BusId>,
    pub snapshot: Option<Vec<u8>>,
}
test_access! {

#[derive(Serialize)]
pub(super) struct BorrowedEffect<'a> {
    preparation: &'a EffectPreparation,
    parameters: Parameters<'a>,
    controls: Controls<'a>,
    reload: bool,
    sidechain: Option<acacia_audio_core::BusId>,
    snapshot: Option<snapshot::BorrowedSnapshot<'a>>,
}
}

impl<'a> BorrowedEffect<'a> {
    test_access! {
        pub(super) fn capture(effect: &'a PreparedEffect) -> Option<Self> {
            let snapshot = effect
                .processed
                .then(|| snapshot::BorrowedSnapshot::new(effect.effect()))
                .transpose()
                .ok()?;
            let preparation = effect.preparation.as_deref()?;
            for index in 0..effect.effect().params().len() {
                effect.effect().param(index)?.float()?;
            }
            for (base, _, _) in effect.parameter_states() {
                base?;
            }
            Some(Self {
                preparation,
                parameters: Parameters(effect),
                controls: Controls(effect),
                reload: effect.reload,
                sidechain: effect.effect().sidechain(),
                snapshot,
            })
        }
    }
}

struct Parameters<'a>(&'a PreparedEffect);
struct Controls<'a>(&'a PreparedEffect);

impl Serialize for Parameters<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let count = self.0.effect().params().len();
        let mut sequence = serializer.serialize_seq(Some(count))?;
        for index in 0..count {
            let value = self
                .0
                .effect()
                .param(index)
                .and_then(|value| value.float())
                .ok_or_else(|| serde::ser::Error::custom("effect parameter is not a float"))?;
            sequence.serialize_element(&value)?;
        }
        sequence.end()
    }
}

impl Serialize for Controls<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut sequence = serializer.serialize_seq(Some(self.0.effect().params().len()))?;
        for (base, modulated, curve) in self.0.parameter_states() {
            let base =
                base.ok_or_else(|| serde::ser::Error::custom("effect control is not a float"))?;
            sequence.serialize_element(&RecordedEffectParameter {
                base,
                modulated,
                automation: curve.points(),
            })?;
        }
        sequence.end()
    }
}

impl RecordedEffect {
    test_access! {
        pub(super) fn validate(&self) -> Result<(), AudioError> {
            self.preparation.validate()?;
            let params = self.preparation.config.kind().params();
            if (self.sidechain.is_some()
                && self.preparation.config.kind() != acacia_audio_effects::DspEffectKind::MultibandDynamics)
                || self.parameters.len() != params.len()
                || self.controls.len() != params.len()
                || self.parameters.iter().any(|value| !value.is_finite())
                || (self.reload
                    && self.preparation.config.kind() != acacia_audio_effects::DspEffectKind::ConvolutionReverb)
            {
                return Err(super::replay::invalid("invalid recorded effect parameters"));
            }
            for (control, param) in self.controls.iter().zip(params) {
                let Some((min, max, _)) = param.float_bounds() else {
                    return Err(super::replay::invalid("invalid recorded effect control"));
                };
                if !control.base.is_finite() || !(min..=max).contains(&control.base) {
                    return Err(super::replay::invalid("invalid recorded effect base value"));
                }
                AutomationCurve::validate_points(&control.automation)?;
            }
            Ok(())
        }
    }

    test_access! {

        pub(super) fn prepare(
            self,
            memory: &acacia_audio_core::AudioMemory,
        ) -> Result<PreparedEffect, AudioError> {
            self.validate()?;
            let mut effect = self.preparation.build(memory)?;
            if effect.processor.kind() == acacia_audio_effects::DspEffectKind::MultibandDynamics
                && !effect.processor.set_sidechain(self.sidechain)
            {
                return Err(super::replay::invalid(
                    "effect rejected its recorded sidechain",
                ));
            }
            for (index, value) in self.parameters.iter().copied().enumerate() {
                if !effect.set_param(index, value.into()) {
                    return Err(super::replay::invalid(
                        "effect rejected a recorded parameter",
                    ));
                }
            }
            for (index, control) in self.controls.into_iter().enumerate() {
                effect.restore_parameter_state(
                    index,
                    control.base,
                    control.modulated,
                    AutomationCurve::new(&control.automation, memory)?,
                );
            }
            if let Some(snapshot) = self.snapshot {
                effect.processor.restore_snapshot(&snapshot).map_err(|_| {
                    super::replay::invalid("invalid or unsupported recorded processor state")
                })?;
                if self.parameters.iter().enumerate().any(|(index, value)| {
                    effect.effect().param(index).and_then(|value| value.float()) != Some(*value)
                }) {
                    return Err(super::replay::invalid(
                        "processor snapshot parameters disagree",
                    ));
                }
                effect.processed = true;
            }
            if effect.effect().sidechain() != self.sidechain {
                return Err(super::replay::invalid(
                    "processor snapshot sidechain disagrees",
                ));
            }
            effect.reload = self.reload;
            Ok(effect)
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordedEffectChain {
    pub slots: [Option<RecordedEffect>; MAX_EFFECTS],
    pub order: Vec<usize>,
    pub bypass: [bool; MAX_EFFECTS],
}
test_access! {

#[derive(Serialize)]
pub(crate) struct BorrowedEffectChain<'a> {
    slots: [Option<BorrowedEffect<'a>>; MAX_EFFECTS],
    order: &'a [usize],
    bypass: [bool; MAX_EFFECTS],
}
}

impl<'a> BorrowedEffectChain<'a> {
    test_access! {
        pub(crate) fn capture(chain: &'a EffectChain) -> Option<Self> {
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
}

impl RecordedEffectChain {
    test_access! {
        pub(crate) fn validate(&self) -> Result<(), AudioError> {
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
    }

    test_access! {

        pub(crate) fn prepare(
            self,
            memory: &acacia_audio_core::AudioMemory,
        ) -> Result<EffectChain, AudioError> {
            self.validate()?;
            let mut chain = EffectChain::default();
            for (slot, effect) in self.slots.into_iter().enumerate() {
                if let Some(effect) = effect {
                    chain.install(slot, Some(effect.prepare(memory)?));
                }
            }
            for (position, slot) in self.order.into_iter().enumerate() {
                chain.order.move_to(slot, position)?;
            }
            chain.bypass = self.bypass;
            Ok(chain)
        }
    }
}
