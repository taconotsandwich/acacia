use acacia_audio_clock::Fade;
use acacia_audio_event_model::instrument::InstrumentInternal as _;
use std::collections::BTreeMap;
use std::sync::Arc;

use acacia_loader::Handle;

use super::tick::EventTick;
use super::{AudioEvents, EventInstance, EventState};
use acacia_audio_clock::ScheduledTime;
use acacia_audio_core::AudioError;
use acacia_audio_core::AudioEventId;
use acacia_audio_event_model::parameter_value::invalid;
use acacia_audio_event_model::{AudioEventDefinition, Instrument};
use acacia_audio_mixer::state::options::Placement;

mod layers;
pub(super) mod parameters;
mod reselect;
mod routing;
pub(super) mod storage;

pub(super) use layers::LayerChild;
pub(super) use reselect::ChildRequest;

/// The children an event owns. Unless the event keeps its own timeline, `current`
/// projects its state onto it. A retiring child was told to stop and finishes its fade alone; the
/// parent ends only after the last one is gone. A layer child follows the
/// parent's controls for as long as it plays, beside the parent's own voices.
pub(super) struct ChildSet {
    pub current: Option<AudioEventId>,
    pub retiring: acacia_audio_core::memory::vector::DspVec<AudioEventId>,
    pub layers: acacia_audio_core::memory::vector::DspVec<LayerChild>,
}

impl Default for ChildSet {
    fn default() -> Self {
        Self {
            current: None,
            retiring: acacia_audio_core::memory::vector::DspVec::retaining_capacity(),
            layers: acacia_audio_core::memory::vector::DspVec::retaining_capacity(),
        }
    }
}

impl ChildSet {
    pub fn is_empty(&self) -> bool {
        self.current.is_none() && self.retiring.is_empty() && self.layers.is_empty()
    }
}

/// What a selecting container wants to play and what it plays now. They differ
/// while the wanted child loads, and for as long as it cannot start.
#[derive(Default)]
pub(super) struct ChildSelection {
    pub wanted: Option<usize>,
    pub applied: Option<usize>,
}

#[derive(Default)]
pub(super) struct NestedState {
    pub inherit_parameters: bool,
    pub inherit_bus: bool,
    pub inherited_bus: Option<String>,
    pub inherited_parameters: acacia_audio_core::memory::buffer::DspBuffer<Option<f32>>,
    pub parent: Option<AudioEventId>,
    pub reference: String,
    pub children: ChildSet,
    pub ancestors: acacia_audio_core::memory::buffer::DspBuffer<Arc<AudioEventDefinition>>,
    pub pending: Option<Handle<AudioEventDefinition>>,
    /// The assets of the layers naming an event, in layer order, while they load.
    pub pending_layers: acacia_audio_core::memory::vector::DspVec<Handle<AudioEventDefinition>>,
    pub selection: ChildSelection,
    /// Fade of the first voice this event starts, in place of its own `fade_in`,
    /// when its parent brings it in through a crossfade.
    pub entry_fade: Option<Fade>,
    /// Seconds by which the entry after the current one overlaps the clip of a
    /// continuous sequence.
    pub entry_overlap: f32,
    pub _reference_storage: Option<acacia_audio_core::memory::MemoryReservation>,
}

pub(super) struct InheritedControls {
    pub listeners: Option<acacia_audio_spatial::spatial::listeners::ListenerSelection>,
    pub ducking: acacia_audio_mixer::event::ducking::DuckEnvelope,
    pub volume: f32,
    pub playback_rate: f32,
    pub tempo: f32,
    pub transpose_semitones: f32,
    pub paused: bool,
    pub placement: Option<Placement>,
}

impl Default for InheritedControls {
    fn default() -> Self {
        Self {
            listeners: None,
            ducking: Default::default(),
            volume: 1.0,
            playback_rate: 1.0,
            tempo: 1.0,
            transpose_semitones: 0.0,
            paused: false,
            placement: None,
        }
    }
}

impl AudioEvents {
    fn retire_child(&mut self, id: AudioEventId) {
        if let Some(child) = self.instances.remove(&id) {
            self.retired_definitions
                .insert_reserved(id, child.definition);
        }
    }

    fn reap_retiring_children(&mut self, instance: &mut EventInstance) {
        instance.nested.children.retiring.retain(|child| {
            let stopped = self.state(*child) == EventState::Stopped;
            if stopped {
                self.retire_child(*child);
            }
            !stopped
        });
    }

