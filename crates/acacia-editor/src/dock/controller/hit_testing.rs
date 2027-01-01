use super::{DockState, TAB_STRIP_PX};
use crate::dock::model::{DropPosition, drop_zone};

impl DockState {
    /// Pixel hit-test: the solve-order index of the leaf whose solved rect
    /// contains the dock-area point (`x`, `y`), or `None` in a gutter / outside
    /// every leaf. Used by the hand-rolled panel-tab drag to find the drop target
    /// under the cursor (the leaf rects already exclude the splitter gutters).
    pub fn leaf_at(&self, x: f32, y: f32) -> Option<usize> {
        self.layout.leaves.iter().position(|leaf| {
            let r = &leaf.rect;
            x >= r.x() && x < r.x() + r.width() && y >= r.y() && y < r.y() + r.height()
        })
    }

    /// Non-mutating drop-zone classification for the leaf at solve-order
    /// `leaf_index`, given a dock-area point (`x`, `y`). The point is normalized
    /// within the leaf BODY (the rect below the tab strip, matching where a panel
    /// actually lands) and fed through [`drop_zone`] so this agrees exactly with
    /// what [`DockState::drop_panel`] would do for the same cursor.
    /// Returns `None` for a bad index or a zero-area body.
    #[cfg(test)]
    pub fn hover_zone(&self, leaf_index: usize, x: f32, y: f32) -> Option<DropPosition> {
        self.hover_zone_for_panel(leaf_index, "", x, y)
    }

    pub fn hover_zone_for_panel(&self, leaf_index: usize, panel: &str, x: f32, y: f32) -> Option<DropPosition> {
        let leaf = self.layout.leaves.get(leaf_index)?;
        let r = &leaf.rect;
        let body_y = r.y() + TAB_STRIP_PX;
        let body_h = r.height() - TAB_STRIP_PX;
        if r.width() <= f32::EPSILON || body_h <= f32::EPSILON {
            return None;
        }
        let nx = ((x - r.x()) / r.width()).clamp(0.0, 1.0);
        let ny = ((y - body_y) / body_h).clamp(0.0, 1.0);
        let position = drop_zone(nx, ny);
        if panel.is_empty() || self.can_drop_panel_on_leaf(panel, &leaf.path, position) {
            Some(position)
        } else {
            None
        }
    }

    /// The hovered leaf's solved rect (dock-area coords), for positioning the
    /// drag preview. `None` for a bad index.
    pub fn leaf_rect(&self, leaf_index: usize) -> Option<(f32, f32, f32, f32)> {
        let r = &self.layout.leaves.get(leaf_index)?.rect;
        Some((r.x(), r.y(), r.width(), r.height()))
    }
}
