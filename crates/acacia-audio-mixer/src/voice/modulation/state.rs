use super::*;

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct RecordedModulator {
    pub definition: Modulator,
    pub seconds_bits: u64,
    pub phase_bits: u64,
    pub random_state: u64,
    pub random_value: f32,
    pub release: Option<(u64, f32)>,
    pub sidechain_level: f32,
    pub sidechain_rate: u32,
    pub attack_coefficient: f32,
    pub release_coefficient: f32,
}

impl ModulatorState {
    test_access! {
        pub(crate) fn snapshot(&self) -> RecordedModulator {
            let (level, rate, attack, release) = self.sidechain.snapshot();
            RecordedModulator {
                definition: self.definition,
                seconds_bits: self.seconds.to_bits(),
                phase_bits: self.phase.to_bits(),
                random_state: self.random_state,
                random_value: self.random_value,
                release: self
                    .release
                    .map(|(seconds, value)| (seconds.to_bits(), value)),
                sidechain_level: level,
                sidechain_rate: rate,
                attack_coefficient: attack,
                release_coefficient: release,
            }
        }
    }
}

impl RecordedModulator {
    test_access! {
        pub(crate) fn validate(&self) -> Result<(), acacia_audio_core::AudioError> {
            self.definition.validate()?;
            let seconds = f64::from_bits(self.seconds_bits);
            let phase = f64::from_bits(self.phase_bits);
            if !seconds.is_finite()
                || seconds < 0.0
                || !(0.0..1.0).contains(&phase)
                || !(0.0..1.0).contains(&self.random_value)
                || !self.sidechain_level.is_finite()
                || self.sidechain_level < 0.0
                || !(0.0..=1.0).contains(&self.attack_coefficient)
                || !(0.0..=1.0).contains(&self.release_coefficient)
                || self.release.is_some_and(|(start, value)| {
                    !matches!(self.definition.source, ModulatorSource::Ahdsr { .. })
                        || !(0.0..=seconds).contains(&f64::from_bits(start))
                        || !(0.0..=1.0).contains(&value)
                })
            {
                return Err(acacia_audio_core::AudioError::InvalidParameter {
                    name: "recorded modulator",
                    reason: "invalid phase, release or sidechain state",
                });
            }
            Ok(())
        }
    }

    pub(crate) fn prepare(self) -> Result<ModulatorState, acacia_audio_core::AudioError> {
        self.validate()?;
        Ok(ModulatorState {
            definition: self.definition,
            seconds: f64::from_bits(self.seconds_bits),
            phase: f64::from_bits(self.phase_bits),
            random_state: self.random_state,
            random_value: self.random_value,
            release: self
                .release
                .map(|(start, level)| (f64::from_bits(start), level)),
            sidechain: super::super::sidechain::SidechainEnvelope::restored(
                self.sidechain_level,
                self.sidechain_rate,
                self.attack_coefficient,
                self.release_coefficient,
            ),
        })
    }
}

#[cfg(test)]
#[path = "../../tests/voice/modulation_state.rs"]
mod tests;
