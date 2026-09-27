use super::instance::{AudioEventId, EventInstance, EventState, EventVoice};
use super::notices::AudioNotice;
use super::runtime::AudioEvents;
use super::{Instrument, SelectionMode};
use crate::clock::BeatNotice;
use crate::{AudioClip, AudioError, AudioMixer, AudioState, BeatClock, Fade, PlayOptions};
use acacia_loader::{Handle, HandleState};

impl AudioEvents {
    pub fn update(
        &mut self,
        audio: &mut AudioState,
        mixer: &mut AudioMixer,
        beat: &BeatClock,
        mut resolve_clip: impl FnMut(&str) -> Result<Handle<AudioClip>, AudioError>,
        mut resolve_event: impl FnMut(&str) -> Result<Handle<super::AudioEventDefinition>, AudioError>,
        mut resolve_snapshot: impl FnMut(&str) -> Result<Handle<super::SnapshotData>, AudioError>,
    ) {
        let pending: std::collections::HashSet<_> = self.notices.pending_marker_events().collect();
        self.retired_definitions
            .retain(|id, _| pending.contains(id));
        let sample = beat.clock_sample();
        let rate = f64::from(beat.sample_rate());
        let seconds = self
            .last_sample
            .map_or(0.0, |last| sample.saturating_sub(last) as f64 / rate);
        self.last_sample = Some(sample);
        for global in self.globals.values_mut() {
            global.value.advance(seconds as f32);
        }
        for notice in self.beat_tracker.poll(beat) {
            self.notices.push(match notice {
                BeatNotice::Beat {
                    beat,
                    bar,
                    beat_in_bar,
                    dsp_sample,
                } => AudioNotice::Beat {
                    beat,
                    bar,
                    beat_in_bar,
                    dsp_sample,
                },
                BeatNotice::Bar { bar, dsp_sample } => AudioNotice::Bar { bar, dsp_sample },
                BeatNotice::Subdivision {
                    division,
                    index,
                    bar,
                    beat,
                    dsp_sample,
                } => AudioNotice::Subdivision {
                    division,
                    index,
                    bar,
                    beat,
                    dsp_sample,
                },
            });
        }
        let mut ids: std::collections::VecDeque<_> = self.instances.keys().copied().collect();
        while let Some(id) = ids.pop_front() {
            let Some(mut instance) = self.instances.remove(&id) else {
                continue;
            };
            self.updating += 1;
            let first_new_id = self.next_id;
            let result = if matches!(instance.definition.instrument, Instrument::Command { .. }) {
                self.update_command_instrument(id, &mut instance, beat, &mut resolve_event)
            } else if matches!(instance.definition.instrument, Instrument::Snapshot { .. }) {
                self.update_snapshot_instrument(
                    id,
                    &mut instance,
                    mixer,
                    beat,
                    &mut resolve_snapshot,
                )
            } else if matches!(instance.definition.instrument, Instrument::Nested { .. }) {
                self.update_nested(id, &mut instance, mixer, &mut resolve_event)
            } else {
                self.update_instance(id, &mut instance, audio, mixer, beat, &mut resolve_clip)
            };
            if let Err(error) = result
                && !matches!(
                    error,
                    AudioError::CommandQueueFull | AudioError::NoVoiceSlot
                )
            {
                instance.error = Some(error.to_string());
                instance.state = EventState::Stopping;
                instance.stop_fade = Fade::NONE;
                if let Some(child) = instance.nested.child {
                    let _ = self.stop(child, Fade::NONE);
                }
            }
            self.updating -= 1;
            ids.extend(
                self.instances
                    .range(AudioEventId(first_new_id)..)
                    .map(|(id, _)| *id),
            );
            self.store_updated(id, instance);
        }
        let parents: Vec<_> = self
            .instances
            .iter()
            .rev()
            .filter(|(_, instance)| instance.nested.child.is_some())
            .map(|(id, _)| *id)
            .collect();
        for id in parents {
            let Some(mut instance) = self.instances.remove(&id) else {
                continue;
            };
            self.refresh_nested(id, &mut instance);
            self.store_updated(id, instance);
        }
        audio.reconcile_voices();
    }

