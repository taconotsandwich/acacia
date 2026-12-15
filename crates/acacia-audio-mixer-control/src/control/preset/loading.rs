use super::*;
use crate::preset::assets::{PendingAssets, PendingPresetLoad};
use acacia_audio_bank::AudioBanks;
use acacia_audio_core::{AudioClip, AudioMemory};
use acacia_audio_voice::voice::preset::AudioPreset;
use acacia_loader::Handle;

pub(crate) type PresetLoad = PendingPresetLoad<PendingPreset>;

pub(crate) struct PendingPreset {
    application: PresetApplication,
    assets: PendingAssets,
    generations: [Option<u64>; MAX_EFFECTS],
    order: acacia_audio_mixer::effects::chain::EffectOrder,
}

pub(super) fn new_load<H: ControlHost>(
    application: PresetApplication,
    preset: &AudioPreset,
    bus: &BusInfo,
    banks: &AudioBanks<H>,
    memory: &AudioMemory,
) -> Result<PresetLoad, AudioError> {
    let assets = PendingAssets::new(preset, banks, memory)?;
    PendingPresetLoad::new(
        PendingPreset {
            application,
            assets,
            generations: generations(bus),
            order: bus.effect_order,
        },
        memory,
    )
}

impl<H: ControlHost> AudioMixer<H> {
    pub(in crate::control) fn update_bus_presets(
        &mut self,
        resolve: &mut impl FnMut(&str) -> Result<Handle<AudioClip>, AudioError>,
    ) {
        for index in 0..self.buses.len() {
            let Some(mut pending) = self.buses[index].preset_load.take_pending() else {
                continue;
            };
            let request = pending.get_mut().expect("game-thread owned preset");
            let bus = &self.buses[index];
            let result = if request.generations != generations(bus) || request.order.slots() != bus.effect_order.slots()
            {
                Err(invalid("bus preset", "preset target changed while assets were loading"))
            } else {
                request
                    .assets
                    .prepare(
                        &mut request.application.prepared,
                        self.resources.limits,
                        self.resources.sample_rate,
                        &self.resources.mix_layout,
                        &self.memory,
                        resolve,
                    )
                    .and_then(|ready| {
                        if ready {
                            self.submit_preset(self.buses[index].id, &mut request.application)?;
                        }
                        Ok(ready)
                    })
            };
            if self.buses[index]
                .preset_load
                .complete_poll(result, pending, &self.memory)
            {
                self.complete_preset(index);
            }
        }
    }
}

fn generations(bus: &BusInfo) -> [Option<u64>; MAX_EFFECTS] {
    std::array::from_fn(|slot| bus.effects[slot].as_ref().map(|effect| effect.generation))
}

#[cfg(test)]
#[path = "../../tests/control/preset_loading.rs"]
mod tests;
