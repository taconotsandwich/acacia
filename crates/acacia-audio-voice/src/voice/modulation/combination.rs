use super::{AudioModulationTarget, MAX_MODULATORS, ModulatorState};
use serde::{Deserialize, Serialize};

/// Applied in ascending slot order, after base values and clock automation.
/// Replacement discards earlier contributions; addition and multiplication
/// act on the current value. Each operation saturates to finite f32 range;
/// the target's physical range is applied after all slots.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
#[non_exhaustive]
pub enum AudioModulationCombination {
    Multiply,
    Add,
    Replace,
}

/// How the mixer combines a signal with the value it moves.
pub trait ModulationCombinationInternal: Copy {
    /// `base` combined with `source`, saturated to finite f32 range.
    fn apply(self, base: f64, source: f64) -> f64;

    /// The range of `apply` over the corners of both ranges.
    fn bounds(self, base: (f64, f64), source: (f64, f64)) -> (f64, f64);
}

impl ModulationCombinationInternal for AudioModulationCombination {
    fn apply(self, base: f64, source: f64) -> f64 {
        let value = match self {
            Self::Multiply => base * source,
            Self::Add => base + source,
            Self::Replace => source,
        };
        value.clamp(-f64::from(f32::MAX), f64::from(f32::MAX))
    }

    fn bounds(self, base: (f64, f64), source: (f64, f64)) -> (f64, f64) {
        let values = [
            self.apply(base.0, source.0),
            self.apply(base.0, source.1),
            self.apply(base.1, source.0),
            self.apply(base.1, source.1),
        ];
        (
            values.into_iter().fold(f64::INFINITY, f64::min),
            values.into_iter().fold(f64::NEG_INFINITY, f64::max),
        )
    }
}
pub fn evaluate(
    modulators: &mut [Option<ModulatorState>; MAX_MODULATORS],
    target: AudioModulationTarget,
    base: f64,
    rate: u32,
    inputs: &crate::voice::sidechain::SidechainInputs,
    frame: usize,
) -> f64 {
    modulators
        .iter_mut()
        .enumerate()
        .filter_map(|(slot, m)| m.as_mut().map(|m| (slot, m)))
        .filter(|(_, m)| m.target() == target)
        .fold(base, |value, (slot, m)| {
            m.combination()
                .apply(value, f64::from(m.next(rate, inputs.level(slot, frame))))
        })
}
