use super::EventInstance;
use acacia_audio_clock::AudioFade;
use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::memory::MemoryReservation;
use acacia_audio_core::{AudioBusId, AudioClip, AudioError, AudioMemory, AudioMemoryCategory};
use acacia_audio_event_model::EventLayer;
use acacia_audio_mixer::state::options::AudioPlayOptions;
use acacia_audio_voice::voice::preset::EffectDefinitionInternal;

pub(super) struct PreparedEventVoiceOptions {
    options: AudioPlayOptions,
    preset: acacia_audio_voice::voice::preset::AudioPreset,
    parameters: acacia_audio_core::memory::buffer::DspBuffer<acacia_audio_source_graph::PresetParameters>,
    virtualization: acacia_audio_mixer::event::virtual_behavior::VirtualSettings,
    _storage: MemoryReservation,
}

impl acacia_audio_mixer_control::preset::PlayPresetOptions for PreparedEventVoiceOptions {
    fn preset(&self) -> Option<&acacia_audio_voice::voice::preset::AudioPreset> {
        Some(&self.preset)
    }
    fn preset_parameters(&self) -> Option<&[acacia_audio_source_graph::PresetParameters]> {
        Some(&self.parameters)
    }
    fn virtualization(&self) -> acacia_audio_mixer::event::virtual_behavior::VirtualSettings {
        self.virtualization
    }
}

impl std::ops::Deref for PreparedEventVoiceOptions {
    type Target = AudioPlayOptions;
    fn deref(&self) -> &AudioPlayOptions {
        &self.options
    }
}

impl std::ops::DerefMut for PreparedEventVoiceOptions {
    fn deref_mut(&mut self) -> &mut AudioPlayOptions {
        &mut self.options
    }
}

impl std::borrow::Borrow<AudioPlayOptions> for PreparedEventVoiceOptions {
    fn borrow(&self) -> &AudioPlayOptions {
        &self.options
    }
}

pub(super) struct EventVoiceOptions {
    pub bus: AudioBusId,
    pub volume: f32,
    pub playback_rate: f32,
    pub time_stretch: acacia_audio_voice::voice::time_stretch::AudioTimeStretchOptions,
    pub seconds: f64,
    pub at: acacia_audio_clock::AudioScheduledTime,
    pub fade: AudioFade,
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
        let storage = memory.reserve(AudioMemoryCategory::Dsp, storage_bytes(instance, markers)?)?;
        let parameters =
            acacia_audio_core::memory::buffer::DspBuffer::try_from_fn(instance.effects.len(), memory, |slot| {
                Ok(instance.effects[slot].schema.clone())
            })?;
        let mut effects = Vec::with_capacity(instance.effects.len());
        for (effect, definition) in instance.effects.iter().zip(&instance.definition.effects) {
            let mut parameters = Vec::with_capacity(effect.values.len());
            for (index, value) in effect.values.iter().enumerate() {
                parameters.push((index, value.borrowed().into_owned()));
            }
            effects.push(acacia_audio_voice::voice::preset::AudioEffectPreset {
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
        let playback_rate =
            (self.playback_rate * layer.map_or(1.0, |layer| layer.playback_rate)).clamp(1.0 / 16.0, 4.0);
        let time_stretch = self.time_stretch;
        let preset = acacia_audio_voice::voice::preset::AudioPreset {
            effects,
            sends,
            modulators: instance
                .modulators
                .map(|value| value.map(|value| value.definition))
                .to_vec(),
        };
        let options = {
            let mut options = AudioPlayOptions::default()
                .with_listeners(instance.effective_listeners())
                .with_concurrency(Default::default())
                .with_time_stretch(time_stretch)
                .with_use_clip_markers(false)
                .with_bus(self.bus)
                .with_volume(
                    (f64::from(self.volume) * f64::from(layer.map_or(1.0, |layer| layer.volume)))
                        .min(f64::from(f32::MAX)) as f32,
                )
                .with_playback_rate(playback_rate)
                .with_start_time(
                    (self.seconds
                        * if layer.is_some() {
                            f64::from(playback_rate) * f64::from(time_stretch.tempo)
                        } else {
                            1.0
                        })
                    .min(clip.frames as f64 / f64::from(clip.sample_rate)) as f32,
                )
                .with_priority(instance.definition.priority)
                .with_fade_in(self.fade)
                .with_marker_positions(marker_positions)
                .with_start_at(self.at.clone());
            options.spatializer = instance.definition.spatializer.clone();
            options.loop_region = instance
                .definition
                .timeline
                .loop_region
                .as_ref()
                .filter(|_| !instance.key_off)
                .map(|region| {
                    (f64::from(region.start) * f64::from(clip.sample_rate)).round() as u64
                        ..(f64::from(region.end) * f64::from(clip.sample_rate)).round() as u64
                });
            options.placement = super::update::offset_placement(
                instance.inherited.placement.or(instance.placement),
                instance.position,
                offset,
            );
            options
        };
        Ok(PreparedEventVoiceOptions {
            options,
            preset,
            parameters,
            virtualization: instance.definition.timeline.virtualization,
            _storage: storage,
        })
    }
}

fn storage_bytes(instance: &EventInstance, markers: bool) -> Result<u64, AudioError> {
    let mut bytes = instance.effects.len() * size_of::<acacia_audio_voice::voice::preset::AudioEffectPreset>()
        + instance.sends.iter().flatten().count() * size_of::<acacia_audio_voice::voice::routing::VoiceSend>()
        + acacia_audio_voice::voice::modulation::MAX_MODULATORS
            * size_of::<Option<acacia_audio_voice::voice::modulation::AudioModulator>>()
        + instance
            .definition
            .spatializer
            .as_ref()
            .map_or(0, |value| value.name().len());
    if markers {
        bytes += (instance.definition.timeline.markers.len() + instance.definition.timeline.actions.len())
            * size_of::<f32>();
    }
    for (effect, definition) in instance.effects.iter().zip(&instance.definition.effects) {
        bytes = bytes
            .checked_add(definition.effect.owned_bytes())
            .and_then(|bytes| {
                bytes.checked_add(
                    effect.values.len()
                        * size_of::<(usize, acacia_audio_effects::effects::AudioEffectParameterValue<'static>)>(),
                )
            })
            .ok_or_else(invalid_storage)?;
        for value in &effect.values {
            if let acacia_audio_effects::effects::AudioEffectParameterValue::Data(data) = value.borrowed() {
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
