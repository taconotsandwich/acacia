use super::*;

impl PbrPipelineRes {
    pub fn lookup(
        &self,
        key: PbrVariantKey,
    ) -> Result<acacia_gpu::api::RenderPipeline, acacia_gpu::GpuError> {
        let pipeline = if key.instances {
            if key.crossfade {
                return Err(acacia_gpu::GpuError::Command(
                    "PBR storage instances do not support LOD crossfade".to_string(),
                ));
            }
            let family = match key.pass {
                PbrPass::GBuffer => 0,
                PbrPass::ForwardOpaque => 2,
                PbrPass::DepthNormal => 4,
                PbrPass::Transparent | PbrPass::ForwardTransmissive => {
                    return Err(acacia_gpu::GpuError::Command(
                        "PBR storage instances do not support this pass".to_string(),
                    ));
                }
            };
            &self.static_pipelines[family + usize::from(key.double_sided)]
        } else {
            match (key.pass, key.crossfade, key.double_sided) {
                (PbrPass::GBuffer, false, false) => &self.opaque_pipeline,
                (PbrPass::GBuffer, true, false) => &self.opaque_pipeline_crossfade,
                (PbrPass::GBuffer, false, true) => &self.opaque_pipeline_double_sided,
                (PbrPass::GBuffer, true, true) => &self.opaque_pipeline_crossfade_double_sided,
                (PbrPass::Transparent, false, false) => &self.transparent_pipeline,
                (PbrPass::Transparent, true, false) => &self.transparent_pipeline_crossfade,
                (PbrPass::Transparent, false, true) => &self.transparent_pipeline_double_sided,
                (PbrPass::Transparent, true, true) => {
                    &self.transparent_pipeline_crossfade_double_sided
                }
                (PbrPass::ForwardOpaque, false, false) => &self.forward_opaque_pipeline,
                (PbrPass::ForwardOpaque, true, false) => &self.forward_opaque_pipeline_crossfade,
                (PbrPass::ForwardOpaque, false, true) => &self.forward_opaque_pipeline_double_sided,
                (PbrPass::ForwardOpaque, true, true) => {
                    &self.forward_opaque_pipeline_crossfade_double_sided
                }
                (PbrPass::ForwardTransmissive, false, false) => &self.forward_transmissive_pipeline,
                (PbrPass::ForwardTransmissive, true, false) => {
                    &self.forward_transmissive_pipeline_crossfade
                }
                (PbrPass::ForwardTransmissive, false, true) => {
                    &self.forward_transmissive_pipeline_double_sided
                }
                (PbrPass::ForwardTransmissive, true, true) => {
                    &self.forward_transmissive_pipeline_crossfade_double_sided
                }
                (PbrPass::DepthNormal, crossfade, double_sided) => {
                    &self.depth_normal_pipelines
                        [usize::from(crossfade) + 2 * usize::from(double_sided)]
                }
            }
        };
        pipeline.resolve(&self.gpu)
    }
}
