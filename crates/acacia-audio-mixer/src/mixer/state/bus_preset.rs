use crate::mixer::topology::preset::GraphLayoutPresetInternal;
use acacia_audio_voice::stream::diagnostics::AudioDiagnosticsInternal;

use super::*;

use crate::mixer::topology::{MAX_CONFIG_SENDS, MAX_DYNAMIC_SENDS, preset::same_send};

impl MixerEngine {
    pub(super) fn apply_bus_preset(&mut self, command: AudioCommand) {
        let AudioCommand::SetBusPreset {
            bus,
            mut effects,
            sends,
            modulators,
            mut retired_sends,
        } = command
        else {
            unreachable!("bus preset dispatch")
        };
        let mut previous = [None; MAX_CONFIG_SENDS + MAX_DYNAMIC_SENDS];
        previous[..self.graph.layout.sends.len()].copy_from_slice(&self.graph.layout.sends);
        let mut desired = [acacia_audio_voice::voice::routing::VoiceSend {
            bus: acacia_audio_core::BusId(0),
            level: 0.0,
            tap: acacia_audio_clock::SendTap::PreFader,
        }; acacia_audio_voice::voice::routing::MAX_VOICE_SENDS];
        let mut count = 0;
        for send in sends.iter().flatten() {
            desired[count] = *send;
            count += 1;
        }
        if self.graph.layout.replace_sends(bus, &desired[..count]) {
            for (slot, (before, after)) in previous
                .iter()
                .zip(self.graph.layout.sends.iter())
                .enumerate()
            {
                if !same_send(*before, *after) {
                    std::mem::swap(
                        &mut retired_sends[slot],
                        &mut self.graph.send_automation[slot],
                    );
                }
            }
            if let Some(target) = self.graph.find_bus_mut(bus) {
                target.modulators = modulators
                    .map(|m| m.map(acacia_audio_voice::voice::modulation::ModulatorState::new));
                std::mem::swap(&mut target.effects, &mut effects);
                target.effects.sync_modulation(&target.modulators);
                for meter in &target.meter.effects {
                    meter.reset();
                }
            }
        } else {
            self.diagnostics.reject_voice();
        }
        self.reclaimer
            .defer(Reclaim::Command(AudioCommand::SetBusPreset {
                bus,
                effects,
                sends,
                modulators,
                retired_sends,
            }));
    }
}
