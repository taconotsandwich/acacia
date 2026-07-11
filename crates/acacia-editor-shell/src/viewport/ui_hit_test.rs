use super::ViewportRenderer;

impl ViewportRenderer {
    /// Resolve the authored element under a normalized preview-surface point to
    /// its `data-acacia-id`.
    ///
    /// `normalized` is `[0,1]` in each axis with the origin at the top-left of
    /// the rendered preview texture. The Asset Preview panel maps a click through
    /// the image's `contain` letterbox plus its zoom/pan transform down to this
    /// texture-space fraction; here it is turned back into the preview window's
    /// logical pixel position and fed to the shared runtime hit-test against the
    /// single canvas the preview world mounts. This mirrors what the live input
    /// system does with a real cursor, so every render mode (overlay, screen
    /// camera, world space) resolves through the same path it renders through.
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

        let store = self
            .app
            .world
            .get_resource::<acacia_ui::UiDocumentStore>()?;
        // A UI-document preview world always mounts exactly one canvas.
        let (_entity, state) = store.iter().next()?;
        let dom_index =
            acacia_ui::hit_test_canvas_from_window(&self.app.world, state, window_position)?;
        data_acacia_id_for(state, dom_index)
    }
}

/// Walk from the hit node up to the nearest ancestor carrying a `data-acacia-id`
/// and return that id. Authored elements each own one, so a click that lands on
/// an unlabelled descendant (such as a text leaf) still resolves to the labelled
/// element the outline lists. The synthetic root wrapper has no id, so a
/// background click yields `None`.
fn data_acacia_id_for(state: &acacia_ui::UICanvasState, dom_index: u32) -> Option<String> {
    let mut current = Some(dom_index);
    while let Some(idx) = current {
        let node = state.dom.nodes.get(idx as usize)?;
        if let Some((_, value)) = node
            .attributes
            .iter()
            .find(|(name, _)| name == "data-acacia-id")
        {
            return Some(value.clone());
        }
        current = node.parent;
    }
    None
}
