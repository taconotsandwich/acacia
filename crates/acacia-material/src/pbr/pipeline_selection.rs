use super::*;

impl PbrPipelineRes {
    pub(crate) fn static_pipeline_for(
        &self,
        alpha_mode: AlphaMode,
        forward: bool,
        double_sided: bool,
    ) -> Option<&acacia_gpu::api::RenderPipeline> {
        if matches!(alpha_mode, AlphaMode::Blend) {
            return None;
        }
        Some(&self.static_pipelines[usize::from(forward) * 2 + usize::from(double_sided)])
    }

    /// Return the opaque (gbuffer) pipeline for a draw. `crossfade` selects the
    /// `LOD_CROSSFADE` shader variant; `double_sided` selects the cull-disabled
    /// variant so back faces of double-sided materials are rasterized.
    pub fn opaque_pipeline(
        &self,
        crossfade: bool,
        double_sided: bool,
    ) -> &acacia_gpu::api::RenderPipeline {
        match (crossfade, double_sided) {
            (false, false) => &self.opaque_pipeline,
            (true, false) => &self.opaque_pipeline_crossfade,
            (false, true) => &self.opaque_pipeline_double_sided,
            (true, true) => &self.opaque_pipeline_crossfade_double_sided,
        }
    }

    /// Return the transparent (forward) pipeline. See [`Self::opaque_pipeline`]
    /// for the `crossfade` / `double_sided` flag semantics.
    pub fn transparent_pipeline(
        &self,
        crossfade: bool,
        double_sided: bool,
    ) -> &acacia_gpu::api::RenderPipeline {
        match (crossfade, double_sided) {
            (false, false) => &self.transparent_pipeline,
            (true, false) => &self.transparent_pipeline_crossfade,
            (false, true) => &self.transparent_pipeline_double_sided,
            (true, true) => &self.transparent_pipeline_crossfade_double_sided,
        }
    }

    /// Return the forward-opaque pipeline for an extension-lobe PBR draw. See
    /// [`Self::opaque_pipeline`] for the `crossfade` / `double_sided` flag
    /// semantics.
    pub fn forward_opaque_pipeline(
        &self,
        crossfade: bool,
        double_sided: bool,
    ) -> &acacia_gpu::api::RenderPipeline {
        match (crossfade, double_sided) {
            (false, false) => &self.forward_opaque_pipeline,
            (true, false) => &self.forward_opaque_pipeline_crossfade,
            (false, true) => &self.forward_opaque_pipeline_double_sided,
            (true, true) => &self.forward_opaque_pipeline_crossfade_double_sided,
        }
    }

    /// Return the forward-transmissive pipeline for a transmission-lobe PBR
    /// draw. See [`Self::opaque_pipeline`] for the `crossfade` /
    /// `double_sided` flag semantics.
    pub fn forward_transmissive_pipeline(
        &self,
        crossfade: bool,
        double_sided: bool,
    ) -> &acacia_gpu::api::RenderPipeline {
        match (crossfade, double_sided) {
            (false, false) => &self.forward_transmissive_pipeline,
            (true, false) => &self.forward_transmissive_pipeline_crossfade,
            (false, true) => &self.forward_transmissive_pipeline_double_sided,
            (true, true) => &self.forward_transmissive_pipeline_crossfade_double_sided,
        }
    }
    pub(crate) fn depth_normal_pipeline(
        &self,
        crossfade: bool,
        double_sided: bool,
    ) -> &acacia_gpu::api::RenderPipeline {
        &self.depth_normal_pipelines[usize::from(crossfade) + 2 * usize::from(double_sided)]
    }

    pub(crate) fn static_depth_normal_pipeline(
        &self,
        double_sided: bool,
    ) -> &acacia_gpu::api::RenderPipeline {
        &self.static_pipelines[4 + usize::from(double_sided)]
    }
}
