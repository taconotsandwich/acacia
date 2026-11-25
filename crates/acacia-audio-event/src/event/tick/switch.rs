use super::EventTick;
use crate::event::nested::ChildRequest;
use crate::{event::AudioEvents, event::EventInstance, event::EventState};
use acacia_audio_core::AudioError;
use acacia_audio_core::AudioEventId;
use acacia_audio_device::event::switch::SwitchContainer;
use acacia_audio_device::event::switch::SwitchContainerInternal as _;
use acacia_audio_mixer::event::parameter::ParameterKind;

impl AudioEvents {
    pub(super) fn update_switch(
        &mut self,
        id: AudioEventId,
        instance: &mut EventInstance,
        tick: &mut EventTick<'_>,
        switch: &SwitchContainer,
    ) -> Result<(), AudioError> {
        if matches!(instance.state, EventState::Created | EventState::Stopped) {
            return Ok(());
        }
        if instance.state == EventState::Stopping {
            return self.stop_children(id, instance);
        }
        let wanted = self
            .switch_label(instance, switch)
            .and_then(|label| switch.slot(label));
        if instance.nested.selection.wanted != wanted {
            instance.nested.selection.wanted = wanted;
            instance.nested.pending = None;
            instance.error = None;
        }
        self.follow_selection(id, instance, tick, switch)?;
        match instance.nested.children.current {
            Some(child) => self.project_controls(instance, tick, child),
            None => Ok(()),
        }
    }

    fn switch_label<'a>(
        &self,
        instance: &'a EventInstance,
        switch: &SwitchContainer,
    ) -> Option<&'a str> {
        let (_, definition) = instance.parameter_definition(&switch.parameter)?;
        let ParameterKind::Labeled { labels, .. } = &definition.kind else {
            return None;
        };
        let value = self.parameter_for(instance, &switch.parameter)?;
        labels.get(value as usize).map(String::as_str)
    }

    /// Move the content toward what the label selects. A paused or released
    /// event holds what it plays and catches up if it can resume.
    fn follow_selection(
        &mut self,
        id: AudioEventId,
        instance: &mut EventInstance,
        tick: &mut EventTick<'_>,
        switch: &SwitchContainer,
    ) -> Result<(), AudioError> {
        let live = instance.nested.children.current.is_some();
        if instance.paused() || (live && instance.key_off) {
            return Ok(());
        }
        let wanted = instance.nested.selection.wanted;
        if wanted == instance.nested.selection.applied && (live || wanted.is_some()) {
            return Ok(());
        }
        let Some(event) = wanted.and_then(|slot| switch.event_at(slot)) else {
            // No case and no default: the event has nothing to play.
            if live {
                if let Err(error) = self.retire_current(instance, switch.crossfade) {
                    instance.error = Some(error.to_string());
                }
            } else if instance.nested.children.retiring.is_empty() {
                self.finish_parent(id, instance);
            }
            return Ok(());
        };
        let request = ChildRequest {
            event,
            parameters: &switch.child.parameters,
            fade: switch.crossfade,
            at: None,
        };
        if self.reselect_child(id, instance, tick, request)? {
            instance.nested.selection.applied = wanted;
        }
        Ok(())
    }
}
