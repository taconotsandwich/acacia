use super::*;
use acacia_render::engine::NativeRenderFeature;
use acacia_render::{RenderGraph, RenderGraphContext, RenderPassEvent};

pub(super) mod forward_draws;
mod unlit_forward;

/// Forward unlit pass for opaque geometry.
pub struct AcaciaOpaqueFeature;

impl AcaciaRenderFeature for AcaciaOpaqueFeature {
    fn id(&self) -> &'static str {
        "acacia::opaque"
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(RenderPassEvent::Opaques)
    }

    fn order(&self) -> i32 {
        0
    }

    fn name(&self) -> &str {
        "Opaque"
    }

    fn description(&self) -> &str {
        "Forward unlit pass for opaque geometry"
    }

    fn add_passes(&self, graph: &mut RenderGraph, ctx: &RenderGraphContext<'_>) {
        Self::add_unlit_forward_passes(graph, ctx);
    }
}

impl NativeRenderFeature for AcaciaOpaqueFeature {
    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("hdr".into()), PipelineSlot::Depth("depth".into())]
    }

    fn warm(
        &self,
        world: &World,
        path: acacia_render::feature::RenderingPath,
    ) -> Result<(), acacia_render::PipelineWarmupError> {
        use crate::warmup::WarmPass;
        crate::warmup::warm_pass(world, WarmPass::Builtin { transparent: false }, path)
    }
}

impl AcaciaOpaqueFeature {
    fn record_ssr_completion(attempt: Option<&acacia_post::ssr_temporal::SsrAttempt>, encoded: bool) {
        if encoded && let Some(attempt) = attempt {
            attempt.producer_encoded(acacia_post::ssr_temporal::SsrProducer::Opaque);
        }
    }

    fn forward_inputs_complete(draws: &DrawLists, lit_pipeline: bool, stylized_pipeline: bool, lights: bool) -> bool {
        (draws.lit.is_empty() || (lit_pipeline && lights))
            && (draws.stylized.is_empty() || (stylized_pipeline && lights))
            && (draws.authored_opaque.is_empty() || lights)
    }
}
