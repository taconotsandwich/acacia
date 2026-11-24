use super::{PreparedPreset, invalid};
use crate::AudioBanks;
use crate::mixer::control::EffectLoadState;
use crate::mixer::control::impulse_response::PendingImpulse;
use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::memory::MemoryReservation;
use acacia_audio_core::{AudioClip, AudioError, AudioMemory, AudioMemoryCategory};
use acacia_audio_mixer::dsp::chain::EffectChainInternal;
use acacia_audio_mixer::dsp::chain::MAX_EFFECTS;
use acacia_audio_mixer::voice::preset::AudioPreset;
use acacia_loader::Handle;
test_access! {

pub(crate) struct PendingAssets {
    impulses: [Option<PendingImpulse>; MAX_EFFECTS],
    _names: MemoryReservation,
}
}

impl PendingAssets {
    test_access! {
        pub(crate) fn new(
            preset: &AudioPreset,
            banks: &AudioBanks,
            memory: &AudioMemory,
        ) -> Result<Self, AudioError> {
            if preset.effects.len() > MAX_EFFECTS {
                return Err(invalid("at most eight effects are supported"));
            }
            let names = preset.effects.iter().try_fold(0usize, |bytes, effect| {
                if let Some(acacia_audio_effects::dsp::DspEffectConfig::ConvolutionReverb { ir, .. }) =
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
                if let Some(config @ acacia_audio_effects::dsp::DspEffectConfig::ConvolutionReverb { .. }) =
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
    }

    test_access! {

        pub(crate) fn prepare(
            &mut self,
            prepared: &mut PreparedPreset,
            limits: acacia_audio_mixer::mixer::RenderLimits,
            rate: u32,
            layout: &acacia_audio_core::SpeakerLayout,
            memory: &AudioMemory,
            resolve: &mut impl FnMut(&str) -> Result<Handle<AudioClip>, AudioError>,
        ) -> Result<bool, AudioError> {
            let mut complete = true;
            for (slot, (control, impulse)) in prepared
                .controls
                .iter_mut()
                .zip(&mut self.impulses)
                .enumerate()
            {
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
                prepared.chain.install(slot, Some(effect));
                *impulse = None;
            }
            Ok(complete)
        }
    }
}

pub(crate) fn failure(
    error: &AudioError,
    memory: &AudioMemory,
) -> (EffectLoadState, Option<MemoryReservation>) {
    let anchor = memory
        .reserve(AudioMemoryCategory::Dsp, 0)
        .expect("empty error anchor does not consume budget");
    let (message, storage) = acacia_audio_core::memory::error::message(
        error,
        &anchor,
        "Preset loading failed; error detail exceeded the audio memory budget",
    );
    (EffectLoadState::Failed(message), storage)
}
