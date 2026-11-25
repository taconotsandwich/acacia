//! A transition into another event. The destination starts as a child of the
//! source, waits for its sample, and takes over there. The source's id stays the
//! handle for the whole chain and later hops start under that same event, so a
//! long chain stays one level deep and each predecessor is released as it ends.

use acacia_audio_clock::Fade;
use acacia_audio_clock::clock::beat_clock::BeatClockInternal;
use acacia_audio_device::event::instrument::InstrumentInternal as _;
use acacia_audio_device::event::transition::TransitionDestinationInternal as _;
use std::collections::BTreeMap;
use std::sync::Arc;

use acacia_loader::{Handle, HandleState};

use super::boundary::music_boundary;
use super::instrument::{destination_start, instrument_ready};
use crate::event::tick::EventTick;
use crate::{event::AudioEvents, event::EventInstance, event::EventState};
use acacia_audio_clock::{Quantization, ScheduledTime};
use acacia_audio_core::AudioError;
use acacia_audio_device::AudioState;
use acacia_audio_device::ConcurrencyPlayback;
use acacia_audio_device::{
    AudioEventDefinition, EventTransition, Instrument, TransitionDestination,
    event::stinger::MusicSync,
};
use acacia_audio_mixer::event::AudioEventId;
use acacia_audio_mixer::{event::TransitionLatePolicy, event::transition_status::TransitionPhase};

/// The part of a pending transition that is specific to an event destination.
pub(in crate::event) struct EventJump {
    /// Index of the transition in the source's timeline.
    transition: usize,
    pending: Option<Handle<AudioEventDefinition>>,
    /// The started destination, until it takes over. It stays outside the
    /// source's `ChildSet` so nothing projects it onto the source yet.
    held: Option<AudioEventId>,
    /// The source's voices have their stop at the boundary, and the renderer has
    /// no way to take that back.
    pub(super) stop_sent: bool,
    /// When a pause took hold of the bridge, until the resume moves it.
    pub(super) paused_at: Option<u64>,
}

impl EventJump {
    /// The jump `transition` asks for, when its destination is an event.
    pub fn of(index: usize, transition: &EventTransition) -> Option<Self> {
        transition.destination.event().map(|_| Self {
            transition: index,
            pending: None,
            held: None,
            stop_sent: false,
            paused_at: None,
        })
    }

    pub fn stop_sent(&self) -> bool {
        self.stop_sent
    }

    pub fn take_held(&mut self) -> Option<AudioEventId> {
        self.held.take()
    }
}

/// Where and how a music child comes in.
pub(in crate::event) struct MusicEntry<'a> {
    pub event: &'a str,
    pub seconds: f64,
    pub fade: Fade,
    pub at: ScheduledTime,
}

/// The clip position a destination enters at: its marker, or else its entry cue,
/// plus the offset. Resolved before anything starts so a bad name leaves the
/// source playing.
pub(in crate::event) fn entry_seconds(
    definition: &AudioEventDefinition,
    marker: Option<&str>,
    offset_seconds: f64,
) -> Result<f64, AudioError> {
    let timeline = &definition.timeline;
    let start = match marker {
        Some(name) => timeline
            .markers
            .iter()
            .find(|marker| marker.name == name)
            .map(|marker| f64::from(marker.position_seconds))
            .ok_or_else(|| {
                AudioError::InvalidEvent(format!("destination has no marker named '{name}'"))
            })?,
        None => timeline
            .cues
            .as_ref()
            .map_or(0.0, |cues| cues.entry_seconds),
    };
    let seconds = start + offset_seconds;
    if seconds != 0.0 && !definition.instrument.has_seekable_timeline() {
        return Err(AudioError::InvalidEvent(
            "destination has no timeline to enter past its start".into(),
        ));
    }
    Ok(seconds)
}

/// Stop the event's voices at `at`, each once. A voice that started since the
/// last call gets its stop too.
pub(in crate::event) fn stop_event_voices_at(
    instance: &mut EventInstance,
    audio: &mut AudioState,
    at: &ScheduledTime,
    fade: Fade,
) -> Result<(), AudioError> {
    for voice in instance
        .voices
        .iter_mut()
        .filter(|voice| !voice.stop_sent && !voice.monitor.read().state.is_terminal())
    {
        audio.stop_at(voice.id, at.clone(), fade)?;
        voice.stop_sent = true;
    }
    Ok(())
}

