use super::PresetApplication;
use crate::AudioState;
use crate::state::TrackedVoice;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_core::{AudioClip, AudioError, AudioMemory, AudioVoiceId};
use acacia_audio_effects::MAX_EFFECTS;
use acacia_audio_mixer::config::AudioConfigInternal;
use acacia_audio_mixer::effects::chain::EffectOrder;
use acacia_audio_mixer_control::control::AudioEffectLoadState;
use acacia_audio_mixer_control::preset::assets::{PendingAssets, PendingPresetLoad};
use acacia_audio_voice::voice::preset::AudioPreset;
use acacia_loader::Handle;

#[derive(Default)]
pub(crate) struct PresetLoad {
    pub(crate) load: PendingPresetLoad<PendingPreset>,
    pub(in crate::state) initial: bool,
}

pub(crate) struct PendingPreset {
    application: PresetApplication,
    assets: PendingAssets,
    generations: [Option<u64>; MAX_EFFECTS],
    order: EffectOrder,
    time_stretch: acacia_audio_voice::voice::time_stretch::AudioTimeStretchOptions,
}

impl PresetLoad {
    pub(in crate::state) fn new(
        application: PresetApplication,
        preset: &AudioPreset,
        tracked: &TrackedVoice,
        initial: bool,
        banks: &crate::AudioBanks,
        memory: &AudioMemory,
    ) -> Result<Self, AudioError> {
        let assets = PendingAssets::new(preset, banks, memory)?;
        let load = PendingPresetLoad::new(
            PendingPreset {
                application,
                assets,
                generations: generations(tracked),
                order: tracked.effect_order,
                time_stretch: tracked.time_stretch,
            },
            memory,
        )?;
        Ok(Self { load, initial })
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
    pub fn preset_load_state(&self, voice: AudioVoiceId) -> Option<&AudioEffectLoadState> {
        self.tracked_voices
            .get(&voice)
            .map(|voice| &voice.preset_load.load.state)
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
            if tracked.preset_load.initial && matches!(tracked.preset_load.load.state, AudioEffectLoadState::Failed(_))
            {
                if tracked.monitor.read().state.is_terminal()
                    || sender
                        .try_send(acacia_audio_mixer::command::AudioCommand::StopVoice {
                            voice_id: voice,
                            fade: acacia_audio_clock::AudioFade::IMMEDIATE,
                        })
                        .is_ok()
                {
                    tracked.preset_load.initial = false;
                }
                continue;
            }
            let Some(mut pending) = tracked.preset_load.load.take_pending() else {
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
            if tracked.preset_load.load.complete_poll(result, pending, &memory) {
                tracked.preset_load = PresetLoad::default();
                self.pending_voice_impulses.retain(|(id, _), _| *id != voice.raw());
            }
        }
    }
}

fn generations(tracked: &TrackedVoice) -> [Option<u64>; MAX_EFFECTS] {
    std::array::from_fn(|slot| tracked.effects[slot].as_ref().map(|effect| effect.generation))
}

fn invalid(reason: &'static str) -> AudioError {
    AudioError::InvalidParameter {
        name: "voice preset",
        reason,
    }
}
