use super::*;
use acacia_ui_mount::engine::{document_window, element_layout_rect};

impl EditorShell {
    pub(super) fn current_dock_bounds(&self, cx: &ScriptCtx) -> Option<(u64, [f32; 4])> {
        let doc = cx.ui_document(cx.entity());
        let window_id = document_window(&doc)?;
        let rect = element_layout_rect(&doc.get_element_by_id("dock-area")?)?;
        let root = element_layout_rect(&doc.get_element_by_id("editor")?)?;
        let windows = cx.resource::<Windows>()?;
        let window = windows.get(acacia_core::engine::window_id_from_raw(window_id))?;
        let scale = window.scale_factor as f32;
        // The workspace fills the window between fixed chrome edges.
        // Apply a resize before the next layout publishes its bounds.
        let width = rect.width + window.width as f32 / scale - root.width;
        let height = rect.height + window.height as f32 / scale - root.height;
        Some((window_id, [rect.x, rect.y, width.max(0.0), height.max(0.0)]))
    }
}