/// The controls a destination inherits. The source's own automation stays with
/// the source's content.
pub(super) fn inherited_controls(instance: &EventInstance) -> (f32, f32) {
    let volume = (f64::from(instance.volume) * f64::from(instance.inherited.volume))
        .min(f64::from(f32::MAX)) as f32;
    let playback_rate =
        (instance.playback_rate * instance.inherited.playback_rate).clamp(1.0 / 16.0, 4.0);
    (volume, playback_rate)
}

fn set_phase(instance: &mut EventInstance, phase: TransitionPhase) {
    if let Some(observation) = &mut instance.last_transition {
        observation.status.phase = phase;
    }
}

/// The boundary the pending jump asks for, from where the source is now.
fn jump_boundary(
    instance: &EventInstance,
    transition: usize,
    quantization: Quantization,
    tick: &mut EventTick<'_>,
) -> Result<Option<ScheduledTime>, AudioError> {
    let destination = &instance.definition.timeline.transitions[transition].destination;
    let TransitionDestination::Event { sync, .. } = destination else {
        unreachable!("an event jump comes from an event destination");
    };
    let sync: &MusicSync = sync;
    music_boundary(instance, sync, quantization, tick.audio, tick.beat)
}

impl AudioEvents {
    /// One tick of the event's transition into another event. True means the
    /// event has handed over, so this tick has no more to do for its voices.
    pub(in crate::event) fn update_event_transition(
        &mut self,
        id: AudioEventId,
        instance: &mut EventInstance,
        tick: &mut EventTick<'_>,
    ) -> Result<bool, AudioError> {
        if let Some(held) = instance.music.superseded.take() {
            self.retire_destination(instance, held)?;
        }
        if instance.music.shell {
            self.tick_shell(instance, tick)?;
            return Ok(true);
        }
        if instance.music.held {
            return Ok(false);
        }
        let Some(request) = instance
            .transition
            .as_mut()
            .filter(|request| request.event.is_some())
        else {
            return Ok(false);
        };
        if request.cancel_requested {
            // The generic cancellation below finishes the request.
            let held = request.event.as_mut().and_then(EventJump::take_held);
            if let Some(held) = held {
                self.retire_destination(instance, held)?;
            }
            return Ok(false);
        }
        if request.previous.is_some() || instance.spawned == 0 {
            return Ok(false);
        }
        match self.advance_jump(id, instance, tick) {
            Err(error)
                if !matches!(
                    error,
                    AudioError::CommandQueueFull | AudioError::NoVoiceSlot
                ) =>
            {
                let held = instance
                    .transition
                    .as_mut()
                    .and_then(|request| request.event.as_mut())
                    .and_then(EventJump::take_held);
                if let Some(held) = held {
                    self.retire_destination(instance, held)?;
                }
                let voice = instance
                    .transition
                    .as_mut()
                    .and_then(|request| request.instrument_voice.take());
                if let Some(voice) = voice {
                    instance.retiring.push_reserved(voice);
                }
                Self::reject_transition(instance, &error);
                Ok(false)
            }
            result => result,
        }
    }

    /// The Stopping side of the same: a stopping event takes its destination
    /// with it, and an immediate stop replaces the scheduled one.
    pub(in crate::event) fn stop_event_destination(
        &mut self,
        instance: &mut EventInstance,
    ) -> Result<(), AudioError> {
        if let Some(held) = instance.music.superseded.take() {
            self.retire_destination(instance, held)?;
        }
        if instance.music.shell {
            if let Some(child) = instance.nested.children.current
                && !matches!(
                    self.state(child),
                    EventState::Stopped | EventState::Stopping
                )
            {
                self.stop(child, instance.stop_fade)?;
            }
            return self.stop_chain_tails(instance);
        }
        let Some(request) = instance.transition.as_mut() else {
            return Ok(());
        };
        let Some(jump) = request.event.take() else {
            return Ok(());
        };
        if let Some(mut voice) = request.instrument_voice.take() {
            voice.stop_sent = false;
            instance.retiring.push_reserved(voice);
        }
        if jump.stop_sent {
            for voice in &mut instance.voices {
                voice.stop_sent = false;
            }
        }
        if let Some(held) = jump.held {
            self.retire_destination(instance, held)?;
        }
        Ok(())
    }