    /// Start a child owned by the event `id`. The event's current child stays
    /// current until `replace_child`, so a failure here leaves it playing.
    pub(super) fn start_child(
        &mut self,
        id: AudioEventId,
        instance: &EventInstance,
        definition: Arc<AudioEventDefinition>,
        event: &str,
        parameters: &BTreeMap<String, f32>,
    ) -> Result<AudioEventId, AudioError> {
        let at = instance.start_at.clone();
        self.start_child_at(id, instance, definition, event, parameters, at)
    }

    /// `start_child` at a time of the caller's choosing. None takes the next
    /// time the child's start quantization allows.
    pub(super) fn start_child_at(
        &mut self,
        id: AudioEventId,
        instance: &EventInstance,
        definition: Arc<AudioEventDefinition>,
        event: &str,
        parameters: &BTreeMap<String, f32>,
        at: Option<ScheduledTime>,
    ) -> Result<AudioEventId, AudioError> {
        let child = self.start_referenced(instance, definition, event, parameters, at)?;
        let child_instance = self.instances.get_mut(&child).expect("created child");
        child_instance.nested.parent = Some(id);
        child_instance.nested.entry_fade = instance.nested.entry_fade;
        Ok(child)
    }

    /// Make `next` the current child. The previous child, if any, retires with
    /// `fade`. Replacing one requires room for it in `children.retiring`:
    /// prepare that growth before `start_child` and commit it afterwards.
    pub(super) fn replace_child(
        &mut self,
        instance: &mut EventInstance,
        next: AudioEventId,
        fade: Fade,
    ) -> Result<(), AudioError> {
        if let Some(previous) = instance.nested.children.current {
            self.stop(previous, fade)?;
            instance.nested.children.retiring.push_reserved(previous);
        }
        instance.nested.children.current = Some(next);
        Ok(())
    }

    #[cfg(feature = "script-bridge")]
    pub fn marker(
        &self,
        id: AudioEventId,
        index: u32,
    ) -> Option<&acacia_audio_event_model::Marker> {
        self.instance(id)
            .filter(|instance| !instance.released)
            .map(|instance| instance.definition.as_ref())
            .or_else(|| self.retired_definitions.get(&id).map(Arc::as_ref))?
            .timeline
            .markers
            .get(index as usize)
    }

    /// The child is owned by this event. It can be controlled and queried, but
    /// only its parent may start or release it. None means it is not loaded yet.
    pub fn child(&self, id: AudioEventId) -> Result<Option<AudioEventId>, AudioError> {
        let instance = self
            .instance(id)
            .filter(|instance| !instance.released)
            .ok_or_else(|| invalid("unknown or released event"))?;
        Ok(instance.nested.children.current)
    }

    pub(super) fn voice_instance_mut(
        &mut self,
        id: AudioEventId,
    ) -> Result<&mut EventInstance, AudioError> {
        let instance = self.instance_mut(id)?;
        if !instance.definition.instrument.owns_voices() {
            return Err(invalid("this instrument has no voices to configure"));
        }
        Ok(instance)
    }

    pub(super) fn update_nested(
        &mut self,
        id: AudioEventId,
        instance: &mut EventInstance,
        tick: &mut EventTick<'_>,
        event: &str,
        parameters: &BTreeMap<String, f32>,
    ) -> Result<(), AudioError> {
        if matches!(instance.state, EventState::Created | EventState::Stopped) {
            return Ok(());
        }
        if instance.state == EventState::Stopping {
            return self.stop_children(id, instance);
        }
        if instance.nested.children.current.is_none() {
            if instance.paused() {
                return Ok(());
            }
            let request = ChildRequest {
                event,
                parameters,
                fade: Fade::NONE,
                at: None,
            };
            if !self.reselect_child(id, instance, tick, request)? {
                return Ok(());
            }
        }
        let child = instance
            .nested
            .children
            .current
            .expect("created nested event");
        self.project_controls(instance, tick, child)
    }

    /// The tick of a stopping parent: stop the current child, then wait for it
    /// and every retiring child before the parent ends.
    pub(super) fn stop_children(
        &mut self,
        id: AudioEventId,
        instance: &mut EventInstance,
    ) -> Result<(), AudioError> {
        if let Some(child_id) = instance.nested.children.current {
            if self.state(child_id) != EventState::Stopped {
                self.stop(child_id, instance.stop_fade)?;
                return Ok(());
            }
            self.retire_child(child_id);
            instance.nested.children.current = None;
        }
        if instance.nested.children.retiring.is_empty() {
            self.finish_parent(id, instance);
        }
        Ok(())
    }

