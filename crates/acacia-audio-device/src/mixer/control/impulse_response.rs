use super::*;
use acacia_audio_clock::EffectHandle;
use acacia_audio_core::AudioClip;
use acacia_audio_effects::dsp::DspEffectConfig;
use acacia_audio_mixer::dsp::chain::PreparedEffect;
use acacia_audio_mixer::dsp::chain::impulse_response::prepare_impulse_clip;

use acacia_audio_mixer::dsp::chain::parameters::PreparedEffectInternal;
use acacia_loader::{Handle, HandleState};
test_access! {

pub(crate) struct PendingImpulse {
    config: DspEffectConfig,
    handle: Option<Handle<AudioClip>>,
    prepared: Option<std::sync::Mutex<PreparedEffect>>,
    _storage: acacia_audio_core::memory::MemoryReservation,
}
}

test_access! {

pub(crate) fn next_pending(
    pending: &std::collections::BTreeMap<(u32, usize), PendingImpulse>,
    after: Option<(u32, usize)>,
) -> Option<(u32, usize)> {
    use std::ops::Bound::{Excluded, Unbounded};
    let lower = after.map_or(Unbounded, Excluded);
    pending
        .range((lower, Unbounded))
        .next()
        .map(|(key, _)| *key)
}
}

pub fn audio_impulse_response_update(
    mut mixer: acacia_ecs::ResMut<'_, AudioMixer>,
    mut state: acacia_ecs::ResMut<'_, AudioState>,
    assets: acacia_ecs::Res<'_, acacia_loader::AssetServer>,
) {
    let resolve = |path: &str| {
        if let Ok(id) = path.parse::<acacia_core::AssetId>() {
            return Ok(assets.load(id));
        }
        assets
            .load_key(path)
            .map_err(|error| AudioError::Decode(error.to_string()))
    };
    mixer.update_impulse_responses(resolve);
    state.update_impulse_responses(resolve);
}

impl AudioMixer {
    pub(super) fn queue_impulse_response(
        &mut self,
        bus: BusId,
        slot: usize,
        config: Option<&DspEffectConfig>,
    ) {
        self.pending_impulses.remove(&(bus.0, slot));
        if let Some(config @ DspEffectConfig::ConvolutionReverb { ir, .. }) = config {
            if ir.is_empty() {
                self.set_effect_load_state(bus, slot, EffectLoadState::NeedsImpulse);
                return;
            }
            let pending = match PendingImpulse::new(config, &self.banks) {
                Ok(pending) => pending,
                Err(error) => {
                    self.set_effect_load_error(bus, slot, &error);
                    return;
                }
            };
            self.pending_impulses.insert((bus.0, slot), pending);
            if let Some(effect) = self
                .buses
                .iter_mut()
                .find(|entry| entry.id == bus)
                .and_then(|bus| bus.effects[slot].as_mut())
            {
                effect.set_load_state(EffectLoadState::Loading);
            }
        }
    }

    pub(super) fn queue_config_impulses(&mut self, config: &AudioConfig) {
        for (slot, effect) in config.master.effects.iter().enumerate() {
            self.queue_impulse_response(BusId(0), slot, Some(effect));
        }
        for bus in &config.buses {
            if let Some(id) = self.find_bus(&bus.name) {
                for (slot, effect) in bus.effects.iter().enumerate() {
                    self.queue_impulse_response(id, slot, Some(effect));
                }
            }
        }
    }

    pub fn update_impulse_responses(
        &mut self,
        mut resolve: impl FnMut(&str) -> Result<Handle<AudioClip>, AudioError>,
    ) {
        let banks = self.banks.clone();
        let mut resolve = |reference: &str| {
            banks
                .resolve(reference)
                .unwrap_or_else(|| resolve(reference))
        };
        self.update_bus_presets(&mut resolve);
        let mut after = None;
        while let Some(key @ (bus, slot)) = next_pending(&self.pending_impulses, after) {
            after = Some(key);
            let mut pending = self
                .pending_impulses
                .remove(&key)
                .expect("pending impulse response");
            match self.prepare_impulse(BusId(bus), slot, &mut pending, &mut resolve) {
                Ok(true) => self.set_effect_load_state(BusId(bus), slot, EffectLoadState::Ready),
                Ok(false) => {
                    self.pending_impulses.insert(key, pending);
                }
                Err(error) => self.set_effect_load_error(BusId(bus), slot, &error),
            }
        }
    }

    fn prepare_impulse(
        &mut self,
        bus: BusId,
        slot: usize,
        pending: &mut PendingImpulse,
        resolve: &mut impl FnMut(&str) -> Result<Handle<AudioClip>, AudioError>,
    ) -> Result<bool, AudioError> {
        let Some(effect) = pending.prepare(
            self.resources.limits,
            self.resources.sample_rate,
            &self.resources.mix_layout,
            &self.memory,
            resolve,
        )?
        else {
            return Ok(false);
        };
        let handle = self
            .effect_handle(bus, slot)
            .expect("pending convolution effect");
        match self.submit_impulse(handle, effect) {
            Ok(()) => Ok(true),
            Err(effect) => {
                pending.prepared = Some(std::sync::Mutex::new(effect));
                Ok(false)
            }
        }
    }

