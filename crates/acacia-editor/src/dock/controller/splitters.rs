use super::DockState;
use crate::dock::min_size;

pub(super) struct SplitterDrag {
    path: Vec<usize>,
    gutter: usize,
    topology: Vec<(Vec<usize>, Vec<String>)>,
}

impl DockState {
    pub fn begin_splitter_drag(&mut self, index: usize, cursor: f32) {
        self.splitter_drag = self.layout.splitters.get(index).map(|splitter| SplitterDrag {
            path: splitter.split_path.clone(),
            gutter: splitter.gutter,
            topology: self.splitter_topology(),
        });
        self.update_splitter_drag(cursor);
    }

    pub fn update_splitter_drag(&mut self, cursor: f32) {
        let Some(drag) = &self.splitter_drag else {
            return;
        };
        if !cursor.is_finite() || drag.topology != self.splitter_topology() {
            self.splitter_drag = None;
            return;
        }
        let index = self
            .layout
            .splitters
            .iter()
            .position(|splitter| splitter.split_path == drag.path && splitter.gutter == drag.gutter);
        if let Some(index) = index {
            self.drag_splitter(index, cursor);
        } else {
            self.splitter_drag = None;
        }
    }

    /// Both release and native cancellation persist the last applied boundary.
    /// A duplicate terminal event or a layout replacement cannot save it again.
    pub fn finish_splitter_drag(&mut self) -> bool {
        self.splitter_drag.take().is_some()
    }

    fn splitter_topology(&self) -> Vec<(Vec<usize>, Vec<String>)> {
        self.layout
            .leaves
            .iter()
            .map(|leaf| (leaf.path.clone(), leaf.tabs.clone()))
            .collect()
    }

    /// Drag splitter `splitter_index` so its boundary follows `cursor` (px along
    /// the split's axis, dock-area coords).
    pub fn drag_splitter(&mut self, splitter_index: usize, cursor: f32) {
        if let Some(sp) = self.layout.splitters.get(splitter_index) {
            if sp.axis_available <= f32::EPSILON {
                return;
            }
            let fraction = ((cursor - sp.axis_origin) / sp.axis_available).clamp(0.0, 1.0);
            let fallback_min = (min_size::FALLBACK_MIN_LEAF_PX / sp.axis_available).clamp(0.0, 0.49);
            let bounds = self
                .splitter_bounds(sp.split_path.as_slice(), sp.gutter, sp.vertical)
                .unwrap_or(crate::dock::model::SplitBounds {
                    min_before: fallback_min,
                    min_after: fallback_min,
                    max_before: None,
                    max_after: None,
                });
            let split_path = sp.split_path.clone();
            let gutter = sp.gutter;
            let vertical = sp.vertical;
            if vertical {
                self.auto_horizontal = false;
            } else {
                self.auto_vertical = false;
            }
            self.tree.set_split_boundary(&split_path, gutter, fraction, bounds);
        }
    }

    fn splitter_bounds(
        &self,
        split_path: &[usize],
        gutter: usize,
        vertical: bool,
    ) -> Option<crate::dock::model::SplitBounds> {
        min_size::splitter_bounds(&self.tree, &self.layout, split_path, gutter, vertical, |panel| {
            self.descriptor_for(panel)
                .map(|descriptor| min_size::PanelSizeBounds {
                    role: Some(descriptor.role),
                    min_size: descriptor.min_size,
                    max_size: descriptor.max_size,
                })
                .unwrap_or_default()
        })
    }
}

#[cfg(test)]
#[path = "../../tests/dock/controller/splitters/gesture_tests/mod.rs"]
mod gesture_tests;
