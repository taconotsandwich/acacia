use std::sync::{Mutex, PoisonError};

use acacia_core::Entity;
use acacia_ecs::World;
use glam::Mat4;

use crate::ViewHistoryStore;

/// Further frames requested by the temporal effects of one camera output.
/// Kept in its ViewState, alongside the effects' existing histories.
#[derive(Default)]
pub struct RenderConvergence(Mutex<State>);

#[derive(Default)]
struct State {
    remaining: u32,
    animation: bool,
    stable_frames: u64,
    invalidated: bool,
    projection: Option<Mat4>,
}

impl RenderConvergence {
    pub(crate) fn begin_frame(&self, history_valid: bool, projection: Option<Mat4>) {
        let mut state = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let invalidated = std::mem::take(&mut state.invalidated);
        state.stable_frames = if !invalidated && history_valid && state.projection == projection {
            state.stable_frames.saturating_add(1)
        } else {
            0
        };
        state.projection = projection;
        state.remaining = 0;
        state.animation = false;
    }

    /// Frames completed without a view change or explicit invalidation.
    pub fn stable_frames(&self) -> u64 {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .stable_frames
    }

    /// Request at least this many additional frames. Contributions from
    /// active effects are combined anew each frame, so disabled effects
    /// cannot leave requests behind.
    pub fn request_frames(&self, frames: u32) {
        let mut state = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        state.remaining = state.remaining.max(frames);
    }

    /// Keep an animated view rendering without extending its finite accumulation.
    /// Like finite requests, this contribution expires when the next view frame begins.
    pub fn request_animation_frame(&self) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .animation = true;
    }

    /// Finite history work that a still capture must finish.
    pub fn finite_remaining_frames(&self) -> u32 {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remaining
    }

    /// All demand used by interactive and scripted convergence queries.
    pub fn remaining_frames(&self) -> u32 {
        let state = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        state.remaining.max(u32::from(state.animation))
    }

    pub fn is_converged(&self) -> bool {
        self.remaining_frames() == 0
    }

    /// Restart accumulation after scene content changes without discarding
    /// the history textures used to reproject the next frame.
    pub fn invalidate(&self) {
        let mut state = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        state.stable_frames = 0;
        state.invalidated = true;
        state.remaining = state.remaining.max(1);
    }
}

/// Whether none of this camera's last rendered outputs requests further
/// frames. A camera with no rendered outputs has no outstanding work.
pub fn camera_is_converged(world: &World, camera: Entity) -> bool {
    let Some(store) = world.get_resource::<ViewHistoryStore>() else {
        return true;
    };
    let converged = store
        .states()
        .filter(|(key, _)| key.camera == Some(camera))
        .all(|(_, state)| {
            state
                .get::<RenderConvergence>()
                .is_none_or(|state| state.is_converged())
        });
    converged
}
