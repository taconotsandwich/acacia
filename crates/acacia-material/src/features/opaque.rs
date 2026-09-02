use super::*;

mod resources;
mod unlit_forward;

use resources::forward_plus_bind_group;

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
        vec![
            PipelineSlot::Color("hdr".into()),
            PipelineSlot::Depth("depth".into()),
        ]
    }

    fn build(&self, graph: &mut RenderGraph, world: &World) {
        Self::build_unlit_forward(graph, world);
    }
}
