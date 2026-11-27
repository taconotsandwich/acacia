use super::ViewportRenderer;
use crate::viewport_contract::game_ui_hooks;

impl ViewportRenderer {
    /// Resolve the authored element under a normalized preview-surface point to
    /// its `data-acacia-id`.
    ///
    /// `normalized` is `[0,1]` in each axis with the origin at the top-left of
    /// the rendered preview texture. The Asset Preview panel maps a click through
    /// the image's `contain` letterbox plus its zoom/pan transform down to this
    /// texture-space fraction; here it is turned back into the preview window's
    /// logical pixel position and hit-tested through the linked game-UI hooks
    /// against the single canvas the preview world mounts.
    ///
    /// Returns the id the Asset Structure outline uses for the resolved element,
    /// or `None` when the point misses every authored element -- e.g. it lands on
    /// the synthetic root wrapper or outside the document -- matching the
    /// outline's empty-space left-click, which changes nothing.
    pub fn ui_document_element_at_normalized(&self, normalized: [f32; 2]) -> Option<String> {
        let [nx, ny] = normalized;
        if !(0.0..=1.0).contains(&nx) || !(0.0..=1.0).contains(&ny) {
            return None;
        }
        let scale = (self.scale_factor as f32).max(0.0001);
        let window_width = (self.width as f32 / scale).max(1.0);
        let window_height = (self.height as f32 / scale).max(1.0);
        let window_position = [nx * window_width, ny * window_height];

        (game_ui_hooks()?.element_at)(&self.app.world, window_position)
    }
}
