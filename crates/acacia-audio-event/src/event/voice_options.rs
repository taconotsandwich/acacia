use super::EventInstance;
use acacia_audio_clock::Fade;
use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::memory::MemoryReservation;
use acacia_audio_core::{AudioClip, AudioError, AudioMemory, AudioMemoryCategory, BusId};
use acacia_audio_device::EventLayer;
use acacia_audio_mixer::state::options::PlayOptions;
use acacia_audio_voice::voice::preset::EffectDefinitionInternal;

pub(super) struct PreparedEventVoiceOptions {
    options: PlayOptions,
    parameters: acacia_audio_core::memory::buffer::DspBuffer<
        acacia_audio_mixer::preset::effect::PresetParameters,
    >,
    virtualization: acacia_audio_mixer::event::virtual_behavior::VirtualSettings,
    _storage: MemoryReservation,
}

impl acacia_audio_device::preset::PlayPresetOptions for PreparedEventVoiceOptions {
    fn preset_parameters(&self) -> Option<&[acacia_audio_mixer::preset::effect::PresetParameters]> {
        Some(&self.parameters)
    }
    fn virtualization(&self) -> acacia_audio_mixer::event::virtual_behavior::VirtualSettings {
        self.virtualization
    }
}

impl std::ops::Deref for PreparedEventVoiceOptions {
    type Target = PlayOptions;
    fn deref(&self) -> &PlayOptions {
        &self.options
    }
}

impl std::ops::DerefMut for PreparedEventVoiceOptions {
    fn deref_mut(&mut self) -> &mut PlayOptions {
        &mut self.options
    }
}

impl std::borrow::Borrow<PlayOptions> for PreparedEventVoiceOptions {
    fn borrow(&self) -> &PlayOptions {
        &self.options
    }
}

pub(super) struct EventVoiceOptions {
    pub bus: BusId,
    pub volume: f32,
    pub playback_rate: f32,
    pub time_stretch: acacia_audio_voice::voice::time_stretch::TimeStretchOptions,
    pub seconds: f64,
    pub at: acacia_audio_clock::ScheduledTime,
    pub fade: Fade,
}

impl EventVoiceOptions {
    pub fn build(
        &self,
        instance: &EventInstance,
        clip: &AudioClip,
        layer: Option<&EventLayer>,
        offset: glam::Vec3,
        markers: bool,
        memory: &AudioMemory,
    ) -> Result<PreparedEventVoiceOptions, AudioError> {
        let storage =
            memory.reserve(AudioMemoryCategory::Dsp, storage_bytes(instance, markers)?)?;
        let parameters = acacia_audio_core::memory::buffer::DspBuffer::try_from_fn(
            instance.effects.len(),
            memory,
            |slot| Ok(instance.effects[slot].schema.clone()),
        )?;
        let mut effects = Vec::with_capacity(instance.effects.len());
        for (effect, definition) in instance.effects.iter().zip(&instance.definition.effects) {
            let mut parameters = Vec::with_capacity(effect.values.len());
            for (index, value) in effect.values.iter().enumerate() {
                parameters.push((index, value.borrowed().into_owned()));
            }
            effects.push(acacia_audio_voice::voice::preset::EffectPreset {
                effect: definition.effect.clone(),
                parameters,
                bypass: effect.bypass,
            });
        }
        let mut sends = Vec::with_capacity(instance.sends.iter().flatten().count());
        sends.extend(instance.sends.iter().flatten().copied());
        let mut marker_positions = Vec::with_capacity(if markers {
            instance.definition.timeline.markers.len() + instance.definition.timeline.actions.len()
        } else {
            0
        });
        if markers {
            marker_positions.extend(
                instance
                    .definition
                    .timeline
                    .markers
                    .iter()
                    .map(|marker| marker.position_seconds),
            );
            marker_positions.extend(
                instance
                    .definition
                    .timeline
                    .actions
                    .iter()
                    .map(|action| action.position_seconds),
            );
        }
        let playback_rate = (self.playback_rate * layer.map_or(1.0, |layer| layer.playback_rate))
            .clamp(1.0 / 16.0, 4.0);
        let time_stretch = self.time_stretch;
        let options = PlayOptions {
            listeners: instance.effective_listeners(),
            concurrency: Default::default(),
            time_stretch,
            preset: Some(acacia_audio_voice::voice::preset::AudioPreset {
                effects,
                sends,
                modulators: instance
                    .modulators
                    .map(|value| value.map(|value| value.definition))
                    .to_vec(),
            }),
            use_clip_markers: false,
            spatializer: instance.definition.spatializer.clone(),
            bus: self.bus,
            volume: (f64::from(self.volume) * f64::from(layer.map_or(1.0, |layer| layer.volume)))
                .min(f64::from(f32::MAX)) as f32,
            playback_rate,
            start_seconds: (self.seconds
                * if layer.is_some() {
                    f64::from(playback_rate) * f64::from(time_stretch.tempo)
                } else {
                    1.0
                })
            .min(clip.frames as f64 / f64::from(clip.sample_rate))
                as f32,
            priority: instance.definition.priority,
            fade_in: self.fade,
            loop_region: instance
                .definition
                .timeline
                .loop_region
                .as_ref()
                .filter(|_| !instance.key_off)
                .map(|region| {
                    (f64::from(region.start) * f64::from(clip.sample_rate)).round() as u64
                        ..(f64::from(region.end) * f64::from(clip.sample_rate)).round() as u64
                }),
            marker_positions,
            placement: super::update::offset_placement(
                instance.inherited.placement.or(instance.placement),
                instance.position,
                offset,
            ),
            start_at: Some(self.at.clone()),
            ..Default::default()
        };
        Ok(PreparedEventVoiceOptions {
            options,
            parameters,
            virtualization: instance.definition.timeline.virtualization,
            _storage: storage,
        })
    }
}

fn storage_bytes(instance: &EventInstance, markers: bool) -> Result<u64, AudioError> {
    let mut bytes = instance.effects.len()
        * size_of::<acacia_audio_voice::voice::preset::EffectPreset>()
        + instance.sends.iter().flatten().count()
            * size_of::<acacia_audio_voice::voice::routing::VoiceSend>()
        + acacia_audio_voice::voice::modulation::MAX_MODULATORS
            * size_of::<Option<acacia_audio_voice::voice::modulation::Modulator>>()
        + instance
            .definition
            .spatializer
            .as_ref()
            .map_or(0, String::len);
    if markers {
        bytes += (instance.definition.timeline.markers.len()
            + instance.definition.timeline.actions.len())
            * size_of::<f32>();
    }
    for (effect, definition) in instance.effects.iter().zip(&instance.definition.effects) {
        bytes = bytes
            .checked_add(definition.effect.owned_bytes())
            .and_then(|bytes| {
                bytes.checked_add(
                    effect.values.len()
                        * size_of::<(usize, acacia_audio_effects::dsp::DspValue<'static>)>(),
                )
            })
            .ok_or_else(invalid_storage)?;
        for value in &effect.values {
            if let acacia_audio_effects::dsp::DspValue::Data(data) = value.borrowed() {
                bytes = bytes.checked_add(data.len()).ok_or_else(invalid_storage)?;
            }
        }
    }
    Ok(bytes as u64)
}

fn invalid_storage() -> AudioError {
    AudioError::InvalidParameter {
        name: "event playback",
        reason: "preset storage exceeds the addressable range",
    }
}

#[cfg(test)]
#[path = "../tests/event/voice_virtualization.rs"]
pub(crate) mod tests;
