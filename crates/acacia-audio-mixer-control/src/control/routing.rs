use super::*;
use acacia_audio_clock::AudioSendTap;
use acacia_audio_mixer::config::{BusSend, SidechainDuck};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sidechain {
    pub threshold_db: f32,
    pub ratio: f32,
    pub attack_seconds: f32,
    pub release_seconds: f32,
}

impl Default for Sidechain {
    fn default() -> Self {
        Self {
            threshold_db: -24.0,
            ratio: 4.0,
            attack_seconds: 0.01,
            release_seconds: 0.1,
        }
    }
}

impl<H: ControlHost> AudioMixer<H> {
    pub(crate) fn sends(&self) -> impl Iterator<Item = &BusSend> {
        self.layout.sends().iter().flatten()
    }

    pub(crate) fn send_level(&self, source: AudioBusId, target: AudioBusId, tap: AudioSendTap) -> Option<f32> {
        let source = self.layout.index(source)? as u16;
        let target = self.layout.index(target)? as u16;
        self.sends()
            .find(|send| send.source == source && send.target == target && send.tap == tap)
            .map(|send| send.level)
    }

    pub(crate) fn set_send(
        &mut self,
        source: AudioBusId,
        target: AudioBusId,
        level: f32,
        tap: AudioSendTap,
    ) -> Result<(), AudioError> {
        let mut proposed = self.layout.copy(&self.memory)?;
        if !proposed.set_send(source, target, level, tap) {
            return Err(invalid("send", "invalid send, cycle, or send capacity exhausted"));
        }
        self.sender.send(AudioCommand::SetBusSend {
            source,
            target,
            level,
            tap,
        })?;
        if level == 0.0
            && let Some(slot) = self.layout.send_index(source, target, tap)
        {
            self.send_automation[slot] = Default::default();
        }
        self.layout = proposed;
        Ok(())
    }

    pub(crate) fn remove_send(
        &mut self,
        source: AudioBusId,
        target: AudioBusId,
        tap: AudioSendTap,
    ) -> Result<(), AudioError> {
        self.set_send(source, target, 0.0, tap)
    }

    pub(crate) fn set_sidechain(
        &mut self,
        bus: AudioBusId,
        key: AudioBusId,
        settings: Sidechain,
    ) -> Result<(), AudioError> {
        self.change_sidechain(
            bus,
            Some(SidechainDuck {
                key_bus: key,
                threshold_db: settings.threshold_db,
                ratio: settings.ratio,
                attack_ms: settings.attack_seconds * 1000.0,
                release_ms: settings.release_seconds * 1000.0,
            }),
        )
    }

    pub(crate) fn clear_sidechain(&mut self, bus: AudioBusId) -> Result<(), AudioError> {
        self.change_sidechain(bus, None)
    }

    fn change_sidechain(&mut self, bus: AudioBusId, sidechain: Option<SidechainDuck>) -> Result<(), AudioError> {
        let mut proposed = self.layout.copy(&self.memory)?;
        if !proposed.set_sidechain(bus, sidechain) {
            return Err(invalid("sidechain", "invalid key, parameters, or routing cycle"));
        }
        self.sender.send(AudioCommand::SetBusSidechain { bus, sidechain })?;
        self.layout = proposed;
        Ok(())
    }
}

impl<H: ControlHost> AudioMixer<H> {
    pub(crate) fn get_send(&self, source: AudioBusId, target: AudioBusId) -> Option<(f32, AudioSendTap)> {
        let source = self.layout.index(source)? as u16;
        let target = self.layout.index(target)? as u16;
        self.sends()
            .find(|send| send.source == source && send.target == target)
            .map(|send| (send.level, send.tap))
    }
}

#[cfg(test)]
#[path = "../tests/control/routing.rs"]
mod tests;
