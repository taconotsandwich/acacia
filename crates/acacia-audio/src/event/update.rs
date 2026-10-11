use super::concurrency::ConcurrencyPlayback;
use super::instance::{AudioEventId, EventInstance, EventState, EventVoice};
use super::notices::AudioNotice;
use super::runtime::AudioEvents;
use super::{Instrument, SelectionMode};
use crate::clock::BeatNotice;
use crate::{AudioClip, AudioError, AudioMixer, AudioState, BeatClock, Fade};
use acacia_loader::{Handle, HandleState};

impl AudioEvents {
    pub fn update(
        &mut self,
        audio: &mut AudioState,
        mixer: &mut AudioMixer,
        beat: &mut BeatClock,
        mut resolve_clip: impl FnMut(&str) -> Result<Handle<AudioClip>, AudioError>,
        mut resolve_event: impl FnMut(&str) -> Result<Handle<super::AudioEventDefinition>, AudioError>,
        mut resolve_snapshot: impl FnMut(&str) -> Result<Handle<super::SnapshotData>, AudioError>,
    ) {
        let banks = audio.banks().clone();
        let mut resolve_clip =
            |path: &str| banks.resolve(path).unwrap_or_else(|| resolve_clip(path));
        let mut resolve_event =
            |path: &str| banks.resolve(path).unwrap_or_else(|| resolve_event(path));
        let mut resolve_snapshot = |path: &str| {
            banks
                .resolve(path)
                .unwrap_or_else(|| resolve_snapshot(path))
        };
        assert!(
            self.concurrency.is_same(&audio.concurrency),
            "AudioEvents must update with its owning AudioState"
        );
        if !self.retired_definitions.is_empty() {
            let mut count = 0;
            for id in self.notices.pending_marker_events() {
                self.pending_markers[count] = id;
                count += 1;
            }
            let pending = &mut self.pending_markers[..count];
            pending.sort_unstable();
            self.retired_definitions
                .retain(|id, _| pending.binary_search(id).is_ok());
        }
        let sample = beat.clock_sample();
        self.refresh_ducking(sample, beat.sample_rate());
        let rate = f64::from(beat.sample_rate());
        let seconds = self
            .last_sample
            .map_or(0.0, |last| sample.saturating_sub(last) as f64 / rate);
        self.last_sample = Some(sample);
        for global in self.globals.values_mut() {
            global.value.advance(seconds as f32);
        }
        let previous_dropped = self.beat_tracker.dropped_notices();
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
                    quantization,
                    index,
                    bar,
                    beat,
                    dsp_sample,
                } => AudioNotice::Subdivision {
                    quantization,
                    index,
                    bar,
                    beat,
                    dsp_sample,
                },
            });
        }
        self.notices.record_dropped(
            self.beat_tracker
                .dropped_notices()
                .saturating_sub(previous_dropped)
                .saturating_mul(2),
        );
        let mut cursor = AudioEventId(0);
        let mut action_budget = 1024;
        // IDs increase across child creation. Walking the table visits the
        // original instances before new children, each exactly once.
        loop {
            let Some(id) = self.instances.range_from(&cursor).next().map(|(id, _)| *id) else {
                break;
            };
            cursor = AudioEventId(id.0 + 1);
            let Some(mut instance) = self.instances.remove(&id) else {
                continue;
            };
            self.update_concurrency_member(id, &mut instance);
            self.updating += 1;
            let result = if matches!(instance.definition.instrument, Instrument::Command { .. }) {
                self.update_command_instrument(id, &mut instance, audio, beat, &mut resolve_event)
            } else if matches!(instance.definition.instrument, Instrument::Snapshot { .. }) {
                self.update_snapshot_instrument(
                    id,
                    &mut instance,
                    audio,
                    mixer,
                    beat,
                    &mut resolve_snapshot,
                )
            } else if matches!(instance.definition.instrument, Instrument::Nested { .. }) {
                self.update_nested(id, &mut instance, mixer, &mut resolve_event)
            } else {
                self.update_instance(
                    id,
                    &mut instance,
                    audio,
                    mixer,
                    beat,
                    (&mut resolve_clip, &mut resolve_event, &mut action_budget),
                )
            };
            if let Err(error) = result
                && !matches!(
                    error,
                    AudioError::CommandQueueFull | AudioError::NoVoiceSlot
                )
            {
                if let Some(observation) = instance
                    .last_transition
                    .as_mut()
                    .filter(|observation| observation.progress.is_none())
                {
                    observation.status.phase = crate::TransitionPhase::Rejected;
                }
                instance.error = Some(error.to_string());
                instance.state = EventState::Stopping;
                instance.stop_fade = Fade::NONE;
                if let Some(child) = instance.nested.child {
                    let _ = self.stop(child, Fade::NONE);
                }
            }
            self.updating -= 1;
            self.store_updated(id, instance);
        }
        let mut cursor = AudioEventId(self.next_id);
        // Descendants were created after their parents; project their final
        // states upward before refreshing the next earlier parent.
        loop {
            let Some(id) = self
                .instances
                .range_before(&cursor)
                .rev()
                .find_map(|(id, instance)| instance.nested.child.is_some().then_some(*id))
            else {
                break;
            };
            cursor = id;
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
        beat: &mut BeatClock,
        resolvers: (
            &mut impl FnMut(&str) -> Result<Handle<AudioClip>, AudioError>,
            &mut impl FnMut(&str) -> Result<Handle<super::AudioEventDefinition>, AudioError>,
            &mut usize,
        ),
    ) -> Result<(), AudioError> {
        let (resolve, resolve_event, action_budget) = resolvers;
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
        self.update_timeline_actions(instance, resolve_event, action_budget)?;
        instance
            .voices
            .retain(|voice| !voice.monitor.read().state.is_terminal());
        instance
            .retiring
            .retain(|voice| !voice.monitor.read().state.is_terminal());
        if instance.state == EventState::Stopping {
            for voice in instance
                .voices
                .iter_mut()
                .chain(instance.retiring.iter_mut())
            {
                if !voice.stop_sent {
                    audio.stop(voice.id, instance.stop_fade)?;
                    voice.stop_sent = true;
                }
            }
            if instance.voices.is_empty() && instance.retiring.is_empty() {
                self.finish_instance(id, instance);
            }
            return Ok(());
        }
        self.evaluate_transitions(instance)?;
        let defer_transition = Self::apply_transition_cancellation(instance, audio);
        let (volume, playback_rate) = self.apply_automation(instance, mixer)?;
        let ducking = instance
            .ducking_envelope(sample)
            .snapshot(sample, beat.sample_rate());
        let layered = matches!(instance.definition.instrument, Instrument::Layered { .. });
        let paused = instance.paused();
        let time_stretch = self.effective_time_stretch(instance);
        let placement = instance.inherited.placement.or(instance.placement);
        let listeners = instance.effective_listeners();
        for voice in instance
            .voices
            .iter_mut()
            .chain(instance.retiring.iter_mut())
            .chain(
                instance
                    .transition
                    .iter_mut()
                    .flat_map(|request| request.source_voices_mut()),
            )
            .filter(|voice| !voice.monitor.read().state.is_terminal())
        {
            if voice.listeners != listeners {
                audio.set_voice_listeners(voice.id, listeners)?;
                voice.listeners = listeners;
            }
            let volume =
                (f64::from(volume) * f64::from(voice.layer_volume)).min(f64::from(f32::MAX)) as f32;
            let playback_rate = (playback_rate * voice.layer_playback_rate).clamp(1.0 / 16.0, 4.0);
            if voice.ducking_gain != ducking.target {
                audio.set_event_ducking(voice.id, ducking)?;
                voice.ducking_gain = ducking.target;
            }
            super::effects::sync_effects(voice.id, &instance.effects, audio)?;
            super::routing::sync_sends(voice, &instance.sends, audio)?;
            if instance.key_off && !voice.key_off_sent {
                audio.key_off(voice.id)?;
                voice.key_off_sent = true;
            }
            super::modulation::sync_modulators(voice, &instance.modulators, audio)?;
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
            if voice.playback_rate != playback_rate {
                audio.set_playback_rate(voice.id, playback_rate)?;
                voice.playback_rate = playback_rate;
            }
            if voice.time_stretch != time_stretch {
                audio.set_time_stretch(voice.id, time_stretch)?;
                voice.time_stretch = time_stretch;
            }
            let placement = offset_placement(placement, instance.position, voice.offset);
            if voice.placement != placement {
                if let Some(placement) = placement {
                    audio.set_placement(voice.id, placement)?;
                }
                voice.placement = placement;
            }
        }
        if !layered && !instance.voices.is_empty() {
            instance.seek = None;
        }
        if !defer_transition {
            self.prepare_transition(instance, audio, mixer, beat, resolve, volume, playback_rate)?;
        }
        if layered {
            self.start_layers(instance, audio, mixer, beat, resolve, volume, playback_rate)?;
            if instance.spawned != 0
                && instance.voices.is_empty()
                && instance.retiring.is_empty()
                && instance.transition.is_none()
                && instance.timeline_actions.is_empty()
            {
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
            if instance.start_at.is_some() && instance.next_spawn > instance.timeline + 0.05 {
                break;
            }
            let Some(clip) = self.resolve_instrument(id, instance, sample, resolve)? else {
                break;
            };
            let start = instance.scheduled_start(audio, beat)?;
            let bus = mixer
                .find_bus(instance.bus())
                .ok_or_else(|| AudioError::InvalidBus(instance.bus().to_owned()))?;
            let storage = instance.voices.prepare_growth(1, &self.memory)?;
            let options = super::voice_options::EventVoiceOptions {
                time_stretch,
                bus,
                volume,
                playback_rate,
                seconds: instance.seek.unwrap_or(0.0),
                at: start.offset_frames((instance.next_spawn * rate) as u64),
                fade: instance.definition.fade_in,
            }
            .build(
                instance,
                &clip,
                None,
                instance.pending_offset,
                !matches!(instance.definition.instrument, Instrument::Scatterer { .. }),
                &self.memory,
            )?;
            let voice = audio.play_event_voice(&clip, &options, instance.key_off, ducking)?;
            instance.voices.commit_growth(storage);
            instance.voices.push_reserved(EventVoice {
                listeners: options.listeners,
                time_stretch: options.time_stretch,
                ducking_gain: ducking.target,
                layer_volume: 1.0,
                layer_playback_rate: 1.0,
                sends: instance.sends,
                modulators: instance.modulators,
                id: voice,
                monitor: audio
                    .voice_monitor(voice)
                    .expect("accepted voice has a monitor"),
                volume,
                playback_rate,
                paused: false,
                stop_sent: false,
                key_off_sent: instance.key_off,
                dropped_markers: 0,
                placement: options.placement,
                offset: instance.pending_offset,
            });
            instance.start_at = Some(start);
            instance.requested_start = None;
            if matches!(instance.definition.instrument, Instrument::Scatterer { .. }) {
                instance.pending_clip = None;
            }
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
        if (instance.spawned >= count || instance.key_off)
            && instance.voices.is_empty()
            && instance.retiring.is_empty()
            && instance.transition.is_none()
            && instance.timeline_actions.is_empty()
        {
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
                    let selection_state = self.selections.prepare(
                        &instance.definition.name,
                        *selection,
                        clips.len(),
                        &self.memory,
                    )?;
                    &clips[selection_state.choose(*selection, clips.len(), &mut self.random)]
                }
                Instrument::Scatterer { clips, spread, .. } => {
                    let selection = self.selections.prepare(
                        &instance.definition.name,
                        SelectionMode::Random,
                        clips.len(),
                        &self.memory,
                    )?;
                    let angle = self.random.unit() * std::f32::consts::TAU;
                    let radius = self.random.unit().sqrt() * spread;
                    instance.pending_offset =
                        glam::Vec3::new(angle.cos() * radius, 0.0, angle.sin() * radius);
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
        {
            let mut concurrency = self.concurrency.lock();
            concurrency.members.remove(&ConcurrencyPlayback::Event(id));
            concurrency
                .forced_stops
                .remove(&ConcurrencyPlayback::Event(id));
        }
        instance.state = EventState::Stopped;
        if let Some(observation) = instance
            .last_transition
            .as_mut()
            .filter(|observation| observation.progress.is_none())
        {
            observation.status.start_sample = instance
                .transition
                .as_ref()
                .and_then(|request| request.at.as_ref())
                .map(crate::ScheduledTime::dsp_sample);
            if observation.status.phase == crate::TransitionPhase::Preparing {
                observation.status.phase = crate::TransitionPhase::Cancelled;
            }
        }
        instance.transition = None;
        instance.retiring.clear();
        instance.transition_matches.fill(false);
        instance.pending_clip = None;
        instance.pending_layers.clear();
        instance.layer_start = None;
        instance.start_at = None;
        instance.nested.pending = None;
        instance.snapshot.reset();
        instance.timeline_actions.clear();
        instance.seek = None;
        instance.programmer_clip = None;
        instance.bank_leases = Default::default();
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
        if instance.paused()
            || instance
                .start_at
                .as_ref()
                .is_none_or(|start| start.dsp_sample() > sample)
        {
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
        for (index, action) in instance.definition.timeline.actions.iter().enumerate() {
            let position = f64::from(action.position_seconds);
            if (position > previous || (position == previous && !instance.initial_markers_sent))
                && position <= instance.timeline
            {
                instance.timeline_actions.push(
                    index,
                    sample.saturating_sub(((instance.timeline - position) * rate).round() as u64),
                );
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