    /// Start `definition` as a music child of `owner`, waiting for `entry.at`. It
    /// is not part of the owner's `ChildSet`: the caller decides when it takes
    /// over, and clears `music.held` then.
    pub(in crate::event) fn start_music_child(
        &mut self,
        owner_id: AudioEventId,
        owner: &EventInstance,
        definition: Arc<AudioEventDefinition>,
        entry: MusicEntry<'_>,
        parameters: &BTreeMap<String, f32>,
    ) -> Result<AudioEventId, AudioError> {
        let child =
            self.start_reference(owner, definition, entry.event, parameters, Some(entry.at))?;
        let instance = self.instances.get_mut(&child).expect("created child");
        instance.nested.parent = Some(owner_id);
        instance.music.held = true;
        if entry.fade.seconds > 0.0 {
            instance.nested.entry_fade = Some(entry.fade);
        }
        if entry.seconds > 0.0 {
            instance.seek = Some(entry.seconds);
            instance.timeline = entry.seconds;
        }
        Ok(child)
    }

    /// Whether a started music child is certain to sound at its scheduled start.
    pub(in crate::event) fn destination_ready(&self, id: AudioEventId) -> bool {
        let Some(destination) = self.instances.get(&id) else {
            return true;
        };
        if destination.state == EventState::Stopped
            || matches!(
                destination.definition.instrument,
                Instrument::Command { .. } | Instrument::Snapshot { .. }
            )
        {
            return true;
        }
        if destination.definition.instrument.owns_voices() {
            return destination.spawned > 0;
        }
        destination
            .nested
            .children
            .current
            .is_some_and(|child| self.destination_ready(child))
    }

    /// Tick a music child and whatever it just started, out of turn. Its start and
    /// the stop of what it replaces then reach the renderer together, however
    /// close the boundary is and whatever block size follows.
    pub(in crate::event) fn tick_destination(
        &mut self,
        id: AudioEventId,
        tick: &mut EventTick<'_>,
    ) -> Result<(), AudioError> {
        let mut next = Some(id);
        while let Some(id) = next {
            let Some(mut destination) = self.instances.remove(&id) else {
                break;
            };
            self.updating += 1;
            let result = self.tick_instance(id, &mut destination, tick);
            self.updating -= 1;
            next = destination.nested.children.current;
            self.instances.insert_reserved(id, destination);
            result?;
        }
        Ok(())
    }

    pub(in crate::event) fn retire_destination(
        &mut self,
        instance: &mut EventInstance,
        held: AudioEventId,
    ) -> Result<(), AudioError> {
        self.stop(held, instance.stop_fade)?;
        instance.nested.children.retiring.push_reserved(held);
        Ok(())
    }

    /// The event that owns the chain `instance` is part of, unless that is itself.
    fn chain_owner(&self, instance: &EventInstance) -> Option<AudioEventId> {
        instance.nested.parent.filter(|parent| {
            self.instances
                .get(parent)
                .is_some_and(|owner| owner.music.shell)
        })
    }

    fn advance_jump(
        &mut self,
        id: AudioEventId,
        instance: &mut EventInstance,
        tick: &mut EventTick<'_>,
    ) -> Result<bool, AudioError> {
        if self.hold_bridge(instance, tick)? {
            return Ok(false);
        }
        let held = instance
            .transition
            .as_ref()
            .and_then(|request| request.event.as_ref())
            .and_then(|jump| jump.held);
        let held = match held {
            Some(held) => held,
            None => match self.start_destination(id, instance, tick)? {
                Some(held) => held,
                None => return Ok(false),
            },
        };
        let (volume, playback_rate) = inherited_controls(instance);
        self.project_onto(instance, held, volume, playback_rate);
        let stop_sent = self.schedule_source_stop(instance, tick, held)?;
        if !stop_sent {
            return Ok(false);
        }
        let request = instance.transition.as_ref().expect("pending transition");
        let start = destination_start(request, tick.beat.sample_rate()).dsp_sample();
        if tick.beat.clock_sample() < start {
            return Ok(false);
        }
        self.commit_jump(id, instance, held, start);
        Ok(true)
    }

