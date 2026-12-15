use std::panic::{AssertUnwindSafe, catch_unwind};

use acacia_app::{App, TickPanic};
use acacia_ecs::{FrameExecution, World};
use acacia_editor::session::EditorSession;
use acacia_editor_host::render_coordinator::RenderCoordinator;
use acacia_editor_host::world_view::{FrameOverride, FrameOverrideError, WorldView};
use acacia_tween::{TweenBindings, TweenClip, TweenError, TweenPreview};

use super::TweenPreviewBinding;
use super::bindings::{TweenPreviewBindingError, resolve_bindings};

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
    pub fn new(world: &mut World, clip: TweenClip, bindings: TweenBindings, position: f64) -> Result<Self, TweenError> {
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
            refresh_derived(preview.world_mut());
            app.schedule.run_frame(preview.world_mut(), FrameExecution::RenderOnly);
            rendered = true;
            preview.restore()?;
            Ok(())
        }));
        // The guard restored storage even if rendering unwound. Input on the
        // next frame must also see authored transforms, styles, and geometry.
        refresh_derived(&mut app.world);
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

/// Failure installing or showing a tween frame preview in a World View.
#[derive(Debug, thiserror::Error)]
pub enum TweenPreviewShowError {
    #[error("Preview time must be finite and nonnegative")]
    InvalidTime { seconds: f64 },
    #[error("Tween viewport preview needs a World View that draws a world")]
    NoWorld,
    #[error(transparent)]
    Bindings(#[from] TweenPreviewBindingError),
    #[error(transparent)]
    Tween(#[from] TweenError),
    #[error(transparent)]
    RenderPreview(#[from] acacia_editor_host::render_coordinator::RenderCoordinatorError),
}

/// Show `clip` at `seconds` in the scene and game views, its targets
/// bound by `bindings`, over the session's world, until the render
/// coordinator ends the frame preview.
pub fn preview(
    render: &RenderCoordinator,
    session: &EditorSession,
    clip: &TweenClip,
    bindings: &[TweenPreviewBinding],
    seconds: f64,
) -> Result<(), TweenPreviewShowError> {
    if !seconds.is_finite() || seconds < 0. {
        return Err(TweenPreviewShowError::InvalidTime { seconds });
    }
    render
        .preview_frame(session, &mut |view| {
            show(view, clip, bindings, seconds)
                .map_err(acacia_editor_host::render_coordinator::RenderCoordinatorError::frame_override)
        })
        .map_err(TweenPreviewShowError::RenderPreview)
}

/// Draw `view`'s frames with `clip` sampled at `position` over its world,
/// until the view's frame override is cleared.
pub fn show(
    view: &mut dyn WorldView,
    clip: &TweenClip,
    bindings: &[TweenPreviewBinding],
    position: f64,
) -> Result<(), TweenPreviewShowError> {
    let shown = &*view;
    let world = shown.world().ok_or(TweenPreviewShowError::NoWorld)?;
    let bindings = resolve_bindings(world, bindings, |node| shown.node_entity(node))?;
    let world = view.world_mut().ok_or(TweenPreviewShowError::NoWorld)?;
    let preview = TweenFramePreview::new(world, clip.clone(), bindings, position)?;
    view.set_frame_override(Box::new(preview));
    Ok(())
}

impl FrameOverride for TweenFramePreview {
    fn draw(&self, app: &mut App) -> Result<(), FrameOverrideError> {
        self.render(app).map_err(|error| match error {
            TweenFrameError::Engine(panic) => FrameOverrideError::Engine(panic),
            TweenFrameError::Preview(error) => FrameOverrideError::Override(format!("tween preview stopped: {error}")),
        })
    }
}

fn refresh_derived(world: &mut World) {
    world.propagate_transforms_3d();
    world.propagate_transforms_2d();
    if world.get_resource::<acacia_ui_mount::UIDocumentStore>().is_some() {
        acacia_ui_mount::systems::style::ui_style_resolution_system(world);
        acacia_ui_mount::systems::layout::ui_layout_system(world);
        acacia_ui_mount::systems::text::ui_text_shaping_system(world);
    }
}

#[cfg(test)]
#[path = "../tests/tween_preview/frame.rs"]
mod tests;
