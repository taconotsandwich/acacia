use acacia_core::Resource;

use super::draw_order::{DrawRank, compare_draws};
use super::gpu_draw::GpuStaged;
use super::resources::EmitterKey;
use super::targets::VfxDrawUniform;

// ---------------------------------------------------------------------------
// Per-frame instance prep scratch
// ---------------------------------------------------------------------------

#[derive(Default)]
pub(super) struct VfxInstancePrepScratch {
    /// This frame's staged pool draws, in draw order once sorted.
    pub(super) gpu: Vec<GpuStaged>,
}

impl Resource for VfxInstancePrepScratch {}

impl VfxInstancePrepScratch {
    pub(super) fn begin_frame(&mut self) {
        self.gpu.clear();
    }

    /// The keys staged this frame in draw order, each with its draw uniform.
    pub(super) fn draw_order(&self) -> Vec<(EmitterKey, VfxDrawUniform)> {
        let mut draws: Vec<(EmitterKey, DrawRank, VfxDrawUniform)> =
            self.gpu.iter().map(|gpu| (gpu.key, gpu.rank, gpu.uniform)).collect();
        draws.sort_by(|a, b| compare_draws((a.0, a.1), (b.0, b.1)));
        draws.into_iter().map(|(key, _, uniform)| (key, uniform)).collect()
    }
}