    /// A parent's lifetime ends with its children, and its next start selects
    /// again from nothing.
    pub(super) fn finish_parent(&mut self, id: AudioEventId, instance: &mut EventInstance) {
        instance.nested.selection = Default::default();
        instance.nested.pending_layers.clear();
        instance.nested.entry_fade = None;
        self.finish_instance(id, instance);
    }

    /// Bring the current child up to date with the parent's controls. A child
    /// created in this tick is ticked later in the same update, so it starts
    /// from these values.
    pub(super) fn project_controls(
        &mut self,
        instance: &mut EventInstance,
        tick: &mut EventTick<'_>,
        child_id: AudioEventId,
    ) -> Result<(), AudioError> {
        if let Some(seconds) = instance.seek {
            self.set_timeline_position(child_id, seconds)?;
            instance.seek = None;
        }
        let (volume, playback_rate) = self.apply_automation(instance, tick.mixer)?;
        self.project_onto(instance, child_id, volume, playback_rate);
        Ok(())
    }

    /// Hand a child the parent's controls, with `volume` and `playback_rate` as
    /// what the child inherits for them.
    pub(super) fn project_onto(
        &mut self,
        instance: &EventInstance,
        child_id: AudioEventId,
        volume: f32,
        playback_rate: f32,
    ) {
        let time_stretch = self.effective_time_stretch(instance);
        let child = self
            .instances
            .get_mut(&child_id)
            .expect("parent retains its child");
        parameters::apply(instance, child);
        child.inherited = InheritedControls {
            listeners: instance.listener_override(),
            ducking: instance.ducking_envelope(self.concurrency.lock().clock.current_samples()),
            volume,
            playback_rate,
            tempo: time_stretch.tempo,
            transpose_semitones: time_stretch.transpose_semitones,
            paused: instance.paused(),
            placement: instance.inherited.placement.or(instance.placement),
        };
        if child.inherited.placement.is_some() {
            child.position = instance.position;
        }
        let speed = if child.inherited.placement.is_some() {
            instance.builtins[3]
        } else {
            child.builtins[3]
        };
        child.refresh_listener_builtins(&self.concurrency.lock().listeners, speed);
        if instance.key_off && !child.key_off {
            child.key_off_modulators();
        }
    }

    pub(super) fn refresh_nested(&mut self, id: AudioEventId, instance: &mut EventInstance) {
        self.reap_retiring_children(instance);
        if instance.definition.instrument.timeline_follows_output() {
            // The event keeps its own timeline and ends in its own tick.
            self.reap_independent_children(instance);
            return;
        }
        if let Some(child_id) = instance.nested.children.current {
            let Some(child) = self.instances.get(&child_id) else {
                return;
            };
            let state = child.state;
            instance.last_transition = child.last_transition.clone();
            instance.timeline = child.timeline_position();
            instance.start_at = child.start_at.clone();
            let delta = (child.played_seconds - instance.played_seconds).max(0.0);
            instance.played_seconds = child.played_seconds;
            for value in &mut instance.parameters {
                value.advance(delta as f32);
            }
            if let Some(error) = &child.error {
                instance.error = Some(error.clone());
            }
            if state != EventState::Stopped {
                if instance.state != EventState::Stopping {
                    instance.state = if state == EventState::Sustaining {
                        EventState::Sustaining
                    } else {
                        EventState::Playing
                    };
                }
                return;
            }
            self.retire_child(child_id);
            instance.nested.children.current = None;
        }
        if instance.definition.instrument.has_clip_timeline() {
            // A clip event ends in its own tick, once its voices have left too.
            if instance.music.shell && instance.retiring.is_empty() {
                instance.state = EventState::Stopping;
            }
            return;
        }
        if super::music::playlist_continues(instance) {
            // Between segments: the next tick starts or hands over to the next.
            return;
        }
        if instance.nested.children.retiring.is_empty() {
            self.finish_parent(id, instance);
        } else {
            // The content has ended; only fades remain. Starting a new child
            // here would replay the event under its own tail.
            instance.state = EventState::Stopping;
        }
    }
}
