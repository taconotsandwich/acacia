use super::DockState;
use crate::dock::min_size;

impl DockState {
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
