use super::*;
use crate::preset::assets::PendingAssets;
use acacia_audio_bank::AudioBanks;
use acacia_audio_core::{AudioClip, AudioMemory, AudioMemoryCategory};
use acacia_audio_voice::voice::preset::AudioPreset;
use acacia_loader::Handle;
use std::sync::Mutex;

pub(crate) struct PresetLoad {
    pub(crate) state: EffectLoadState,
    pending: Option<Box<Mutex<PendingPreset>>>,
    storage: Option<MemoryReservation>,
    error_storage: Option<MemoryReservation>,
}

impl std::fmt::Debug for PresetLoad {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PresetLoad")
            .field("state", &self.state)
            .finish_non_exhaustive()
    }
}

impl Default for PresetLoad {
    fn default() -> Self {
        Self {
            state: EffectLoadState::Ready,
            pending: None,
            storage: None,
            error_storage: None,
        }
    }
}

struct PendingPreset {
    application: PresetApplication,
    assets: PendingAssets,
    generations: [Option<u64>; MAX_EFFECTS],
    order: acacia_audio_mixer::dsp::chain::EffectOrder,
}

impl PresetLoad {
    test_access! {
        pub(super) fn new<H: ControlHost>(
            application: PresetApplication,
            preset: &AudioPreset,
            bus: &BusInfo,
            banks: &AudioBanks<H>,
            memory: &AudioMemory,
        ) -> Result<Self, AudioError> {
            let assets = PendingAssets::new(preset, banks, memory)?;
            let storage = memory.reserve(
                AudioMemoryCategory::Dsp,
                size_of::<Mutex<PendingPreset>>() as u64,
            )?;
            Ok(Self {
                state: EffectLoadState::Loading,
                pending: Some(Box::new(Mutex::new(PendingPreset {
                    application,
                    assets,
                    generations: generations(bus),
                    order: bus.effect_order,
                }))),
                storage: Some(storage),
                error_storage: None,
            })
        }
    }

    fn fail(&mut self, error: &AudioError, memory: &AudioMemory) {
        self.pending = None;
        self.storage = None;
        (self.state, self.error_storage) = crate::preset::assets::failure(error, memory);
    }
}

impl<H: ControlHost> AudioMixer<H> {
    pub(in crate::control) fn update_bus_presets(
        &mut self,
        resolve: &mut impl FnMut(&str) -> Result<Handle<AudioClip>, AudioError>,
    ) {
        for index in 0..self.buses.len() {
            let Some(mut pending) = self.buses[index].preset_load.pending.take() else {
                continue;
            };
            let request = pending.get_mut().expect("game-thread owned preset");
            let bus = &self.buses[index];
            let result = if request.generations != generations(bus)
                || request.order.slots() != bus.effect_order.slots()
            {
                Err(invalid(
                    "bus preset",
                    "preset target changed while assets were loading",
                ))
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
            match result {
                Ok(true) => self.complete_preset(index),
                Ok(false) | Err(AudioError::CommandQueueFull) => {
                    self.buses[index].preset_load.pending = Some(pending)
                }
                Err(error) => {
                    drop(pending);
                    self.buses[index].preset_load.fail(&error, &self.memory);
                }
            }
        }
    }
}

fn generations(bus: &BusInfo) -> [Option<u64>; MAX_EFFECTS] {
    std::array::from_fn(|slot| bus.effects[slot].as_ref().map(|effect| effect.generation))
}
