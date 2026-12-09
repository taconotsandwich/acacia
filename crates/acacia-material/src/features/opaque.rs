use super::*;

pub(super) mod forward_draws;
mod gpu_driven;
mod unlit_forward;

pub(crate) fn unlit_forward_static_only(gpu_driven: bool, world: &World) -> bool {
    gpu_driven
        && world
            .get_resource::<crate::gpu_driven_unlit::UnlitGpuDrivenState>()
            .is_none()
}

/// Forward unlit pass for opaque geometry.
pub struct OpaqueUnlitFeature;

impl RenderFeature for OpaqueUnlitFeature {
    fn id(&self) -> &'static str {
        "acacia::opaque_unlit"
    }

    fn name(&self) -> &str {
        "Opaque Unlit"
    }

    fn description(&self) -> &str {
        "Forward unlit pass for opaque geometry"
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("hdr".into()), PipelineSlot::Depth("depth".into())]
    }

    fn warm(&self, world: &World, path: acacia_render::feature::RenderingPath) -> Result<(), String> {
        use crate::warmup::WarmPass;
        crate::warmup::warm_pass(world, WarmPass::Builtin { transparent: false }, path)
    }

    fn build(&self, graph: &mut RenderGraph, world: &World) {
        Self::build_unlit_forward(graph, world);
    }
}

impl OpaqueUnlitFeature {
    fn record_ssr_completion(attempt: Option<&acacia_post::ssr_temporal::SsrAttempt>, encoded: bool) {
        if encoded && let Some(attempt) = attempt {
            attempt.producer_encoded(acacia_post::ssr_temporal::SsrProducer::OpaqueUnlit);
        }
    }

    fn forward_inputs_complete(draws: &DrawLists, lit_pipeline: bool, stylized_pipeline: bool, lights: bool) -> bool {
        (draws.lit.is_empty() || (lit_pipeline && lights))
            && (draws.stylized.is_empty() || (stylized_pipeline && lights))
            && (draws.authored_opaque.is_empty() || lights)
    }
}
