use super::{PreparedPreset, PresetApplication};
use crate::dsp::chain::{EffectOrder, MAX_EFFECTS};
use crate::memory::MemoryReservation;
use crate::mixer::control::EffectLoadState;
use crate::mixer::control::impulse_response::PendingImpulse;
use crate::state::TrackedVoice;
use crate::{
    AudioClip, AudioError, AudioMemory, AudioMemoryCategory, AudioState, VoiceId, VoicePreset,
};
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
    impulses: [Option<PendingImpulse>; MAX_EFFECTS],
    generations: [Option<u64>; MAX_EFFECTS],
    order: EffectOrder,
    time_stretch: crate::TimeStretchOptions,
}

impl PresetLoad {
    pub(in crate::state) fn new(
        application: PresetApplication,
        preset: &VoicePreset,
        tracked: &TrackedVoice,
        initial: bool,
        banks: &crate::AudioBanks,
        memory: &AudioMemory,
    ) -> Result<Self, AudioError> {
        let names = preset.effects.iter().try_fold(0usize, |bytes, effect| {
            if let crate::DspEffectConfig::ConvolutionReverb { ir, .. } = &effect.effect {
                if ir.is_empty() {
                    return Err(invalid("convolution presets require an impulse asset"));
                }
                bytes
                    .checked_add(ir.len())
                    .ok_or_else(|| invalid("preset asset names exceed addressable storage"))
            } else {
                Ok(bytes)
            }
        })?;
        let bytes = size_of::<Mutex<PendingPreset>>()
            .checked_add(names)
            .ok_or_else(|| invalid("preset assets exceed addressable storage"))?;
        let storage = memory.reserve(AudioMemoryCategory::Dsp, bytes as u64)?;
        let mut impulses = std::array::from_fn(|_| None);
        for (slot, effect) in preset.effects.iter().enumerate() {
            if matches!(
                effect.effect,
                crate::DspEffectConfig::ConvolutionReverb { .. }
            ) {
                impulses[slot] = Some(PendingImpulse::new(&effect.effect, banks)?);
            }
        }
        let pending = PendingPreset {
            application,
            impulses,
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

    fn fail(&mut self, error: &AudioError, memory: &AudioMemory) {
        self.pending = None;
        self.storage = None;
        let anchor = memory
            .reserve(AudioMemoryCategory::Dsp, 0)
            .expect("empty error anchor does not consume budget");
        let (message, storage) = crate::memory::error::message(
            error,
            &anchor,
            "Preset loading failed; error detail exceeded the audio memory budget",
        );
        self.state = EffectLoadState::Failed(message);
        self.error_storage = storage;
    }
}

impl PendingPreset {
    fn prepare(
        &mut self,
        limits: crate::RenderLimits,
        rate: u32,
        layout: &crate::SpeakerLayout,
        memory: &AudioMemory,
        resolve: &mut impl FnMut(&str) -> Result<Handle<AudioClip>, AudioError>,
    ) -> Result<bool, AudioError> {
        let PreparedPreset {
            chain, controls, ..
        } = &mut self.application.prepared;
        let mut complete = true;
        for (slot, (control, impulse)) in controls.iter_mut().zip(&mut self.impulses).enumerate() {
            let Some(pending) = impulse.as_mut() else {
                continue;
            };
            let Some(mut effect) = pending.prepare(limits, rate, layout, memory, resolve)? else {
                complete = false;
                continue;
            };
            let control = control.as_mut().expect("prepared preset effect");
            for (index, value) in control.values.iter().enumerate() {
                if !effect.set_param(index, value.borrowed()) {
                    return Err(invalid("prepared impulse rejected preset parameters"));
                }
            }
            control.latency_frames = effect.effect().latency_frames();
            control.set_load_state(EffectLoadState::Ready);
            chain.install(slot, Some(effect));
            *impulse = None;
        }
        Ok(complete)
    }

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
        for (&voice, tracked) in &mut self.tracked_voices {
            if tracked.preset_load.initial
                && matches!(tracked.preset_load.state, EffectLoadState::Failed(_))
            {
                if tracked.monitor.read().state.is_terminal()
                    || sender
                        .try_send(crate::AudioCommand::StopVoice {
                            voice_id: voice,
                            fade: crate::Fade::NONE,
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
                    .prepare(limits, rate, &layout, &memory, resolve)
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

fn invalid(reason: &'static str) -> AudioError {
    AudioError::InvalidParameter {
        name: "voice preset",
        reason,
    }
}