    /// Start the destination once its definition has loaded and the boundary is
    /// known. None means not yet, and the source keeps playing.
    fn start_destination(
        &mut self,
        id: AudioEventId,
        instance: &mut EventInstance,
        tick: &mut EventTick<'_>,
    ) -> Result<Option<AudioEventId>, AudioError> {
        if instance.paused() {
            return Ok(None);
        }
        if !instrument_ready(instance, tick)? {
            set_phase(instance, TransitionPhase::WaitingForData);
            return Ok(None);
        }
        let source = Arc::clone(&instance.definition);
        let request = instance.transition.as_mut().expect("pending transition");
        let (quantization, fade) = (request.quantization, request.fade);
        let jump = request.event.as_mut().expect("event jump");
        let index = jump.transition;
        let TransitionDestination::Event {
            event,
            marker,
            offset_seconds,
            ..
        } = &source.timeline.transitions[index].destination
        else {
            unreachable!("an event jump comes from an event destination");
        };
        let unavailable = |reason: String| {
            AudioError::InvalidEvent(format!("transition destination '{event}': {reason}"))
        };
        if jump.pending.is_none() {
            jump.pending =
                Some((tick.resolve_event)(event).map_err(|error| unavailable(error.to_string()))?);
        }
        let handle = jump.pending.as_ref().expect("resolved destination");
        if matches!(handle.state(), HandleState::Failed | HandleState::Missing) {
            return Err(unavailable(handle.error().map_or_else(
                || "the event asset is missing".into(),
                |error| error.to_string(),
            )));
        }
        let Some(definition) = handle.get() else {
            set_phase(instance, TransitionPhase::WaitingForData);
            return Ok(None);
        };
        // After a pause in the bridge the departure is settled.
        let settled = request.at.clone().filter(|_| jump.stop_sent);
        let at = match settled {
            Some(at) => at,
            None => match jump_boundary(instance, index, quantization, tick)? {
                Some(at) => at,
                None => return Ok(None),
            },
        };
        let seconds = entry_seconds(&definition, marker.as_deref(), *offset_seconds)?;
        let request = instance.transition.as_mut().expect("pending transition");
        request.at = Some(at);
        let entry = MusicEntry {
            event,
            seconds,
            fade,
            at: destination_start(request, tick.beat.sample_rate()),
        };
        let held = self.start_under_owner(id, instance, definition, entry)?;
        let request = instance.transition.as_mut().expect("pending transition");
        request.seconds = seconds;
        request.event.as_mut().expect("event jump").held = Some(held);
        if let Some(observation) = &mut instance.last_transition {
            observation.status.phase = TransitionPhase::Preparing;
            observation.status.destination_seconds = seconds;
        }
        Ok(Some(held))
    }

    /// Start a destination under the chain's owner, with room reserved for what
    /// the hand-over and a retirement will need.
    fn start_under_owner(
        &mut self,
        id: AudioEventId,
        instance: &mut EventInstance,
        definition: Arc<AudioEventDefinition>,
        entry: MusicEntry<'_>,
    ) -> Result<AudioEventId, AudioError> {
        let growth = instance
            .nested
            .children
            .retiring
            .prepare_growth(1, &self.memory)?;
        instance.nested.children.retiring.commit_growth(growth);
        let parameters = BTreeMap::new();
        let Some(owner_id) = self.chain_owner(instance) else {
            return self.start_music_child(id, instance, definition, entry, &parameters);
        };
        let mut owner = self.instances.remove(&owner_id).expect("chain owner");
        self.updating += 1;
        let started = owner
            .nested
            .children
            .retiring
            .prepare_growth(1, &self.memory)
            .and_then(|growth| {
                owner.nested.children.retiring.commit_growth(growth);
                self.start_music_child(owner_id, &owner, definition, entry, &parameters)
            });
        self.updating -= 1;
        self.instances.insert_reserved(owner_id, owner);
        started
    }

