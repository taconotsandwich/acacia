use super::{PreparedPreset, invalid};
use crate::control::AudioEffectLoadState;
use crate::control::impulse_response::PendingImpulse;
use acacia_audio_bank::AudioBanks;
use acacia_audio_clock::ports::ControlHost;
use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::memory::MemoryReservation;
use acacia_audio_core::{AudioClip, AudioError, AudioMemory, AudioMemoryCategory};
use acacia_audio_effects::MAX_EFFECTS;
use acacia_audio_mixer::effects::chain::EffectChainInternal;
use acacia_audio_voice::voice::preset::AudioPreset;
use acacia_loader::Handle;
use std::sync::Mutex;
pub struct PendingAssets {
    impulses: [Option<PendingImpulse>; MAX_EFFECTS],
    _names: MemoryReservation,
}

impl PendingAssets {
    pub fn new<H: ControlHost>(
        preset: &AudioPreset,
        banks: &AudioBanks<H>,
        memory: &AudioMemory,
    ) -> Result<Self, AudioError> {
        if preset.effects.len() > MAX_EFFECTS {
            return Err(invalid("at most eight effects are supported"));
        }
        let names = preset.effects.iter().try_fold(0usize, |bytes, effect| {
            if let Some(acacia_audio_effects::effects::AudioEffectConfig::ConvolutionReverb { ir, .. }) =
                effect.effect.builtin()
            {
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
        let storage = memory.reserve(AudioMemoryCategory::Dsp, names as u64)?;
        let mut impulses = std::array::from_fn(|_| None);
        for (slot, effect) in preset.effects.iter().enumerate() {
            if let Some(config @ acacia_audio_effects::effects::AudioEffectConfig::ConvolutionReverb { .. }) =
                effect.effect.builtin()
            {
                impulses[slot] = Some(PendingImpulse::new(config, banks)?);
            }
        }
        Ok(Self {
            impulses,
            _names: storage,
        })
    }

    pub fn prepare(
        &mut self,
        prepared: &mut PreparedPreset,
        limits: acacia_audio_core::RenderLimits,
        rate: u32,
        layout: &acacia_audio_core::AudioSpeakerLayout,
        memory: &AudioMemory,
        resolve: &mut impl FnMut(&str) -> Result<Handle<AudioClip>, AudioError>,
    ) -> Result<bool, AudioError> {
        let mut complete = true;
        for (slot, (control, impulse)) in prepared.controls.iter_mut().zip(&mut self.impulses).enumerate() {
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
            control.set_load_state(AudioEffectLoadState::Ready);
            prepared.chain.install(slot, Some(effect));
            *impulse = None;
        }
        Ok(complete)
    }
}

pub fn failure(error: &AudioError, memory: &AudioMemory) -> (AudioEffectLoadState, Option<MemoryReservation>) {
    let anchor = memory
        .reserve(AudioMemoryCategory::Dsp, 0)
        .expect("empty error anchor does not consume budget");
    let (message, storage) = acacia_audio_core::memory::error::message(
        error,
        &anchor,
        "Preset loading failed; error detail exceeded the audio memory budget",
    );
    (AudioEffectLoadState::Failed(message), storage)
}

/// Pending async preset asset preparation shared between bus and voice preset loaders.
pub struct PendingPresetLoad<T> {
    pub state: AudioEffectLoadState,
    pending: Option<Box<Mutex<T>>>,
    storage: Option<MemoryReservation>,
    error_storage: Option<MemoryReservation>,
}

impl<T> std::fmt::Debug for PendingPresetLoad<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PendingPresetLoad")
            .field("state", &self.state)
            .finish_non_exhaustive()
    }
}

impl<T> Default for PendingPresetLoad<T> {
    fn default() -> Self {
        Self {
            state: AudioEffectLoadState::Ready,
            pending: None,
            storage: None,
            error_storage: None,
        }
    }
}

impl<T> PendingPresetLoad<T> {
    pub fn new(pending: T, memory: &AudioMemory) -> Result<Self, AudioError> {
        let storage = memory.reserve(AudioMemoryCategory::Dsp, size_of::<Mutex<T>>() as u64)?;
        Ok(Self {
            state: AudioEffectLoadState::Loading,
            pending: Some(Box::new(Mutex::new(pending))),
            storage: Some(storage),
            error_storage: None,
        })
    }

    pub fn take_pending(&mut self) -> Option<Box<Mutex<T>>> {
        self.pending.take()
    }

    pub fn fail(&mut self, error: &AudioError, memory: &AudioMemory) {
        self.pending = None;
        self.storage = None;
        (self.state, self.error_storage) = failure(error, memory);
    }

    /// Apply one poll outcome; returns `true` when preset submission completed and cleared state.
    pub fn complete_poll(
        &mut self,
        result: Result<bool, AudioError>,
        pending: Box<Mutex<T>>,
        memory: &AudioMemory,
    ) -> bool {
        match result {
            Ok(true) => {
                *self = Self::default();
                true
            }
            Ok(false) | Err(AudioError::CommandQueueFull) => {
                self.pending = Some(pending);
                false
            }
            Err(error) => {
                drop(pending);
                self.fail(&error, memory);
                false
            }
        }
    }
}
