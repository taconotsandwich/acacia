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

    pub fn effect_cost(&self, handle: EffectSlot) -> Option<CpuCost> {
        self.bus(handle.bus)?.effect_cost(handle.slot)
    }

    pub fn add_effect(
        &mut self,
        bus: BusId,
        config: &crate::DspEffectConfig,
    ) -> Result<EffectSlot, AudioError> {
        let slot = self.free_slot(bus)?;
        self.set_effect(bus, slot, Some(config))?;
        Ok(EffectSlot { bus, slot })
    }

    /// Insert an effect of the game's own in the first free slot of the bus.
    /// `build` receives the block size, the output channel count and the
    /// sample rate of the live output, the arguments a built-in effect is
    /// built with, so the effect allocates every buffer there and never on
    /// the render thread. The effect reports `DspEffectKind::Custom`; its
    /// parameter table drives `set_effect_param` and snapshot overrides as
    /// a built-in table does, and removal and bypass work as for any slot.
    pub fn add_custom_effect(
        &mut self,
        bus: BusId,
        build: impl FnOnce(usize, usize, u32) -> Box<dyn DspEffect>,
    ) -> Result<EffectSlot, AudioError> {
        let slot = self.free_slot(bus)?;
        let effect = build(
            self.resources.limits.max_frames,
            self.resources.limits.out_channels,
            self.resources.sample_rate,
        );
        if effect.kind() != DspEffectKind::Custom {
            return Err(invalid(
                "effect",
                "a custom effect must report the Custom kind",
            ));
        }
        self.install_effect(bus, slot, Some(effect), None)?;
        Ok(EffectSlot { bus, slot })
    }

    fn free_slot(&self, bus: BusId) -> Result<usize, AudioError> {
        let index = self.bus_index(bus)?;
        self.buses[index]
            .effects
            .iter()
            .position(Option::is_none)
            .ok_or_else(|| invalid("effect", "bus has no free effect slots"))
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

#[cfg(test)]
#[path = "../../tests/mixer/custom_effect.rs"]
mod tests;
