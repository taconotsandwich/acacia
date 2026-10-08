use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum EffectTarget {
    Bus(BusId),
    Voice(crate::VoiceId),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct EffectHandle {
    pub target: EffectTarget,
    /// Stable storage slot for this installation, independent of processing position.
    pub slot: usize,
    pub generation: u64,
}

impl AudioMixer {
    pub fn effect(&self, handle: EffectHandle) -> Option<&EffectControl> {
        let EffectTarget::Bus(bus) = handle.target else {
            return None;
        };
        let effect = self.bus(bus)?.effects.get(handle.slot)?.as_ref()?;
        (effect.generation == handle.generation).then_some(effect)
    }

    pub fn effect_handle(&self, bus: BusId, slot: usize) -> Option<EffectHandle> {
        let effect = self.bus(bus)?.effects.get(slot)?.as_ref()?;
        Some(EffectHandle {
            target: EffectTarget::Bus(bus),
            slot,
            generation: effect.generation,
        })
    }

    pub(super) fn validate_effect_handle(
        &self,
        handle: EffectHandle,
    ) -> Result<(BusId, usize), AudioError> {
        if self.effect(handle).is_none() {
            return Err(invalid(
                "effect",
                "effect handle is stale or belongs to another target",
            ));
        }
        match handle.target {
            EffectTarget::Bus(bus) => Ok((bus, handle.slot)),
            EffectTarget::Voice(_) => unreachable!("validated bus effect"),
        }
    }

    /// Zero-based processing position, independent of the handle's storage slot.
    pub fn effect_position(&self, handle: EffectHandle) -> Option<usize> {
        let (bus, slot) = self.validate_effect_handle(handle).ok()?;
        self.bus(bus)?.effect_order.position(slot)
    }

    /// Move to a zero-based position within the occupied chain. The handle,
    /// processor history, bypass, parameter bindings and meters are preserved.
    pub fn move_effect(&mut self, handle: EffectHandle, position: usize) -> Result<(), AudioError> {
        let (bus, slot) = self.validate_effect_handle(handle)?;
        let index = self.bus_index(bus)?;
        let mut order = self.buses[index].effect_order;
        order.move_to(slot, position)?;
        self.sender.send(AudioCommand::MoveEffect {
            target: handle.target,
            slot,
            position,
        })?;
        self.buses[index].effect_order = order;
        Ok(())
    }

    pub fn effect_count(&self, bus: BusId) -> Result<usize, AudioError> {
        let index = self.bus_index(bus)?;
        Ok(self.buses[index].effects.iter().flatten().count())
    }

    pub fn effect_kind(&self, handle: EffectHandle) -> Option<DspEffectKind> {
        self.effect(handle).map(|effect| effect.kind)
    }

    pub fn effect_param(
        &self,
        handle: EffectHandle,
        index: usize,
    ) -> Option<crate::dsp::DspValue<'_>> {
        self.effect(handle)?
            .values
            .get(index)
            .map(crate::PreparedDspValue::borrowed)
    }

    /// Start new cost windows for every bus and its effects. Signal meters and
    /// processor state are preserved; in-flight old measurements are discarded.
    pub fn reset_costs(&self) {
        for bus in &self.buses {
            bus.reset_cost();
            for effect in &bus.meter.effects {
                effect.cost.reset();
            }
        }
    }

    pub fn reset_effect_cost(&self, handle: EffectHandle) -> Result<(), AudioError> {
        let (bus, slot) = self.validate_effect_handle(handle)?;
        self.bus(bus).expect("validated bus").meter.effects[slot]
            .cost
            .reset();
        Ok(())
    }

    pub fn effect_cost(&self, handle: EffectHandle) -> Option<CpuCost> {
        let (bus, slot) = self.validate_effect_handle(handle).ok()?;
        self.bus(bus)?.effect_cost(slot)
    }

    /// Intrinsic processing delay in output frames, as reported by the
    /// latest rendered block, or the prepared effect before its first block.
    pub fn effect_latency_frames(&self, handle: EffectHandle) -> Option<usize> {
        let (bus, slot) = self.validate_effect_handle(handle).ok()?;
        let effect = self.effect(handle)?;
        Some(
            self.bus(bus)?.meter.effects[slot]
                .latency_frames()
                .unwrap_or(if effect.bypass {
                    0
                } else {
                    effect.latency_frames
                }),
        )
    }

    pub fn bus_effect_latency_frames(&self, bus: BusId) -> Option<usize> {
        let bus = self.bus(bus)?;
        Some(
            bus.effects
                .iter()
                .enumerate()
                .filter_map(|(slot, effect)| {
                    effect.as_ref().map(|effect| {
                        bus.meter.effects[slot]
                            .latency_frames()
                            .unwrap_or(if effect.bypass {
                                0
                            } else {
                                effect.latency_frames
                            })
                    })
                })
                .fold(0usize, usize::saturating_add),
        )
    }

    pub fn add_effect(
        &mut self,
        bus: BusId,
        config: &crate::DspEffectConfig,
    ) -> Result<EffectHandle, AudioError> {
        let slot = self.free_slot(bus)?;
        self.set_effect(bus, slot, Some(config))?;
        Ok(self.effect_handle(bus, slot).expect("installed effect"))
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
    ) -> Result<EffectHandle, AudioError> {
        self.build_custom_effect(bus, |frames, channels, rate| {
            Ok(build(frames, channels, rate))
        })
    }

    pub fn add_native_effect(
        &mut self,
        bus: BusId,
        factory: &crate::processor::NativeDspFactory,
    ) -> Result<EffectHandle, AudioError> {
        let memory = self.memory.clone();
        self.build_custom_effect(bus, |frames, channels, rate| {
            factory.create(frames, channels, rate, &memory)
        })
    }

    fn build_custom_effect(
        &mut self,
        bus: BusId,
        build: impl FnOnce(usize, usize, u32) -> Result<Box<dyn DspEffect>, AudioError>,
    ) -> Result<EffectHandle, AudioError> {
        let slot = self.free_slot(bus)?;
        let effect = build(
            self.resources.limits.max_frames,
            self.resources.limits.out_channels,
            self.resources.sample_rate,
        )?;
        crate::dsp::parameter::validate_effect(effect.as_ref())?;
        if effect.kind() != DspEffectKind::Custom {
            return Err(invalid(
                "effect",
                "a custom effect must report the Custom kind",
            ));
        }
        self.install_effect(bus, slot, Some(effect), None)?;
        Ok(self.effect_handle(bus, slot).expect("installed effect"))
    }

    fn free_slot(&self, bus: BusId) -> Result<usize, AudioError> {
        let index = self.bus_index(bus)?;
        self.buses[index]
            .effects
            .iter()
            .position(Option::is_none)
            .ok_or_else(|| invalid("effect", "bus has no free effect slots"))
    }

    pub fn remove_effect(&mut self, handle: EffectHandle) -> Result<(), AudioError> {
        let (bus, slot) = self.validate_effect_handle(handle)?;
        self.set_effect(bus, slot, None)
    }

    #[cfg(not(feature = "convolution"))]
    pub fn set_impulse_response(
        &mut self,
        _handle: EffectHandle,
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

#[cfg(test)]
#[path = "../../tests/mixer/effect_handles.rs"]
mod handle_tests;

#[cfg(test)]
#[path = "../../tests/mixer/latency.rs"]
mod latency_tests;
