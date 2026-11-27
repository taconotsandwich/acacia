use super::ViewportRenderer;
use super::selection::VIEWPORT_SELECTION_ACCENT_RGBA;
use crate::viewport_contract::game_ui_hooks;

/// Layout-pixel thickness of the selection-highlight outline drawn over the UI
/// document preview. Kept thin to match the editor's other selection outlines.
const HIGHLIGHT_THICKNESS: f32 = 2.0;

impl ViewportRenderer {
    /// Mirror the Asset Structure selection so the UI-document preview outlines
    /// the chosen element. `None` clears the highlight. Cheap; pushed from
    /// `sync_asset_preview` whenever the preview selection changes.
    pub fn set_ui_selection_highlight(&mut self, acacia_id: Option<String>) {
        self.ui_selection_highlight_id = acacia_id;
    }

    /// Absolute canvas-layout-space rect `[x, y, width, height]` of the currently
    /// highlighted element, re-derived from the CURRENT layout tree each call, or
    /// `None` when nothing is selected or the id no longer maps to a live element
    /// (e.g. a document edit removed it). Origins are accumulated root -> element
    /// exactly as the hit-test walks them, so the rect is mode-agnostic: the GPU
    /// renderer applies each canvas's per-mode transform when it replays the
    /// outline appended to that canvas's batch range.
    pub fn ui_document_selection_highlight_rect(&self) -> Option<[f32; 4]> {
        let acacia_id = self.ui_selection_highlight_id.as_deref()?;
        (game_ui_hooks()?.element_rect)(&self.app.world, acacia_id)
    }

    /// Publish the current highlight into the preview world through the
    /// linked game-UI hooks, so the UI paint path outlines it mode-correctly
    /// this frame. Runs before every preview tick.
    pub(super) fn apply_ui_selection_highlight(&mut self) {
        let Some(hooks) = game_ui_hooks() else {
            return;
        };
        let rect = self.ui_document_selection_highlight_rect();
        let color = accent_rgba_f32(VIEWPORT_SELECTION_ACCENT_RGBA);
        (hooks.highlight)(&mut self.app.world, rect, color, HIGHLIGHT_THICKNESS);
    }
}

/// Straight sRGB-normalized RGBA, matching the CSS colour convention the UI
/// paint path stores background/border colours in, so the outline renders the
/// same way an authored element of this colour would.
fn accent_rgba_f32(rgba: [u8; 4]) -> [f32; 4] {
    [
        rgba[0] as f32 / 255.0,
        rgba[1] as f32 / 255.0,
        rgba[2] as f32 / 255.0,
        rgba[3] as f32 / 255.0,
    ]
}
