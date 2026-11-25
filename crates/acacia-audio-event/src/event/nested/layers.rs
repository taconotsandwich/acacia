//! Children started by a layered event, one per layer naming an event. They play
//! beside the event's own voices for as long as they last, so none of them
//! projects its state onto the event the way a current child does.

use std::collections::BTreeMap;
use std::sync::Arc;

use acacia_loader::HandleState;

use super::{AudioEventId, AudioEvents, EventInstance, EventState, EventTick};
use crate::event::tick::VoiceControls;
use acacia_audio_clock::ScheduledTime;
use acacia_audio_core::AudioError;
use acacia_audio_event_model::{AudioEventDefinition, EventLayer};
use acacia_audio_voice::voice::group::MAX_GROUP_VOICES;

#[derive(Clone, Copy)]
pub(in crate::event) struct LayerChild {
    /// Index into the instrument's layers.
    pub layer: usize,
    pub id: AudioEventId,
}

/// The definitions of the layers naming an event, in layer order.
pub(in crate::event) type LoadedLayers = [Option<Arc<AudioEventDefinition>>; MAX_GROUP_VOICES];

impl AudioEvents {
    /// The definitions of the layers naming an event. None means one is still
    /// loading.
    pub(in crate::event) fn load_layer_events(
        &self,
        instance: &mut EventInstance,
        layers: &[EventLayer],
        tick: &mut EventTick<'_>,
    ) -> Result<Option<LoadedLayers>, AudioError> {
        let events = || layers.iter().filter_map(|layer| layer.event.as_deref());
        let pending = &mut instance.nested.pending_layers;
        let growth = pending.prepare_growth(events().count() - pending.len(), &self.memory)?;
        pending.commit_growth(growth);
        for event in events().skip(pending.len()) {
            pending.push_reserved((tick.resolve_event)(event)?);
        }
        let mut loaded = [const { None }; MAX_GROUP_VOICES];
        for (slot, handle) in loaded.iter_mut().zip(&*pending) {
            if matches!(handle.state(), HandleState::Failed | HandleState::Missing) {
                return Err(AudioError::InvalidEvent(handle.error().map_or_else(
                    || "layer event is missing".into(),
                    |error| error.to_string(),
                )));
            }
            let Some(definition) = handle.get() else {
                return Ok(None);
            };
            *slot = Some(definition);
        }
        Ok(Some(loaded))
    }

    /// Start one child per layer naming an event, all at `start`. Room for them
    /// in `children.layers` is already committed. A failure leaves the children
    /// started so far in place for the stopping event to stop.
    pub(in crate::event) fn start_layer_children(
        &mut self,
        id: AudioEventId,
        instance: &mut EventInstance,
        layers: &[EventLayer],
        definitions: LoadedLayers,
        start: &ScheduledTime,
    ) -> Result<(), AudioError> {
        let mut definitions = definitions.into_iter().flatten();
        for (layer, entry) in layers.iter().enumerate() {
            let Some(event) = entry.event.as_deref() else {
                continue;
            };
            let definition = definitions.next().expect("every layer event is loaded");
            let child = self.start_child_at(
                id,
                instance,
                definition,
                event,
                &BTreeMap::new(),
                Some(start.clone()),
            )?;
            instance
                .nested
                .children
                .layers
                .push_reserved(LayerChild { layer, id: child });
        }
        Ok(())
    }

    /// Hand each layer child the event's controls with its layer's applied.
    pub(in crate::event) fn project_layer_children(
        &mut self,
        instance: &EventInstance,
        layers: &[EventLayer],
        controls: &VoiceControls,
    ) {
        for child in &instance.nested.children.layers {
            let layer = &layers[child.layer];
            let control = controls.layers[child.layer];
            let volume = (f64::from(controls.volume * control.gain) * f64::from(layer.volume))
                .min(f64::from(f32::MAX));
            let playback_rate = (controls.playback_rate * control.rate * layer.playback_rate)
                .clamp(1.0 / 16.0, 4.0);
            self.project_onto(instance, child.id, volume as f32, playback_rate);
        }
    }

    /// Stop the children of an event that keeps its own timeline.
    pub(in crate::event) fn stop_independent_children(
        &mut self,
        instance: &EventInstance,
    ) -> Result<(), AudioError> {
        let children = &instance.nested.children;
        let layers = children.layers.iter().map(|child| child.id);
        for child in layers.chain(children.current) {
            if !matches!(
                self.state(child),
                EventState::Stopped | EventState::Stopping
            ) {
                self.stop(child, instance.stop_fade)?;
            }
        }
        Ok(())
    }

    /// Drop the children that ended of an event that keeps its own timeline. The
    /// event keeps their last error and sustains while any of them does.
    pub(super) fn reap_independent_children(&mut self, instance: &mut EventInstance) {
        let mut sustaining = false;
        instance
            .nested
            .children
            .layers
            .retain(|child| !self.reap_independent(child.id, &mut instance.error, &mut sustaining));
        if let Some(child) = instance.nested.children.current
            && self.reap_independent(child, &mut instance.error, &mut sustaining)
        {
            instance.nested.children.current = None;
        }
        if sustaining && instance.state == EventState::Playing {
            instance.state = EventState::Sustaining;
        }
    }

    /// Whether the child ended, in which case it is gone now.
    fn reap_independent(
        &mut self,
        id: AudioEventId,
        error: &mut Option<String>,
        sustaining: &mut bool,
    ) -> bool {
        let Some(child) = self.instances.get(&id) else {
            return true;
        };
        *sustaining |= child.state == EventState::Sustaining;
        let stopped = child.state == EventState::Stopped;
        if stopped {
            if let Some(message) = &child.error {
                *error = Some(message.clone());
            }
            self.retire_child(id);
        }
        stopped
    }
}
