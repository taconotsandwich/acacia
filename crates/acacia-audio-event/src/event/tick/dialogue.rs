use super::EventTick;
use crate::event::nested::ChildRequest;
use crate::{event::AudioEvents, event::EventInstance, event::EventState};
use acacia_audio_clock::AudioFade;
use acacia_audio_core::AudioError;
use acacia_audio_core::AudioEventId;
use acacia_audio_event_model::dialogue::DialogueEvent;
use acacia_audio_event_model::dialogue::DialogueEventInternal as _;
use acacia_audio_mixer::event::parameter::ParameterKind;

impl AudioEvents {
    /// Dialogue picks one line at each start and plays it through. A label set
    /// after the pick waits for the next start.
    pub(super) fn update_dialogue(
        &mut self,
        id: AudioEventId,
        instance: &mut EventInstance,
        tick: &mut EventTick<'_>,
        dialogue: &DialogueEvent,
    ) -> Result<(), AudioError> {
        if matches!(instance.state, EventState::Created | EventState::Stopped) {
            return Ok(());
        }
        if instance.state == EventState::Stopping {
            return self.stop_children(id, instance);
        }
        if instance.nested.selection.applied.is_none() && !instance.paused() {
            self.start_line(id, instance, tick, dialogue)?;
        }
        match instance.nested.children.current {
            Some(child) => self.project_controls(instance, tick, child),
            None => Ok(()),
        }
    }

    /// Start the picked line, which holds across the ticks it takes to load.
    /// With nothing to play, the error stops this event and no other.
    fn start_line(
        &mut self,
        id: AudioEventId,
        instance: &mut EventInstance,
        tick: &mut EventTick<'_>,
        dialogue: &DialogueEvent,
    ) -> Result<(), AudioError> {
        let slot = match instance.nested.selection.wanted {
            Some(slot) => slot,
            None => self.pick_line(instance, dialogue),
        };
        let Some(event) = dialogue.event_at(slot) else {
            return Err(AudioError::InvalidEvent(
                "dialogue: no entry matches its arguments and it has no fallback".into(),
            ));
        };
        instance.nested.selection.wanted = Some(slot);
        let request = ChildRequest {
            event,
            parameters: &dialogue.child.parameters,
            fade: AudioFade::IMMEDIATE,
            at: None,
        };
        if self.reselect_child(id, instance, tick, request)? {
            instance.nested.selection.applied = Some(slot);
        }
        Ok(())
    }

    fn pick_line(&mut self, instance: &EventInstance, dialogue: &DialogueEvent) -> usize {
        match dialogue.best_path(|argument| self.argument_label(instance, argument)) {
            Some(path) => dialogue.weighted_entry(path, &mut self.random),
            None => dialogue.entries.len(),
        }
    }

    fn argument_label<'a>(&self, instance: &'a EventInstance, argument: &str) -> Option<&'a str> {
        let (_, definition) = instance.parameter_definition(argument)?;
        let ParameterKind::Labeled { labels, .. } = &definition.kind else {
            return None;
        };
        let value = self.parameter_for(instance, argument)?;
        labels.get(value as usize).map(String::as_str)
    }
}
