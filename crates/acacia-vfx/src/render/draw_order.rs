use acacia_app::{SortLayer, SortOrder};
use acacia_gpu::GpuDevice;

use super::resources::{EmitterKey, VfxRenderResources};
use super::targets::VfxDrawUniform;

// ---------------------------------------------------------------------------
// Draw order: the one ordered list the particle pass replays
// ---------------------------------------------------------------------------

impl VfxRenderResources {
    /// Whether anything draws this frame.
    pub(super) fn has_draws(&self) -> bool {
        !self.draw_order.is_empty()
    }

    /// The `@group(2)` bind group every draw selects its slot of.
    pub(super) fn draw_bind_group(&self) -> Option<&acacia_gpu::api::BindGroup> {
        self.draw_ring.bind_group.as_ref()
    }

    /// Record this frame's draw order and upload each drawn emitter's draw
    /// uniform into the slot matching its place in that order.
    pub(super) fn set_draw_order(&mut self, gpu: &GpuDevice, ordered: &[(EmitterKey, VfxDrawUniform)]) {
        self.draw_order.clear();
        let uniforms: Vec<VfxDrawUniform> = ordered.iter().map(|(_, uniform)| *uniform).collect();
        if let Err(error) = self.draw_ring.write(gpu, &self.draw_bgl, &uniforms) {
            tracing::warn!(%error, "failed to upload VFX draw uniforms");
            return;
        }
        for (slot, (key, _)) in ordered.iter().enumerate() {
            let offset = self.draw_ring.offset(slot as u32);
            if let Some(entry) = self.gpu_draws.get_mut(key) {
                entry.draw_offset = offset;
                self.draw_order.push(*key);
            }
        }
    }
}

/// Where an emitter draws among the others this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct DrawRank {
    /// The emitter's sort layer: a lower layer draws first.
    pub(super) sort_layer: SortLayer,
    /// The emitter's order within its layer: lower draws first, so higher
    /// shows on top.
    pub(super) sort_order: SortOrder,
    /// Squared camera distance, or `None` when its effect sorts nothing.
    pub(super) depth: Option<f32>,
}

/// The order of this frame's draws. The sort layer decides first, then the
/// sort order, lowest first. Within one layer and order, emitters that sort nothing
/// (`SortMode::None`, `depth == None`) draw first, in a stable key order;
/// emitters that sort (every other [`SortMode`]) follow back to front by their
/// squared distance to the camera, ties broken by key. Pure, so the order the
/// draw loop replays is unit-testable without a device.
pub(super) fn compare_draws(
    (a_key, a): (EmitterKey, DrawRank),
    (b_key, b): (EmitterKey, DrawRank),
) -> std::cmp::Ordering {
    (a.sort_layer, a.sort_order)
        .cmp(&(b.sort_layer, b.sort_order))
        .then_with(|| match (a.depth, b.depth) {
            (None, None) => a_key.cmp(&b_key),
            (None, Some(_)) => std::cmp::Ordering::Less,
            (Some(_), None) => std::cmp::Ordering::Greater,
            (Some(a), Some(b)) => b.total_cmp(&a).then_with(|| a_key.cmp(&b_key)),
        })
}
