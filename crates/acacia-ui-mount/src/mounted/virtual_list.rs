use super::project::ProjectionGeometry;
use super::{UISelectionKey, UiCollectionRecord};
use acacia_ui_core::compiled::collection::CompiledListLayout;

/// Extents belong to record keys; mounted copies are only the visible window.
#[derive(Clone, Debug, Default)]
pub struct VirtualRows {
    pub heights: Vec<(UISelectionKey, f32)>,
    pub offsets: Vec<f32>,
    pub indices: Vec<usize>,
    pub(crate) spacer: Option<taffy::NodeId>,
    /// The list's block-end inset, which follows its last row in the extent
    /// its scroll area reports.
    pub(crate) block_end: f32,
    pub gap: f32,
    pub origin: f32,
    pub width: f32,
    pub height: f32,
}

impl VirtualRows {
    pub fn total(&self) -> f32 {
        self.offsets.last().copied().unwrap_or(0.0)
    }

    fn row_at(&self, offset: f32) -> usize {
        self.offsets
            .partition_point(|top| *top <= offset)
            .saturating_sub(1)
            .min(self.heights.len().saturating_sub(1))
    }

    fn anchor(&self, offset: f32) -> Option<(UISelectionKey, f32)> {
        if offset <= self.origin {
            return None;
        }
        let index = self.row_at(offset);
        Some((self.heights.get(index)?.0.clone(), offset - self.offsets[index]))
    }

    fn restore(&self, anchor: Option<(UISelectionKey, f32)>, offset: f32) -> f32 {
        anchor
            .and_then(|(key, within)| {
                self.heights
                    .iter()
                    .position(|(known, _)| known == &key)
                    .map(|index| self.offsets[index] + within)
            })
            .unwrap_or(offset)
    }

    pub(crate) fn prefixes(&mut self) {
        self.offsets.clear();
        self.offsets.push(self.origin);
        let count = self.heights.len();
        for (index, (_, height)) in self.heights.iter().enumerate() {
            let gap = if index + 1 < count { self.gap } else { 0.0 };
            self.offsets.push(self.total() + height + gap);
        }
    }

    /// Project `records` for a list scrolled to `offset`, keeping the offset
    /// within the rows and the list's block-end inset after them.
    pub fn sync(
        &mut self,
        records: &[UiCollectionRecord],
        source: &[UiCollectionRecord],
        layout: CompiledListLayout,
        offset: f32,
        geometry: ProjectionGeometry,
    ) -> f32 {
        let ProjectionGeometry { viewport, gap, origin } = geometry;
        let anchor = self.anchor(offset).and_then(|(key, within)| {
            if records.iter().any(|record| record.key == key) {
                return Some((key, within));
            }
            let mut parent = source
                .iter()
                .find(|record| record.key == key)
                .and_then(|record| record.parent.as_ref());
            while let Some(key) = parent {
                if records.iter().any(|record| &record.key == key) {
                    return Some((key.clone(), 0.0));
                }
                parent = source
                    .iter()
                    .find(|record| &record.key == key)
                    .and_then(|record| record.parent.as_ref());
            }
            let at = self.heights.iter().position(|(known, _)| known == &key)?;
            self.heights[at..]
                .iter()
                .chain(self.heights[..at].iter().rev())
                .find(|(key, _)| records.iter().any(|record| &record.key == key))
                .map(|(key, _)| (key.clone(), within))
        });
        let width_changed = self.width > 0.0 && (self.width - viewport[0]).abs() > 0.01;
        self.width = viewport[0];
        self.height = viewport[1];
        self.heights = records
            .iter()
            .map(|record| {
                let height = match layout {
                    CompiledListLayout::Fixed { height, .. } => height,
                    CompiledListLayout::Variable { estimate, .. } => self
                        .heights
                        .iter()
                        .find(|(key, _)| !width_changed && key == &record.key)
                        .map_or(estimate, |(_, h)| *h),
                };
                (record.key.clone(), height)
            })
            .collect();
        self.gap = gap;
        self.origin = origin;
        self.prefixes();
        let offset = self
            .restore(anchor, offset)
            .clamp(0.0, (self.total() + self.block_end - viewport[1]).max(0.0));
        let first = self.row_at(offset).saturating_sub(layout.overscan());
        let end = self
            .offsets
            .partition_point(|top| *top < offset + viewport[1].max(1.0))
            .saturating_add(layout.overscan())
            .min(records.len());
        self.indices = (first..end).collect();
        offset
    }

    pub fn measure(&mut self, measured: &[(usize, f32)], offset: f32) -> Option<f32> {
        let anchor = self.anchor(offset);
        let mut changed = false;
        for &(index, height) in measured {
            let Some((_, previous)) = self.heights.get_mut(index) else {
                continue;
            };
            if height.is_finite() && height > 0.0 && (*previous - height).abs() > 0.01 {
                *previous = height;
                changed = true;
            }
        }
        if !changed {
            return None;
        }
        self.prefixes();
        Some(self.restore(anchor, offset))
    }
}