    /// Stop the source at the boundary once the destination is certain to start
    /// there, so a late destination can move the boundary instead of leaving a
    /// gap. A kept deadline stops the source regardless. True once it is sent.
    fn schedule_source_stop(
        &mut self,
        instance: &mut EventInstance,
        tick: &mut EventTick<'_>,
        held: AudioEventId,
    ) -> Result<bool, AudioError> {
        let request = instance.transition.as_ref().expect("pending transition");
        let jump = request.event.as_ref().expect("event jump");
        let (index, quantization, policy) =
            (jump.transition, request.quantization, request.late_policy);
        if !jump.stop_sent {
            if instance.paused() {
                return Ok(false);
            }
            let clock = tick.beat.clock_sample();
            let at = request.at.as_ref().expect("selected boundary").dsp_sample();
            if !self.destination_ready(held) {
                if clock >= at && policy == TransitionLatePolicy::WaitForReady {
                    self.move_boundary(instance, index, quantization, tick, held)?;
                }
                self.tick_destination(held, tick)?;
            }
            let request = instance.transition.as_mut().expect("pending transition");
            let at = request.at.as_ref().expect("selected boundary").dsp_sample();
            let ready = self.destination_ready(held);
            let deadline = clock >= at && policy == TransitionLatePolicy::KeepDeadline;
            if !ready && !deadline {
                return Ok(false);
            }
            if !ready && request.bridge_seconds.is_none() {
                // It starts as soon as it can, not at a time already past.
                self.instances
                    .get_mut(&held)
                    .expect("held destination")
                    .start_at = None;
            }
            self.start_instrument(instance, tick)?;
            let request = instance.transition.as_mut().expect("pending transition");
            let jump = request.event.as_mut().expect("event jump");
            jump.stop_sent = true;
            set_phase(instance, TransitionPhase::Scheduled);
        }
        let request = instance.transition.as_ref().expect("pending transition");
        let at = request.at.clone().expect("selected boundary");
        let fade = request.fade;
        stop_event_voices_at(instance, tick.audio, &at, fade)?;
        self.schedule_instrument_stop(instance, tick)?;
        Ok(true)
    }

    fn move_boundary(
        &mut self,
        instance: &mut EventInstance,
        index: usize,
        quantization: Quantization,
        tick: &mut EventTick<'_>,
        held: AudioEventId,
    ) -> Result<(), AudioError> {
        let Some(at) = jump_boundary(instance, index, quantization, tick)? else {
            return Ok(());
        };
        let request = instance.transition.as_mut().expect("pending transition");
        request.at = Some(at);
        let start = destination_start(request, tick.beat.sample_rate());
        self.instances
            .get_mut(&held)
            .expect("held destination")
            .start_at = Some(start);
        Ok(())
    }

    /// The boundary has passed: the destination is the chain's current child now,
    /// and what still sounds of the instrument is the source's tail.
    fn commit_jump(
        &mut self,
        id: AudioEventId,
        instance: &mut EventInstance,
        held: AudioEventId,
        start: u64,
    ) {
        let mut request = instance.transition.take().expect("pending transition");
        if let Some(observation) = &mut instance.last_transition {
            observation.status.phase = TransitionPhase::Started;
            observation.status.start_sample = Some(start);
        }
        if let Some(voice) = request.instrument_voice.take() {
            instance.retiring.push_reserved(voice);
        }
        let destination = self.instances.get_mut(&held).expect("held destination");
        destination.music.held = false;
        destination.last_transition = instance.last_transition.clone();
        if let Some(owner_id) = self.chain_owner(instance) {
            let owner = self.instances.get_mut(&owner_id).expect("chain owner");
            owner.nested.children.retiring.push_reserved(id);
            owner.nested.children.current = Some(held);
            instance.stop_fade = request.fade;
            if instance.retiring.is_empty() {
                instance.state = EventState::Stopping;
                return;
            }
        } else {
            instance.nested.children.current = Some(held);
            instance.stop_fade = request.fade;
        }
        instance.music.shell = true;
        instance.layer_start = None;
        instance.start_at = None;
        // The destination competes for concurrency now, not this tail.
        self.concurrency
            .lock()
            .members
            .remove(&ConcurrencyPlayback::Event(id));
    }
}
