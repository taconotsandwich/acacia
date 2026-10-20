use super::*;

impl EditorShell {
    pub(super) fn current_dock_bounds(&self, cx: &ScriptCtx) -> Option<(u64, [f32; 4])> {
        let snapshot = cx.resource::<UiPresentationSnapshot>()?;
        let rect = snapshot
            .element(self.elements.get("dock-area")?)?
            .rect
            .get()?;
        let root = snapshot.element(self.elements.get("editor")?)?.rect.get()?;
        let windows = cx.resource::<Windows>()?;
        let window = windows.get(acacia_window::WindowId(rect.window))?;
        let scale = window.scale_factor as f32;
        // The workspace fills the window between fixed chrome edges.
        // Apply a resize before the next layout publishes its bounds.
        let width = rect.width.get() + window.width as f32 / scale - root.width.get();
        let height = rect.height.get() + window.height as f32 / scale - root.height.get();
        Some((
            rect.window,
            [rect.x, rect.y, width.max(0.0), height.max(0.0)],
        ))
    }
}
