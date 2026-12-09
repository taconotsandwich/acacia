// ---------------------------------------------------------------------------
// Per-frame instance prep scratch
// ---------------------------------------------------------------------------

#[derive(Default)]
struct VfxInstancePrepScratch {
    /// This frame's staged pool draws, in draw order once sorted.
    gpu: Vec<GpuStaged>,
}

impl Resource for VfxInstancePrepScratch {}

impl VfxInstancePrepScratch {
    fn begin_frame(&mut self) {
        self.gpu.clear();
    }

    /// The keys staged this frame in draw order, each with its draw uniform.
    fn draw_order(&self) -> Vec<(EmitterKey, VfxDrawUniform)> {
        let mut draws: Vec<(EmitterKey, DrawRank, VfxDrawUniform)> = self
            .gpu
            .iter()
            .map(|gpu| (gpu.key, gpu.rank, gpu.uniform))
            .collect();
        draws.sort_by(|a, b| compare_draws((a.0, a.1), (b.0, b.1)));
        draws
            .into_iter()
            .map(|(key, _, uniform)| (key, uniform))
            .collect()
    }
}
