use super::instance::EventVoice;
use super::{AudioEvents, EventInstance, Instrument};
use crate::{AudioClip, AudioError, AudioMixer, AudioState, BeatClock, PlayOptions};
use acacia_loader::{Handle, HandleState};

impl AudioEvents {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn start_layers(
        &mut self,
        instance: &mut EventInstance,
        audio: &mut AudioState,
        mixer: &AudioMixer,
        beat: &BeatClock,
        resolve: &mut impl FnMut(&str) -> Result<Handle<AudioClip>, AudioError>,
        volume: f32,
        pitch: f32,
    ) -> Result<(), AudioError> {
        let replacing = instance.spawned != 0;
        if (replacing && instance.seek.is_none()) || (!replacing && instance.paused()) {
            return Ok(());
        }
        let Instrument::Layered { layers } = &instance.definition.instrument else {
            unreachable!()
        };
        while instance.pending_layers.len() < layers.len() {
            instance
                .pending_layers
                .push(resolve(&layers[instance.pending_layers.len()].clip)?);
        }
        let mut clips = Vec::with_capacity(layers.len());
        for handle in &instance.pending_layers {
            if matches!(handle.state(), HandleState::Missing | HandleState::Failed) {
                return Err(AudioError::InvalidEvent(handle.error().map_or_else(
                    || "layer clip is missing".into(),
                    |error| error.to_string(),
                )));
            }
            let Some(clip) = handle.get() else {
                return Ok(());
            };
            clips.push(clip);
        }
        let bus = mixer
            .find_bus(&instance.definition.bus)
            .ok_or_else(|| AudioError::InvalidBus(instance.definition.bus.clone()))?;
        let start = if replacing {
            beat.clock_sample()
        } else {
            beat.quantize(
                instance
                    .requested_start
                    .unwrap_or(crate::Quantization::Immediate),
            )
        };
        let seek = instance.seek.unwrap_or(0.0);
        let fade = crate::Fade::linear(0.002);
        let placement = super::update::offset_placement(
            instance.inherited.placement.or(instance.placement),
            instance.position,
            glam::Vec3::ZERO,
        );
        let prepared: Vec<_> = clips
            .iter()
            .zip(layers)
            .map(|(clip, layer)| {
                (
                    clip.as_ref(),
                    PlayOptions {
                        preset: Some(crate::VoicePreset {
                            effects: instance.effects.clone(),
                            sends: instance.sends.iter().flatten().copied().collect(),
                            modulators: instance.modulators.to_vec(),
                        }),
                        use_clip_markers: false,
                        spatializer: instance.definition.spatializer.clone(),
                        bus,
                        volume: (f64::from(volume) * f64::from(layer.volume))
                            .min(f64::from(f32::MAX)) as f32,
                        pitch: (pitch * layer.pitch).clamp(1.0 / 16.0, 4.0),
                        start_seconds: (seek
                            * f64::from((pitch * layer.pitch).clamp(1.0 / 16.0, 4.0)))
                        .min(clip.frames as f64 / f64::from(clip.sample_rate))
                            as f32,
                        priority: instance.definition.priority,
                        fade_in: if replacing {
                            fade
                        } else {
                            instance.definition.fade_in
                        },
                        loop_region: instance
                            .definition
                            .timeline
                            .loop_region
                            .as_ref()
                            .filter(|_| !instance.key_off)
                            .map(|region| {
                                (f64::from(region.start) * f64::from(clip.sample_rate)).round()
                                    as u64
                                    ..(f64::from(region.end) * f64::from(clip.sample_rate)).round()
                                        as u64
                            }),
                        placement,
                        start_at: Some(start),
                        ..Default::default()
                    },
                )
            })
            .collect();
        let (voices, group_start) = if replacing {
            let old: Vec<_> = instance.voices.iter().map(|voice| voice.id).collect();
            audio.transition_event_group(
                &old,
                &prepared,
                instance.key_off,
                instance.paused(),
                fade,
            )?
        } else {
            audio.play_event_group(&prepared, instance.key_off)?
        };
        instance.voices.clear();
        for ((id, (_, options)), layer) in voices.into_iter().zip(prepared).zip(layers) {
            instance.voices.push(EventVoice {
                layer_volume: layer.volume,
                layer_pitch: layer.pitch,
                sends: instance.sends,
                modulators: instance.modulators,
                id,
                monitor: audio
                    .voice_monitor(id)
                    .expect("accepted layer has a monitor"),
                volume: options.volume,
                pitch: options.pitch,
                paused: instance.paused(),
                stop_sent: false,
                key_off_sent: instance.key_off,
                dropped_markers: 0,
                placement,
                offset: glam::Vec3::ZERO,
            });
        }
        instance.spawned = 1;
        instance.layer_start = Some(group_start);
        instance.start_sample = None;
        instance.requested_start = None;
        instance.seek = None;
        instance.timeline = seek;
        instance.initial_markers_sent = false;
        Ok(())
    }
}
