use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct EffectSlot {
    pub bus: BusId,
    pub slot: usize,
}

impl AudioMixer {
    pub fn effect(&self, handle: EffectSlot) -> Option<&EffectControl> {
        self.bus(handle.bus)?.effects.get(handle.slot)?.as_ref()
    }

    pub fn effect_count(&self, bus: BusId) -> Result<usize, AudioError> {
        let index = self.bus_index(bus)?;
        Ok(self.buses[index].effects.iter().flatten().count())
    }

    pub fn effect_kind(&self, handle: EffectSlot) -> Option<DspEffectKind> {
        self.effect(handle).map(|effect| effect.kind)
    }

    pub fn effect_param(&self, handle: EffectSlot, index: usize) -> Option<f32> {
        self.effect(handle)?.values.get(index).copied()
    }

    pub fn add_effect(
        &mut self,
        bus: BusId,
        config: &crate::DspEffectConfig,
    ) -> Result<EffectSlot, AudioError> {
        let index = self.bus_index(bus)?;
        let slot = self.buses[index]
            .effects
            .iter()
            .position(Option::is_none)
            .ok_or_else(|| invalid("effect", "bus has no free effect slots"))?;
        self.set_effect(bus, slot, Some(config))?;
        Ok(EffectSlot { bus, slot })
    }

    pub fn remove_effect(&mut self, handle: EffectSlot) -> Result<(), AudioError> {
        if self.effect(handle).is_none() {
            return Err(invalid("effect", "no effect in slot"));
        }
        self.set_effect(handle.bus, handle.slot, None)
    }

    #[cfg(not(feature = "convolution"))]
    pub fn set_impulse_response(
        &mut self,
        _handle: EffectSlot,
        _clip: &crate::AudioClip,
    ) -> Result<(), AudioError> {
        Err(AudioError::UnsupportedFormat(
            "convolution support is disabled".into(),
        ))
    }
}
