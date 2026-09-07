use super::*;
use crate::config::SendTap;
use crate::dsp::DspEffectConfig;
use crate::mixer::topology::{BusSend, SidechainDuck};

impl AudioMixer {
    pub fn set_effect(
        &mut self,
        bus: BusId,
        slot: usize,
        config: Option<&DspEffectConfig>,
    ) -> Result<(), AudioError> {
        let index = self.bus_index(bus)?;
        if slot >= MAX_BUS_EFFECTS {
            return Err(invalid("slot", "effect slot must be in 0..8"));
        }
        let effect = config.map(|config| {
            config.build(
                self.resources.limits.max_frames,
                self.resources.limits.out_channels,
                self.resources.sample_rate,
            )
        });
        let mirror = effect
            .as_ref()
            .map(|effect| EffectControl::from_effect(effect.as_ref()));
        self.sender
            .send(AudioCommand::SetBusEffect { bus, slot, effect })?;
        self.buses[index].effects[slot] = mirror;
        Ok(())
    }

    pub fn set_effect_param(
        &mut self,
        bus: BusId,
        slot: usize,
        index: usize,
        value: f32,
    ) -> Result<(), AudioError> {
        let bus_index = self.bus_index(bus)?;
        let effect = self.buses[bus_index]
            .effects
            .get_mut(slot)
            .and_then(Option::as_mut)
            .ok_or_else(|| invalid("slot", "no effect in slot"))?;
        let param = effect
            .parameters
            .get(index)
            .ok_or_else(|| invalid("index", "unknown effect parameter"))?;
        if !value.is_finite() {
            return Err(invalid("value", "must be finite"));
        }
        let value = value.clamp(param.min, param.max);
        self.sender.send(AudioCommand::SetBusEffectParam {
            bus,
            slot,
            index,
            value,
        })?;
        effect.values[index] = value;
        Ok(())
    }

    pub fn set_effect_bypass(
        &mut self,
        bus: BusId,
        slot: usize,
        bypass: bool,
    ) -> Result<(), AudioError> {
        let bus_index = self.bus_index(bus)?;
        let effect = self.buses[bus_index]
            .effects
            .get_mut(slot)
            .and_then(Option::as_mut)
            .ok_or_else(|| invalid("slot", "no effect in slot"))?;
        self.sender
            .send(AudioCommand::SetBusEffectBypass { bus, slot, bypass })?;
        effect.bypass = bypass;
        Ok(())
    }

    pub fn sends(&self) -> impl Iterator<Item = &BusSend> {
        self.layout.sends.iter().flatten()
    }
    pub fn get_send(&self, source: BusId, target: BusId) -> Option<(f32, SendTap)> {
        let source = self.layout.index(source)? as u16;
        let target = self.layout.index(target)? as u16;
        self.sends()
            .find(|send| send.source == source && send.target == target)
            .map(|send| (send.level, send.tap))
    }
    pub fn sidechain(&self, bus: BusId) -> Option<SidechainDuck> {
        self.layout
            .index(bus)
            .and_then(|i| self.layout.routes[i].sidechain)
    }

    pub fn set_send(
        &mut self,
        source: BusId,
        target: BusId,
        level: f32,
        tap: SendTap,
    ) -> Result<(), AudioError> {
        let mut proposed = self.layout.clone();
        if !proposed.set_send(source, target, level, tap) {
            return Err(invalid(
                "send",
                "invalid send, cycle, or send capacity exhausted",
            ));
        }
        self.sender.send(AudioCommand::SetBusSend {
            source,
            target,
            level,
            tap,
        })?;
        self.layout = proposed;
        Ok(())
    }

    pub fn set_sidechain(
        &mut self,
        bus: BusId,
        sidechain: Option<SidechainDuck>,
    ) -> Result<(), AudioError> {
        let mut proposed = self.layout.clone();
        if !proposed.set_sidechain(bus, sidechain) {
            return Err(invalid(
                "sidechain",
                "invalid key, parameters, or routing cycle",
            ));
        }
        self.sender
            .send(AudioCommand::SetBusSidechain { bus, sidechain })?;
        self.layout = proposed;
        Ok(())
    }
}