    pub fn set_impulse_response(
        &mut self,
        handle: EffectHandle,
        clip: &AudioClip,
    ) -> Result<(), AudioError> {
        let (bus, slot) = self.validate_effect_handle(handle)?;
        if self.effect_kind(handle) != Some(DspEffectKind::ConvolutionReverb) {
            return Err(invalid(
                "effect",
                "impulse response requires a convolution effect",
            ));
        }
        let config = DspEffectConfig::for_kind(DspEffectKind::ConvolutionReverb)?;
        let effect = prepare_impulse_clip(
            &config,
            clip,
            self.resources.limits,
            self.resources.sample_rate,
            &self.resources.mix_layout,
            &self.memory,
        )?;
        self.submit_impulse(handle, effect)
            .map_err(|_| AudioError::CommandQueueFull)?;
        self.pending_impulses.remove(&(bus.0, slot));
        self.set_effect_load_state(bus, slot, EffectLoadState::Ready);
        Ok(())
    }

    fn submit_impulse(
        &self,
        handle: EffectHandle,
        mut effect: PreparedEffect,
    ) -> Result<(), PreparedEffect> {
        let (bus, slot) = self
            .validate_effect_handle(handle)
            .expect("validated convolution effect");
        let control = self
            .effect(handle)
            .expect("validated pending convolution slot");
        for (index, value) in control.values.iter().enumerate() {
            effect.set_param(
                index,
                (self.snapshot_effect_value(
                    bus,
                    slot,
                    index,
                    value.float().expect("convolution float parameter"),
                ))
                .into(),
            );
        }
        self.sender
            .try_send(AudioCommand::SetBusEffect {
                bus,
                slot,
                effect: Some(acacia_audio_mixer::dsp::chain::PreparedEffect::reload(
                    effect,
                )),
                bypass: control.bypass,
            })
            .map_err(|command| match command {
                AudioCommand::SetBusEffect {
                    effect: Some(effect),
                    ..
                } => effect,
                _ => unreachable!("refused command preserves its payload"),
            })
    }

    fn set_effect_load_error(&mut self, bus: BusId, slot: usize, error: &AudioError) {
        if let Some(effect) = self
            .buses
            .iter_mut()
            .find(|entry| entry.id == bus)
            .and_then(|bus| bus.effects[slot].as_mut())
        {
            effect.set_load_error(error);
        }
    }

    fn set_effect_load_state(&mut self, bus: BusId, slot: usize, state: EffectLoadState) {
        if let Some(effect) = self
            .buses
            .iter_mut()
            .find(|entry| entry.id == bus)
            .and_then(|bus| bus.effects[slot].as_mut())
        {
            effect.set_load_state(state);
        }
    }
}

#[cfg(test)]
#[path = "../../tests/mixer/impulse_response.rs"]
pub(crate) mod tests;

impl PendingImpulse {
    test_access! {
        pub(crate) fn new(
            config: &DspEffectConfig,
            banks: &crate::AudioBanks,
        ) -> Result<Self, AudioError> {
            let DspEffectConfig::ConvolutionReverb { ir, .. } = config else {
                return Err(invalid("impulse response", "requires a convolution effect"));
            };
            let bytes = size_of::<((u32, usize), Self)>()
                .checked_add(ir.len())
                .ok_or_else(|| {
                    invalid(
                        "impulse response",
                        "pending storage exceeds the addressable range",
                    )
                })?;
            let storage = banks
                .memory()
                .reserve(acacia_audio_core::AudioMemoryCategory::Dsp, bytes as u64)?;
            let handle = banks.resolve(ir).transpose()?;
            Ok(Self {
                config: config.clone(),
                handle,
                prepared: None,
                _storage: storage,
            })
        }
    }

    pub(crate) fn retry(&mut self, effect: PreparedEffect) {
        self.prepared = Some(std::sync::Mutex::new(effect));
    }
    test_access! {

        pub(crate) fn prepare(
            &mut self,
            limits: RenderLimits,
            rate: u32,
            layout: &acacia_audio_core::SpeakerLayout,
            memory: &acacia_audio_core::AudioMemory,
            resolve: &mut impl FnMut(&str) -> Result<Handle<AudioClip>, AudioError>,
        ) -> Result<Option<PreparedEffect>, AudioError> {
            if self.prepared.is_none() {
                let DspEffectConfig::ConvolutionReverb { ir, .. } = &self.config else {
                    unreachable!()
                };
                if self.handle.is_none() {
                    self.handle = Some(resolve(ir)?);
                }
                let handle = self.handle.as_ref().expect("resolved IR handle");
                if matches!(handle.state(), HandleState::Failed | HandleState::Missing) {
                    return Err(AudioError::Decode(handle.error().map_or_else(
                        || format!("impulse response '{ir}' is missing"),
                        |error| error.to_string(),
                    )));
                }
                let Some(clip) = handle.get() else {
                    return Ok(None);
                };
                self.prepared = Some(std::sync::Mutex::new(prepare_impulse_clip(
                    &self.config,
                    &clip,
                    limits,
                    rate,
                    layout,
                    memory,
                )?));
            }
            Ok(Some(
                self.prepared
                    .take()
                    .expect("prepared impulse response")
                    .into_inner()
                    .expect("game-thread owned impulse response"),
            ))
        }
    }
}
