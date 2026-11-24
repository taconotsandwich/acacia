//! How a selecting container changes its child. The new child starts before
//! anything about the old one changes, so every failure leaves the old child
//! playing.

use std::collections::BTreeMap;

use acacia_loader::HandleState;

use super::{AudioEventId, AudioEvents, EventInstance, EventTick};
use acacia_audio_clock::ScheduledTime;
use acacia_audio_core::AudioError;
use acacia_audio_mixer::voice::fade::Fade;

/// The child a container wants next.
pub(in crate::event) struct ChildRequest<'a> {
    pub event: &'a str,
    pub parameters: &'a BTreeMap<String, f32>,
    /// Fades the previous child out and the new child in. A first child uses its
    /// own `fade_in`.
    pub fade: Fade,
    /// When the new child starts. None replaces now, or follows the parent's
    /// start when there is no child to replace.
    pub at: Option<ScheduledTime>,
}

impl AudioEvents {
    /// Make the requested event the current child once it has loaded. True means
    /// it is current now; false means this tick has nothing to change, so call
    /// again on the next tick with `nested.pending` left alone.
    ///
    /// Without a current child an error is returned and the update stops the
    /// event, because nothing else can sound. With one, the error is recorded on
    /// the event and the child keeps playing.
    pub(in crate::event) fn reselect_child(
        &mut self,
        id: AudioEventId,
        instance: &mut EventInstance,
        tick: &mut EventTick<'_>,
        request: ChildRequest<'_>,
    ) -> Result<bool, AudioError> {
        match self.try_reselect(id, instance, tick, request) {
            Err(error) if instance.nested.children.current.is_some() => {
                instance.error = Some(error.to_string());
                Ok(false)
            }
            result => result,
        }
    }

    fn try_reselect(
        &mut self,
        id: AudioEventId,
        instance: &mut EventInstance,
        tick: &mut EventTick<'_>,
        request: ChildRequest<'_>,
    ) -> Result<bool, AudioError> {
        if instance.nested.pending.is_none() {
            instance.nested.pending = Some((tick.resolve_event)(request.event)?);
        }
        let handle = instance
            .nested
            .pending
            .as_ref()
            .expect("resolved child handle");
        if matches!(handle.state(), HandleState::Failed | HandleState::Missing) {
            return Err(AudioError::InvalidEvent(handle.error().map_or_else(
                || "nested event asset is missing".into(),
                |error| error.to_string(),
            )));
        }
        let Some(definition) = handle.get() else {
            return Ok(false);
        };
        request.fade.validate()?;
        let replacing = instance.nested.children.current.is_some();
        let growth = instance
            .nested
            .children
            .retiring
            .prepare_growth(usize::from(replacing), &self.memory)?;
        let next = if request.at.is_none() && !replacing {
            self.start_child(id, instance, definition, request.event, request.parameters)?
        } else {
            self.start_child_at(
                id,
                instance,
                definition,
                request.event,
                request.parameters,
                request.at,
            )?
        };
        instance.nested.children.retiring.commit_growth(growth);
        if replacing {
            self.instances
                .get_mut(&next)
                .expect("created child")
                .nested
                .entry_fade = Some(request.fade);
        }
        self.replace_child(instance, next, request.fade)?;
        instance.nested.pending = None;
        instance.nested.entry_fade = None;
        instance.requested_start = None;
        instance.error = None;
        instance.spawned = 1;
        Ok(true)
    }

    /// Retire the current child with nothing to replace it. Once its fade ends
    /// the parent ends too.
    pub(in crate::event) fn retire_current(
        &mut self,
        instance: &mut EventInstance,
        fade: Fade,
    ) -> Result<(), AudioError> {
        let Some(child) = instance.nested.children.current else {
            return Ok(());
        };
        fade.validate()?;
        let growth = instance
            .nested
            .children
            .retiring
            .prepare_growth(1, &self.memory)?;
        instance.nested.children.retiring.commit_growth(growth);
        self.stop(child, fade)?;
        instance.nested.children.retiring.push_reserved(child);
        instance.nested.children.current = None;
        Ok(())
    }
}
