use super::*;
use crate::dsp::chain::PreparedEffect;
use crate::{AudioClip, AudioClipData, DspEffectConfig};
use acacia_loader::{Handle, HandleState};

pub(crate) struct PendingImpulse {
    config: DspEffectConfig,
    handle: Option<Handle<AudioClip>>,
    prepared: Option<std::sync::Mutex<PreparedEffect>>,
    _storage: crate::memory::MemoryReservation,
}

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

pub(crate) fn audio_impulse_response_update(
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
                effect: Some(crate::dsp::chain::PreparedEffect::reload(effect)),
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
mod tests;

pub(crate) fn prepare_impulse_clip(
    config: &DspEffectConfig,
    clip: &AudioClip,
    limits: RenderLimits,
    rate: u32,
    layout: &crate::SpeakerLayout,
    memory: &crate::AudioMemory,
) -> Result<PreparedEffect, AudioError> {
    let AudioClipData::Buffer(samples) = &clip.data else {
        return Err(AudioError::Decode(
            "impulse response must be imported as buffered audio".into(),
        ));
    };
    if clip.sample_rate == 0
        || clip.channels == 0
        || usize::from(clip.channels) > crate::MAX_AUDIO_CHANNELS
        || samples.len() % usize::from(clip.channels) != 0
    {
        return Err(AudioError::InvalidClipMetadata);
    }
    if layout.channels() != limits.out_channels {
        return Err(AudioError::InvalidClipMetadata);
    }
    let channels = usize::from(clip.channels);
    if channels != 1 && channels != limits.out_channels {
        return Err(AudioError::InvalidParameter {
            name: "impulse response",
            reason: "must be mono or match the effect channel count",
        });
    }
    let source = clip.speaker_layout()?;
    let _matrix_storage;
    let matrix = if channels > 1 && source != *layout {
        if let (Some(source), Some(destination)) = (source.speakers(), layout.speakers())
            && !destination.iter().all(|speaker| source.contains(speaker))
        {
            return Err(AudioError::InvalidParameter {
                name: "impulse response",
                reason: "named impulse speakers must match the effect layout",
            });
        }
        _matrix_storage = Some(memory.reserve(
            crate::AudioMemoryCategory::Dsp,
            (source.channels() * layout.channels() * size_of::<f32>()) as u64,
        )?);
        Some(crate::ChannelMixMatrix::for_layouts(&source, layout))
    } else {
        _matrix_storage = None;
        None
    };
    let mut _conversion_storage = None;
    let mut resampled;
    let samples = if clip.sample_rate == rate && matrix.is_none() {
        samples.as_ref()
    } else {
        let too_large = || AudioError::InvalidParameter {
            name: "impulse response",
            reason: "converted storage exceeds the addressable range",
        };
        let frames = (samples.len() / channels) as u64;
        let frames = frames
            .checked_mul(u64::from(rate))
            .ok_or_else(too_large)?
            .div_ceil(u64::from(clip.sample_rate));
        let frames = usize::try_from(frames).map_err(|_| too_large())?;
        let count = frames.checked_mul(channels).ok_or_else(too_large)?;
        let bytes = count
            .checked_mul(size_of::<f32>())
            .filter(|bytes| *bytes <= isize::MAX as usize)
            .ok_or_else(too_large)?;
        _conversion_storage = Some(memory.reserve(crate::AudioMemoryCategory::Dsp, bytes as u64)?);
        resampled = Vec::with_capacity(count);
        crate::resample::convert_source_format_into(
            samples,
            crate::resample::ResampleSpec {
                mix_matrix: matrix.as_ref(),
                render_samples: true,
                history: &[],
                input_channels: channels,
                source_rate: f64::from(clip.sample_rate).into(),
                output_rate: rate,
                source_phase: 0.0,
                output_channels: channels,
                max_output_frames: frames,
            },
            &mut resampled,
            &mut crate::resample::ResampleScratch::new(memory)?,
        );
        &resampled
    };
    let (effect, error) = config.build_with_ir(
        limits.max_frames,
        limits.out_channels,
        rate,
        Some((samples, usize::from(clip.channels))),
        memory,
    )?;
    if let Some(error) = error {
        return Err(error);
    }
    PreparedEffect::configured(effect, config, limits, rate, memory)?
        .with_impulse(samples, channels)
}

impl PendingImpulse {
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
            .reserve(crate::AudioMemoryCategory::Dsp, bytes as u64)?;
        let handle = banks.resolve(ir).transpose()?;
        Ok(Self {
            config: config.clone(),
            handle,
            prepared: None,
            _storage: storage,
        })
    }

    pub(crate) fn retry(&mut self, effect: PreparedEffect) {
        self.prepared = Some(std::sync::Mutex::new(effect));
    }

    pub(crate) fn prepare(
        &mut self,
        limits: RenderLimits,
        rate: u32,
        layout: &crate::SpeakerLayout,
        memory: &crate::AudioMemory,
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
