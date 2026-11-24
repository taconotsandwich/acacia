use acacia_app::TickPanic;
use acacia_tween::TweenClip;

use super::{TweenFrameError, TweenFramePreview, TweenPreviewBinding, resolve_bindings};
use crate::viewport::ViewportRenderer;

impl ViewportRenderer {
    pub fn set_tween_preview(
        &mut self,
        clip: &TweenClip,
        bindings: &[TweenPreviewBinding],
        position: f64,
    ) -> Result<(), String> {
        #[cfg(feature = "editor-package-acacia-ui")]
        if bindings
            .iter()
            .any(|binding| matches!(binding.target, super::TweenPreviewTarget::Ui { .. }))
        {
            acacia_ui::systems::ui_canvas_sync_system(&mut self.app.world);
            super::refresh_derived(&mut self.app.world);
        }
        let bindings = resolve_bindings(&self.app.world, bindings, |node| {
            self.entity_to_node
                .iter()
                .find_map(|(entity, id)| (id == node).then_some(*entity))
        })?;
        let preview = TweenFramePreview::new(&mut self.app.world, clip.clone(), bindings, position)
            .map_err(|error| error.to_string())?;
        self.tween_preview = Some(preview);
        Ok(())
    }

    pub fn clear_tween_preview(&mut self) -> bool {
        self.tween_preview.take().is_some()
    }

    pub(crate) fn update_with_tween_preview(&mut self) -> Result<(), TickPanic> {
        let Some(preview) = self.tween_preview.as_ref() else {
            return self.app.update_guarded();
        };
        match preview.render(&mut self.app) {
            Ok(()) => Ok(()),
            Err(TweenFrameError::Engine(error)) => Err(error),
            Err(TweenFrameError::Preview(error)) => {
                tracing::warn!(target: "viewport", "tween preview stopped: {error}");
                self.tween_preview = None;
                Ok(())
            }
        }
    }
}
