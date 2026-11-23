use super::*;

pub(crate) fn depth_normal_variant_index(crossfade: bool, double_sided: bool) -> usize {
    usize::from(crossfade) + 2 * usize::from(double_sided)
}

impl PbrProgramPipelines {
    /// The lighting group this program's `pass` layout binds at group 1. The
    /// G-buffer and depth-normal passes bind the empty group instead.
    pub fn lighting(&self, pass: PbrPass, cookies_active: bool) -> Option<LightingVariant> {
        match (pass, cookies_active) {
            (PbrPass::GBuffer | PbrPass::DepthNormal, _) => None,
            (PbrPass::Transparent, false) => Some(self.forward_lighting),
            (PbrPass::Transparent, true) => Some(self.forward_cookie_lighting),
            (PbrPass::ForwardOpaque, false) => Some(self.opaque_lighting),
            (PbrPass::ForwardOpaque, true) => Some(self.opaque_cookie_lighting),
            (PbrPass::ForwardTransmissive, false) => Some(self.transmissive_lighting),
            (PbrPass::ForwardTransmissive, true) => Some(self.transmissive_cookie_lighting),
        }
    }
    pub fn lookup(&self, key: PbrVariantKey) -> Result<acacia_gpu::api::RenderPipeline, acacia_gpu::GpuError> {
        self.lookup_for(key, false)
    }

    pub fn lookup_for(
        &self,
        key: PbrVariantKey,
        cookies_active: bool,
    ) -> Result<acacia_gpu::api::RenderPipeline, acacia_gpu::GpuError> {
        if cookies_active
            && let Some(lazy) = self.cookie_lazy.as_ref()
            && let Some(pipeline) = lazy.lookup(&self.gpu, key)?
        {
            return Ok(pipeline);
        }
        let pipeline = match (key.pass, key.crossfade, key.double_sided) {
            (PbrPass::GBuffer, false, false) => &self.opaque_pipeline,
            (PbrPass::GBuffer, true, false) => &self.opaque_pipeline_crossfade,
            (PbrPass::GBuffer, false, true) => &self.opaque_pipeline_double_sided,
            (PbrPass::GBuffer, true, true) => &self.opaque_pipeline_crossfade_double_sided,
            (PbrPass::Transparent, false, false) => &self.transparent_pipeline,
            (PbrPass::Transparent, true, false) => &self.transparent_pipeline_crossfade,
            (PbrPass::Transparent, false, true) => &self.transparent_pipeline_double_sided,
            (PbrPass::Transparent, true, true) => &self.transparent_pipeline_crossfade_double_sided,
            (PbrPass::ForwardOpaque, false, false) => &self.forward_opaque_pipeline,
            (PbrPass::ForwardOpaque, true, false) => &self.forward_opaque_pipeline_crossfade,
            (PbrPass::ForwardOpaque, false, true) => &self.forward_opaque_pipeline_double_sided,
            (PbrPass::ForwardOpaque, true, true) => &self.forward_opaque_pipeline_crossfade_double_sided,
            (PbrPass::ForwardTransmissive, false, false) => &self.forward_transmissive_pipeline,
            (PbrPass::ForwardTransmissive, true, false) => &self.forward_transmissive_pipeline_crossfade,
            (PbrPass::ForwardTransmissive, false, true) => &self.forward_transmissive_pipeline_double_sided,
            (PbrPass::ForwardTransmissive, true, true) => &self.forward_transmissive_pipeline_crossfade_double_sided,
            (PbrPass::DepthNormal, crossfade, double_sided) => {
                &self.depth_normal_pipelines[depth_normal_variant_index(crossfade, double_sided)]
            }
        };
        pipeline.resolve(&self.gpu)
    }
}
