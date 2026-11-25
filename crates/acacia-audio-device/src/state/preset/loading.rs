use super::PresetApplication;
use crate::AudioState;
use crate::state::TrackedVoice;
use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::memory::MemoryReservation;
use acacia_audio_core::{AudioClip, AudioError, AudioMemory, AudioMemoryCategory, VoiceId};
use acacia_audio_effects::MAX_EFFECTS;
use acacia_audio_mixer::config::AudioConfigInternal;
use acacia_audio_mixer::dsp::chain::EffectOrder;
use acacia_audio_mixer_control::control::EffectLoadState;
use acacia_audio_mixer_control::preset::assets::PendingAssets;
use acacia_audio_voice::voice::preset::AudioPreset;
use acacia_loader::Handle;
use std::sync::Mutex;

pub(crate) struct PresetLoad {
    pub(crate) state: EffectLoadState,
    pub(in crate::state) initial: bool,
    pending: Option<Box<Mutex<PendingPreset>>>,
    storage: Option<MemoryReservation>,
    error_storage: Option<MemoryReservation>,
}

impl Default for PresetLoad {
    fn default() -> Self {
        Self {
            state: EffectLoadState::Ready,
            initial: false,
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
    order: EffectOrder,
    time_stretch: acacia_audio_voice::voice::time_stretch::TimeStretchOptions,
}

impl PresetLoad {
    test_access! {
        pub(in crate::state) fn new(
            application: PresetApplication,
            preset: &AudioPreset,
            tracked: &TrackedVoice,
            initial: bool,
            banks: &crate::AudioBanks,
            memory: &AudioMemory,
        ) -> Result<Self, AudioError> {
            let assets = PendingAssets::new(preset, banks, memory)?;
            let storage = memory.reserve(
                AudioMemoryCategory::Dsp,
                size_of::<Mutex<PendingPreset>>() as u64,
            )?;
            let pending = PendingPreset {
                application,
                assets,
                generations: generations(tracked),
                order: tracked.effect_order,
                time_stretch: tracked.time_stretch,
            };
            Ok(Self {
                state: EffectLoadState::Loading,
                initial,
                pending: Some(Box::new(Mutex::new(pending))),
                storage: Some(storage),
                error_storage: None,
            })
        }
    }

    fn fail(&mut self, error: &AudioError, memory: &AudioMemory) {
        self.pending = None;
        self.storage = None;
        (self.state, self.error_storage) =
            acacia_audio_mixer_control::preset::assets::failure(error, memory);
    }
}

impl PendingPreset {
    fn still_targets(&self, tracked: &TrackedVoice) -> bool {
        self.generations == generations(tracked)
            && self.order.slots() == tracked.effect_order.slots()
            && (self.application.time_stretch.is_none()
                || (!tracked.time_stretch_prepared && self.time_stretch == tracked.time_stretch))
    }
}

impl AudioState {
    pub fn preset_load_state(&self, voice: VoiceId) -> Option<&EffectLoadState> {
        self.tracked_voices
            .get(&voice)
            .map(|voice| &voice.preset_load.state)
    }

    pub(in crate::state) fn update_voice_presets(
        &mut self,
        resolve: &mut impl FnMut(&str) -> Result<Handle<AudioClip>, AudioError>,
    ) {
        let (limits, rate) = self.effect_format();
        let layout = self
            .mix_layout()
            .unwrap_or_else(|| self.runtime_config.resolved_mix_layout(2));
        let memory = self.memory();
        let sender = self.command_sink();
        for (&voice, tracked) in self.tracked_voices.iter_mut() {
            if tracked.preset_load.initial
                && matches!(tracked.preset_load.state, EffectLoadState::Failed(_))
            {
                if tracked.monitor.read().state.is_terminal()
                    || sender
                        .try_send(acacia_audio_mixer::command::AudioCommand::StopVoice {
                            voice_id: voice,
                            fade: acacia_audio_clock::Fade::NONE,
                        })
                        .is_ok()
                {
                    tracked.preset_load.initial = false;
                }
                continue;
            }
            let Some(mut pending) = tracked.preset_load.pending.take() else {
                continue;
            };
            if tracked.monitor.read().state.is_terminal() {
                tracked.preset_load = PresetLoad::default();
                continue;
            }
            let request = pending.get_mut().expect("game-thread owned preset");
            let result = if !request.still_targets(tracked) {
                Err(invalid("preset target changed while assets were loading"))
            } else {
                request
                    .assets
                    .prepare(
                        &mut request.application.prepared,
                        limits,
                        rate,
                        &layout,
                        &memory,
                        resolve,
                    )
                    .and_then(|ready| {
                        if ready {
                            request.application.submit(voice, tracked, &sender)?;
                        }
                        Ok(ready)
                    })
            };
            match result {
                Ok(true) => {
                    tracked.preset_load = PresetLoad::default();
                    self.pending_voice_impulses
                        .retain(|(id, _), _| *id != voice.0);
                }
                Ok(false) | Err(AudioError::CommandQueueFull) => {
                    tracked.preset_load.pending = Some(pending);
                }
                Err(error) => {
                    drop(pending);
                    tracked.preset_load.fail(&error, &memory);
                }
            }
        }
    }
}

fn generations(tracked: &TrackedVoice) -> [Option<u64>; MAX_EFFECTS] {
    std::array::from_fn(|slot| {
        tracked.effects[slot]
            .as_ref()
            .map(|effect| effect.generation)
    })
}
test_access! {

fn invalid(reason: &'static str) -> AudioError {
    AudioError::InvalidParameter {
        name: "voice preset",
        reason,
    }
}
}
