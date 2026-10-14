use std::panic::{AssertUnwindSafe, catch_unwind};

use acacia_app::{App, TickPanic};
use acacia_ecs::{FrameExecution, World};
use acacia_tween::{TweenBindings, TweenClip, TweenError, TweenPreview};

mod bindings;
pub use bindings::{TweenPreviewBinding, TweenPreviewTarget, resolve_bindings};

#[cfg(all(
    feature = "editor-package-acacia-editor",
    feature = "editor-package-acacia-rendering3d"
))]
mod viewport;

/// A viewport's sample request, containing no borrowed world or sampled values.
/// Every render uses the native restoration guard for exactly that frame.
pub struct TweenFramePreview {
    clip: TweenClip,
    bindings: TweenBindings,
    position: f64,
}

#[derive(Debug, thiserror::Error)]
pub enum TweenFrameError {
    #[error(transparent)]
    Engine(#[from] TickPanic),
    #[error("tween preview failed: {0}")]
    Preview(TweenError),
}

impl TweenFramePreview {
    pub fn new(
        world: &mut World,
        clip: TweenClip,
        bindings: TweenBindings,
        position: f64,
    ) -> Result<Self, TweenError> {
        // Reject invalid requests before replacing the currently visible sample.
        let mut preview = TweenPreview::begin(world, &clip, &bindings)?;
        preview.seek(position)?;
        preview.restore()?;
        Ok(Self {
            clip,
            bindings,
            position,
        })
    }

    /// Update the engine first, sample immediately before PreRender, and restore
    /// after render submission. Update systems never see the transient sample.
    /// Both halves retain the schedule's panic cleanup and frame-end behavior.
    pub fn render(&self, app: &mut App) -> Result<(), TweenFrameError> {
        app.run_frame_guarded(FrameExecution::UpdateOnly)?;
        let mut rendered = false;
        let result = catch_unwind(AssertUnwindSafe(|| {
            let mut preview = TweenPreview::begin(&mut app.world, &self.clip, &self.bindings)?;
            preview.seek(self.position)?;
            app.schedule
                .run_frame(preview.world_mut(), FrameExecution::RenderOnly);
            rendered = true;
            preview.restore()?;
            preview.world_mut().propagate_transforms_3d();
            preview.world_mut().propagate_transforms_2d();
            Ok(())
        }));
        match result {
            Ok(Ok(())) => Ok(()),
            Ok(Err(error)) => {
                // Invalidated bindings still need the normal render/frame-end
                // half, with the authored values restored by the guard.
                if !rendered {
                    app.run_frame_guarded(FrameExecution::RenderOnly)?;
                }
                Err(TweenFrameError::Preview(error))
            }
            Err(payload) => Err(TweenFrameError::Engine(TickPanic {
                message: payload
                    .downcast_ref::<String>()
                    .cloned()
                    .or_else(|| payload.downcast_ref::<&str>().map(|text| (*text).into()))
                    .unwrap_or_else(|| "panic with non-string payload".into()),
            })),
        }
    }
}

#[cfg(test)]
mod tests;
