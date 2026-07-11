use super::selection::VIEWPORT_SELECTION_ACCENT_RGBA;
use super::ViewportRenderer;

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
        let store = self
            .app
            .world
            .get_resource::<acacia_ui::UiDocumentStore>()?;
        // A UI-document preview world always mounts exactly one canvas.
        let (_entity, state) = store.iter().next()?;
        selection_highlight_rect(state, acacia_id)
    }

    /// Publish the current highlight into the preview world as the editor-only
    /// [`acacia_ui::UiDebugHighlight`] overlay resource, so the UI paint path
    /// outlines it mode-correctly this frame. Runs before every preview tick. It
    /// never inserts the resource for worlds that carry no UI selection, leaving
    /// the world viewport (and shipped games) untouched.
    pub(super) fn apply_ui_selection_highlight(&mut self) {
        let rect = self.ui_document_selection_highlight_rect();
        let has_resource = self
            .app
            .world
            .get_resource::<acacia_ui::UiDebugHighlight>()
            .is_some();
        if rect.is_none() && !has_resource {
            return;
        }
        let color = accent_rgba_f32(VIEWPORT_SELECTION_ACCENT_RGBA);
        if let Some(existing) = self
            .app
            .world
            .get_resource_mut::<acacia_ui::UiDebugHighlight>()
        {
            existing.rect = rect;
            existing.color = color;
            existing.thickness = HIGHLIGHT_THICKNESS;
        } else {
            self.app.world.insert_resource(acacia_ui::UiDebugHighlight {
                rect,
                color,
                thickness: HIGHLIGHT_THICKNESS,
            });
        }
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

/// Absolute layout rect of the element carrying `acacia_id`, accumulated from
/// taffy origins root -> element. `None` when no live element carries the id.
fn selection_highlight_rect(state: &acacia_ui::UICanvasState, acacia_id: &str) -> Option<[f32; 4]> {
    let dom_index = state.dom.nodes.iter().position(|node| {
        node.attributes
            .iter()
            .any(|(name, value)| name == "data-acacia-id" && value == acacia_id)
    })? as u32;

    let mut path = Vec::new();
    let mut cursor = Some(dom_index);
    while let Some(idx) = cursor {
        path.push(idx);
        cursor = state.dom.nodes[idx as usize].parent;
    }

    let (mut x, mut y, mut w, mut h) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
    for &idx in path.iter().rev() {
        if let Some(taffy_id) = state.dom.nodes[idx as usize].taffy_node {
            let layout = state.layout_tree.layout(taffy_id);
            x += layout.x;
            y += layout.y;
            w = layout.width;
            h = layout.height;
        }
    }
    Some([x, y, w, h])
}
