use super::DockState;
use crate::dock::min_size;

pub(super) struct SplitterDrag {
    path: Vec<usize>,
    gutter: usize,
    topology: Vec<(Vec<usize>, Vec<String>)>,
}

impl DockState {
    pub fn begin_splitter_drag(&mut self, index: usize, cursor: f32) {
        self.splitter_drag = self
            .layout
            .splitters
            .get(index)
            .map(|splitter| SplitterDrag {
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
        let index = self.layout.splitters.iter().position(|splitter| {
            splitter.split_path == drag.path && splitter.gutter == drag.gutter
        });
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
            let fallback_min =
                (min_size::FALLBACK_MIN_LEAF_PX / sp.axis_available).clamp(0.0, 0.49);
            let (min_before, min_after) = self
                .splitter_min_fractions(sp.split_path.as_slice(), sp.gutter, sp.vertical)
                .unwrap_or((fallback_min, fallback_min));
            let split_path = sp.split_path.clone();
            let gutter = sp.gutter;
            self.tree
                .set_split_boundary(&split_path, gutter, fraction, min_before, min_after);
        }
    }

    fn splitter_min_fractions(
        &self,
        split_path: &[usize],
        gutter: usize,
        vertical: bool,
    ) -> Option<(f32, f32)> {
        min_size::splitter_min_fractions(
            &self.tree,
            &self.layout,
            split_path,
            gutter,
            vertical,
            |panel| self.descriptor_for(panel).map(|descriptor| descriptor.role),
        )
    }
}

#[cfg(test)]
mod gesture_tests {
    use super::*;
    #[test]
    fn resize_finishes_once_and_layout_replacement_discards_capture() {
        let mut dock = DockState::new();
        dock.set_area(1200.0, 800.0);
        dock.resolve();
        dock.begin_splitter_drag(0, 300.0);
        dock.resolve();
        dock.update_splitter_drag(400.0);
        assert!(dock.finish_splitter_drag());
        assert!(!dock.finish_splitter_drag());
        dock.begin_splitter_drag(0, 300.0);
        dock.toggle_panel(crate::panels::INSPECTOR);
        dock.resolve();
        dock.update_splitter_drag(400.0);
        assert!(!dock.finish_splitter_drag());
    }
}