    fn update_instance(
        &mut self,
        id: AudioEventId,
        instance: &mut EventInstance,
        audio: &mut AudioState,
        mixer: &mut AudioMixer,
        beat: &BeatClock,
        resolve: &mut impl FnMut(&str) -> Result<Handle<AudioClip>, AudioError>,
    ) -> Result<(), AudioError> {
        if matches!(instance.state, EventState::Created | EventState::Stopped) {
            return Ok(());
        }
        let sample = beat.clock_sample();
        let rate = f64::from(beat.sample_rate());
        let count = match instance.definition.instrument {
            Instrument::Scatterer { count, .. } => count,
            _ => 1,
        };
        self.update_progress(id, instance, mixer, sample, rate, count);
        instance
            .voices
            .retain(|voice| !voice.monitor.read().state.is_terminal());
        if instance.state == EventState::Stopping {
            for voice in &mut instance.voices {
                if !voice.stop_sent {
                    audio.stop(voice.id, instance.stop_fade)?;
                    voice.stop_sent = true;
                }
            }
            if instance.voices.is_empty() {
                self.finish_instance(id, instance);
            }
            return Ok(());
        }
        let (volume, pitch) = self.apply_automation(instance, mixer)?;
        let layered = matches!(instance.definition.instrument, Instrument::Layered { .. });
        let paused = instance.paused();
        let placement = instance.inherited.placement.or(instance.placement);
        for voice in &mut instance.voices {
            let volume =
                (f64::from(volume) * f64::from(voice.layer_volume)).min(f64::from(f32::MAX)) as f32;
            let pitch = (pitch * voice.layer_pitch).clamp(1.0 / 16.0, 4.0);
            super::effects::sync_effects(voice.id, &instance.effects, audio)?;
            super::routing::sync_sends(voice, &instance.sends, audio)?;
            for (slot, (current, desired)) in voice
                .modulators
                .iter_mut()
                .zip(instance.modulators)
                .enumerate()
            {
                if *current != desired {
                    audio.set_modulator(voice.id, slot, desired)?;
                    *current = desired;
                }
            }
            if instance.key_off && !voice.key_off_sent {
                audio.key_off(voice.id)?;
                voice.key_off_sent = true;
            }
            if voice.paused != paused {
                if paused {
                    audio.pause(voice.id)?;
                } else {
                    audio.resume(voice.id)?;
                }
                voice.paused = paused;
            }
            if voice.volume != volume {
                audio.set_volume(voice.id, volume, Fade::NONE)?;
                voice.volume = volume;
            }
            if voice.pitch != pitch {
                audio.set_pitch(voice.id, pitch)?;
                voice.pitch = pitch;
            }
            let placement = offset_placement(placement, instance.position, voice.offset);
            if voice.placement != placement {
                if let Some(placement) = placement {
                    audio.set_placement(voice.id, placement)?;
                }
                voice.placement = placement;
            }
            if let Some(seconds) = instance.seek.filter(|_| !layered) {
                match audio.seek(voice.id, seconds as f32) {
                    Ok(()) => {}
                    Err(AudioError::SeekOutOfRange { .. }) => {
                        audio.stop(voice.id, Fade::NONE)?;
                        voice.stop_sent = true;
                    }
                    Err(error) => return Err(error),
                }
            }
        }
        if !layered && !instance.voices.is_empty() {
            instance.seek = None;
        }
        if layered {
            self.start_layers(instance, audio, mixer, beat, resolve, volume, pitch)?;
            if instance.spawned != 0 && instance.voices.is_empty() {
                self.finish_instance(id, instance);
            }
            return Ok(());
        }
        if paused {
            return Ok(());
        }
        for _ in 0..64 {
            if instance.spawned >= count || (instance.key_off && instance.spawned > 0) {
                break;
            }
            if instance.start_sample.is_some() && instance.next_spawn > instance.timeline + 0.05 {
                break;
            }
            let Some(clip) = self.resolve_instrument(id, instance, sample, resolve)? else {
                break;
            };
            let start = instance.start_sample.unwrap_or_else(|| {
                beat.quantize(
                    instance
                        .requested_start
                        .unwrap_or(crate::Quantization::Immediate),
                )
            });
            let bus = mixer
                .find_bus(&instance.definition.bus)
                .ok_or_else(|| AudioError::InvalidBus(instance.definition.bus.clone()))?;
            let options = PlayOptions {
                preset: Some(crate::VoicePreset {
                    effects: instance.effects.clone(),
                    sends: instance.sends.iter().flatten().copied().collect(),
                    modulators: instance.modulators.to_vec(),
                }),
                use_clip_markers: false,
                spatializer: instance.definition.spatializer.clone(),
                bus,
                volume,
                pitch,
                start_seconds: instance.seek.unwrap_or(0.0) as f32,
                priority: instance.definition.priority,
                fade_in: instance.definition.fade_in,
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
                marker_positions: if matches!(
                    instance.definition.instrument,
                    Instrument::Scatterer { .. }
                ) {
                    Vec::new()
                } else {
                    instance
                        .definition
                        .timeline
                        .markers
                        .iter()
                        .map(|marker| marker.position_seconds)
                        .collect()
                },
                placement: offset_placement(placement, instance.position, instance.pending_offset),
                start_at: Some(start.saturating_add((instance.next_spawn * rate) as u64)),
                ..Default::default()
            };
            let voice = audio.play_event_voice(&clip, &options, instance.key_off)?;
            instance.voices.push(EventVoice {
                layer_volume: 1.0,
                layer_pitch: 1.0,
                sends: instance.sends,
                modulators: instance.modulators,
                id: voice,
                monitor: audio
                    .voice_monitor(voice)
                    .expect("accepted voice has a monitor"),
                volume,
                pitch,
                paused: false,
                stop_sent: false,
                key_off_sent: instance.key_off,
                dropped_markers: 0,
                placement: options.placement,
                offset: instance.pending_offset,
            });
            instance.start_sample = Some(start);
            instance.requested_start = None;
            instance.pending_clip = None;
            instance.seek = None;
            instance.spawned += 1;
            if let Instrument::Scatterer {
                interval_seconds: (min, max),
                ..
            } = instance.definition.instrument
            {
                instance.next_spawn += f64::from(min + (max - min) * self.random.unit());
            }
        }
        if (instance.spawned >= count || instance.key_off) && instance.voices.is_empty() {
            self.finish_instance(id, instance);
        }
        Ok(())
    }

