use acacia_audio_event_model::command::EventCommandInternal as _;
use std::collections::VecDeque;
use std::sync::Arc;

use acacia_core::AssetState;
use acacia_loader::Handle;

use super::{AudioEvents, EventInstance, EventState};
use acacia_audio_core::AudioError;
use acacia_audio_event_model::AudioEvent;

const MAX_PENDING_ACTIONS: usize = 4096;

#[derive(Default)]
pub(super) struct TimelineActions {
    pending: VecDeque<(usize, u64)>,
    asset: Option<Handle<AudioEvent>>,
    overflowed: bool,
    pub(super) before_sample: Option<u64>,
}

impl TimelineActions {
    pub fn clear(&mut self) {
        self.pending.clear();
        self.asset = None;
        self.overflowed = false;
        self.before_sample = None;
    }

    pub fn is_empty(&self) -> bool {
        self.pending.is_empty() && !self.overflowed
    }

    pub fn push(&mut self, index: usize, sample: u64) {
        if self.before_sample.is_some_and(|end| sample >= end) {
            return;
        }
        if self.pending.len() == MAX_PENDING_ACTIONS {
            self.overflowed = true;
        } else {
            self.pending.push_back((index, sample));
        }
    }

    pub fn lost_markers(&mut self) {
        self.overflowed = true;
    }
}

impl AudioEvents {
    pub(super) fn update_timeline_actions(
        &mut self,
        instance: &mut EventInstance,
        resolve: &mut impl FnMut(&str) -> Result<Handle<AudioEvent>, AudioError>,
        budget: &mut usize,
    ) -> Result<(), AudioError> {
        if !matches!(instance.state, EventState::Playing | EventState::Sustaining) {
            instance.timeline_actions.clear();
            return Ok(());
        }
        if instance.timeline_actions.overflowed {
            return Err(AudioError::InvalidEvent(
                "timeline action delivery overflowed; event stopped before dispatching incomplete actions".into(),
            ));
        }
        if instance.paused() {
            return Ok(());
        }
        let source = Arc::clone(&instance.definition);
        while *budget > 0 {
            let Some(&(index, sample)) = instance.timeline_actions.pending.front() else {
                break;
            };
            let command = &source.timeline.actions[index].command;
            let definition = if let Some(path) = command.event() {
                if instance.timeline_actions.asset.is_none() {
                    instance.timeline_actions.asset = Some(resolve(path)?);
                }
                let handle = instance.timeline_actions.asset.as_ref().expect("action asset");
                if matches!(handle.state(), AssetState::Failed | AssetState::Missing) {
                    return Err(AudioError::InvalidEvent(
                        acacia_loader::engine::handle_error(handle).map_or_else(
                            || "timeline action event asset is missing".into(),
                            |error| error.to_string(),
                        ),
                    ));
                }
                let Some(definition) = acacia_audio_event_model::engine::loaded_event(handle) else {
                    break;
                };
                Some(definition)
            } else {
                None
            };
            self.execute_event_command(instance, command, definition, Some(sample.into()))?;
            *budget -= 1;
            instance.timeline_actions.pending.pop_front();
            instance.timeline_actions.asset = None;
            if instance.state == EventState::Stopping {
                instance.timeline_actions.clear();
                break;
            }
        }
        Ok(())
    }
}
