//! Per-instance free-form deformation (FFD) vertex offset buffers accumulated by
//! [`super::TrackMixer2D`] and consumed by [`crate::skeleton::SkeletonPose2D::deform_vertices`]
//! and deformable `Spline2D` path constraints.

use glam::Vec2;

#[derive(Debug, Clone)]
struct DeformSlotBuffer2D {
    slot: u16,
    attachment: String,
    offsets: Vec<Vec2>,
    active: bool,
}

/// Reusable per-instance storage of blended 2D FFD vertex offsets keyed by
/// `(slot_index, attachment_name)`.
#[derive(Debug, Default, Clone)]
pub struct DeformState2D {
    entries: Vec<DeformSlotBuffer2D>,
    sample_scratch: Vec<Vec2>,
}

impl DeformState2D {
    pub const fn new() -> Self {
        Self {
            entries: Vec::new(),
            sample_scratch: Vec::new(),
        }
    }

    /// Marks all cached `(slot, attachment)` buffers inactive and zeroes their
    /// vectors while retaining heap capacity for allocation-free steady-state frames.
    pub fn reset(&mut self) {
        for entry in &mut self.entries {
            entry.active = false;
            entry.offsets.fill(Vec2::ZERO);
        }
    }

    #[cfg(feature = "render")]
    pub(crate) fn copy_from(&mut self, other: &Self) {
        self.reset();
        for src in &other.entries {
            if !src.active {
                continue;
            }
            let (buf, _) = self.buffer_and_scratch_mut(src.slot, &src.attachment, src.offsets.len());
            buf.copy_from_slice(&src.offsets);
        }
    }

    /// Resets one `(slot, attachment)` FFD buffer to zero (used by `TrackMixBlend::Setup`
    /// prior to a deform timeline's first keyframe).
    pub fn clear_attachment(&mut self, slot: u16, attachment: &str) {
        if let Ok(idx) = self.search(slot, attachment) {
            self.entries[idx].active = false;
            self.entries[idx].offsets.fill(Vec2::ZERO);
        }
    }

    /// Returns the blended FFD vertex delta slice for `(slot, attachment)`, or
    /// `None` when no active deform timeline modified that attachment this step.
    pub fn offsets(&self, slot: u16, attachment: &str) -> Option<&[Vec2]> {
        let idx = self.search(slot, attachment).ok()?;
        let entry = &self.entries[idx];
        entry.active.then_some(entry.offsets.as_slice())
    }

    #[cfg(feature = "render")]
    pub(crate) fn for_each_active(&self, mut visit: impl FnMut(u16, &str, &[Vec2])) {
        for entry in &self.entries {
            if entry.active {
                visit(entry.slot, &entry.attachment, &entry.offsets);
            }
        }
    }

    pub(crate) fn buffer_and_scratch_mut(
        &mut self,
        slot: u16,
        attachment: &str,
        vertex_count: usize,
    ) -> (&mut [Vec2], &mut Vec<Vec2>) {
        let idx = match self.search(slot, attachment) {
            Ok(existing) => existing,
            Err(insert_at) => {
                self.entries.insert(
                    insert_at,
                    DeformSlotBuffer2D {
                        slot,
                        attachment: attachment.to_owned(),
                        offsets: vec![Vec2::ZERO; vertex_count],
                        active: false,
                    },
                );
                insert_at
            }
        };
        let entry = &mut self.entries[idx];
        if !entry.active {
            entry.offsets.clear();
            entry.offsets.resize(vertex_count, Vec2::ZERO);
            entry.active = true;
        } else if entry.offsets.len() != vertex_count {
            entry.offsets.resize(vertex_count, Vec2::ZERO);
        }
        (&mut entry.offsets, &mut self.sample_scratch)
    }

    fn search(&self, slot: u16, attachment: &str) -> Result<usize, usize> {
        self.entries
            .binary_search_by(|e| e.slot.cmp(&slot).then_with(|| e.attachment.as_str().cmp(attachment)))
    }
}