    fn resolve_instrument(
        &mut self,
        id: AudioEventId,
        instance: &mut EventInstance,
        sample: u64,
        resolve: &mut impl FnMut(&str) -> Result<Handle<AudioClip>, AudioError>,
    ) -> Result<Option<std::sync::Arc<AudioClip>>, AudioError> {
        if let Instrument::Programmer { .. } = instance.definition.instrument {
            if let Some(clip) = &instance.programmer_clip {
                return Ok(Some(std::sync::Arc::new(clip.clone())));
            }
            if !instance.programmer_requested {
                self.notices.push(AudioNotice::ProgrammerRequest {
                    event: id,
                    dsp_sample: sample,
                });
                instance.programmer_requested = true;
            }
            return Ok(None);
        }
        if instance.pending_clip.is_none() {
            let path = match &instance.definition.instrument {
                Instrument::Single { clip } => clip,
                Instrument::Multi { clips, selection } => {
                    let selection_state = self
                        .selections
                        .entry(instance.definition.name.clone())
                        .or_default();
                    &clips[selection_state.choose(*selection, clips.len(), &mut self.random)]
                }
                Instrument::Scatterer { clips, spread, .. } => {
                    let angle = self.random.unit() * std::f32::consts::TAU;
                    let radius = self.random.unit().sqrt() * spread;
                    instance.pending_offset =
                        glam::Vec3::new(angle.cos() * radius, 0.0, angle.sin() * radius);
                    let selection = self
                        .selections
                        .entry(instance.definition.name.clone())
                        .or_default();
                    &clips[selection.choose(SelectionMode::Random, clips.len(), &mut self.random)]
                }
                Instrument::Programmer { .. }
                | Instrument::Layered { .. }
                | Instrument::Nested { .. }
                | Instrument::Command { .. }
                | Instrument::Snapshot { .. } => unreachable!(),
            };
            instance.pending_clip = Some(resolve(path)?);
        }
        let handle = instance
            .pending_clip
            .as_ref()
            .expect("resolved clip handle");
        if matches!(handle.state(), HandleState::Failed | HandleState::Missing) {
            return Err(AudioError::InvalidEvent(handle.error().map_or_else(
                || "event clip is missing".into(),
                |error| error.to_string(),
            )));
        }
        Ok(handle.get())
    }

    pub(super) fn finish_instance(&mut self, id: AudioEventId, instance: &mut EventInstance) {
        instance.state = EventState::Stopped;
        instance.pending_clip = None;
        instance.pending_layers.clear();
        instance.layer_start = None;
        instance.nested.pending = None;
        instance.snapshot = Default::default();
        instance.seek = None;
        instance.programmer_clip = None;
        instance.reset_parameters();
        self.notices.push(AudioNotice::EventStopped { event: id });
    }

    pub(super) fn emit_markers(
        &mut self,
        id: AudioEventId,
        instance: &mut EventInstance,
        previous: f64,
        sample: u64,
        rate: f64,
    ) {
        if instance.paused() || instance.start_sample.is_none_or(|start| start > sample) {
            return;
        }
        for (index, marker) in instance.definition.timeline.markers.iter().enumerate() {
            let position = f64::from(marker.position_seconds);
            if (position > previous || (position == previous && !instance.initial_markers_sent))
                && position <= instance.timeline
            {
                self.notices.push(AudioNotice::Marker {
                    event: id,
                    marker: index as u32,
                    dsp_sample: sample
                        .saturating_sub(((instance.timeline - position) * rate).round() as u64),
                });
            }
        }
        instance.initial_markers_sent = true;
    }
}

pub(super) fn offset_placement(
    placement: Option<crate::Placement>,
    position: Option<glam::Vec3>,
    offset: glam::Vec3,
) -> Option<crate::Placement> {
    #[cfg(not(any(feature = "dimension-2d", feature = "dimension-3d")))]
    let _ = (offset, position);
    placement.map(|placement| match placement {
        #[cfg(feature = "dimension-3d")]
        crate::Placement::At3D(position) => crate::Placement::At3D(position + offset),
        #[cfg(feature = "dimension-2d")]
        crate::Placement::At2D(position) => {
            crate::Placement::At2D(position + glam::Vec2::new(offset.x, offset.z))
        }
        #[cfg(feature = "dimension-3d")]
        crate::Placement::Attached3D(entity) => position
            .map_or(crate::Placement::Attached3D(entity), |position| {
                crate::Placement::At3D(position + offset)
            }),
        #[cfg(feature = "dimension-2d")]
        crate::Placement::Attached2D(entity) => {
            position.map_or(crate::Placement::Attached2D(entity), |position| {
                crate::Placement::At2D(position.truncate() + glam::Vec2::new(offset.x, offset.z))
            })
        }
    })
}
