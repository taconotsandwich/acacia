//! Starts and controls a script asks for through the [`Tween`] resource.
//!
//! A script reaches the resource but never the world, so it cannot admit a
//! playback itself. It reserves the playback's slot, which names the handle it
//! gets back, and queues the request here. Every advance, which runs in the
//! image that owns the world, first applies the queue in order: starts fill
//! their reserved slots through the same admission engine code uses.

use acacia_core::Entity;
use acacia_ecs::World;

use super::{Control, Tween, direct::Start};
use crate::{
    TweenError, TweenHandle,
    id::{SlotId, TweenId},
};

pub(crate) enum Request {
    Start { slot: SlotId, start: Box<Start> },
    Control { handle: TweenHandle, control: Control },
    Progress { handle: TweenHandle, progress: f64 },
    KillAll(Entity),
}

impl Tween {
    /// Reserves the playback `start` will fill and queues it.
    pub(crate) fn request_start(&mut self, start: Start) -> Result<TweenHandle, TweenError> {
        if self.resetting {
            return Err(TweenError::SessionResetInProgress);
        }
        let slot = self.playbacks.reserve().ok_or(TweenError::CapacityExceeded)?;
        self.requests.push(Request::Start {
            slot,
            start: Box::new(start),
        });
        Ok(TweenHandle::new(TweenId::new(self.session, slot)))
    }

    pub(crate) fn request_control(&mut self, handle: &TweenHandle, control: Control) -> Result<(), TweenError> {
        if !handle.id().is_valid() {
            return Err(TweenError::InvalidHandle);
        }
        self.requests.push(Request::Control {
            handle: *handle,
            control,
        });
        Ok(())
    }

    pub(crate) fn request_progress(&mut self, handle: &TweenHandle, progress: f64) -> Result<(), TweenError> {
        crate::handle::check_progress(progress)?;
        if !handle.id().is_valid() {
            return Err(TweenError::InvalidHandle);
        }
        self.requests.push(Request::Progress {
            handle: *handle,
            progress,
        });
        Ok(())
    }

    pub(crate) fn request_kill_all(&mut self, entity: Entity) {
        self.requests.push(Request::KillAll(entity));
    }

    /// Starts reserved and not yet admitted.
    pub(crate) fn pending_starts(&self) -> usize {
        self.requests
            .iter()
            .filter(|request| matches!(request, Request::Start { .. }))
            .count()
    }

    /// Whether `id` names a playback that is live and unfinished, or one a script
    /// started that has not been admitted yet.
    pub(crate) fn is_active(&self, id: TweenId) -> bool {
        self.live(id)
            .is_some_and(|playback| playback.current_snapshot().result.is_none())
            || (self.session == id.session && self.playbacks.is_reserved(id.slot))
    }

    /// Drops every queued request and frees the slots their starts reserved.
    pub(crate) fn discard_requests(&mut self) {
        for request in self.requests.drain(..) {
            if let Request::Start { slot, .. } = request {
                self.playbacks.release(slot);
            }
        }
    }

    /// The slot admission places the next playback in: the reserved one being
    /// admitted, else a free one.
    #[inline(always)]
    pub(super) fn place(&mut self) -> Option<(SlotId, &mut super::Playback)> {
        match self.admitting.take() {
            Some(slot) => self.playbacks.fill(slot).map(|playback| (slot, playback)),
            None => self.playbacks.emplace(),
        }
    }

    /// Whether admission has a slot for one more root.
    #[inline(always)]
    pub(super) fn has_room(&self) -> bool {
        self.admitting.is_some() || self.playbacks.has_space()
    }
}

/// Applies every queued request in the order a script made them.
pub(crate) fn apply(world: &mut World) {
    let mut requests = match world.get_resource_mut::<Tween>() {
        Some(mut runtime) if !runtime.requests.is_empty() => core::mem::take(&mut runtime.requests),
        _ => return,
    };
    for request in requests.drain(..) {
        let failure = match request {
            Request::Start { slot, start } => admit(world, slot, *start).err(),
            Request::Control { handle, control } => super::control(world, &handle, control).err(),
            Request::Progress { handle, progress } => super::control::set_progress(world, &handle, progress).err(),
            Request::KillAll(entity) => {
                super::kill_all(world, entity);
                None
            }
        };
        if let Some(error) = failure {
            tracing::warn!(?error, "A tween request from a script was not applied");
        }
    }
    // Hand the emptied queue back, so the next requests reuse its storage.
    if let Some(mut runtime) = world.get_resource_mut::<Tween>()
        && runtime.requests.is_empty()
    {
        runtime.requests = requests;
    }
}

fn admit(world: &mut World, slot: SlotId, start: Start) -> Result<TweenHandle, TweenError> {
    if let Some(mut runtime) = world.get_resource_mut::<Tween>() {
        runtime.admitting = Some(slot);
    }
    let result = start.play(world);
    // Admission takes the slot only once it places the playback.
    if let Some(mut runtime) = world.get_resource_mut::<Tween>()
        && let Some(slot) = runtime.admitting.take()
    {
        runtime.playbacks.release(slot);
    }
    result
}

#[cfg(test)]
#[path = "../tests/runtime/requests.rs"]
mod tests;
