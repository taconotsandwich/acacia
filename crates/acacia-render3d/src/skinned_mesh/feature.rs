use acacia_ecs::World;
use acacia_render::feature::{PipelineSlot, RenderFeature};
use acacia_render::graph::RenderGraph;

use super::SkinnedMeshGpuStore;

pub const SKINNED_DEFORMATION_READY: &str = "skinned_deformation_ready";

pub fn depend_on_skinned_deformation(builder: &mut acacia_render::PassBuilder<'_>) {
    if builder.has_resource(SKINNED_DEFORMATION_READY) {
        builder.read_buffer(SKINNED_DEFORMATION_READY);
    }
}

pub struct SkinnedMeshDeformFeature;

impl RenderFeature for SkinnedMeshDeformFeature {
    fn id(&self) -> &'static str {
        "acacia::skinned_mesh_deform"
    }

    fn name(&self) -> &str {
        "Skinned Mesh Deformation"
    }

    fn description(&self) -> &str {
        "Deforms skinned and morphed mesh vertices on the GPU"
    }

    fn requires(&self) -> Vec<PipelineSlot> {
        Vec::new()
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Buffer(SKINNED_DEFORMATION_READY.into())]
    }

    fn build(&self, graph: &mut RenderGraph, world: &World) {
        let Some((pipeline, dispatches)) = world
            .get_resource::<SkinnedMeshGpuStore>()
            .and_then(|store| store.take_dispatch_batch())
        else {
            return;
        };

        graph.add_compute_pass("skinned_mesh_deform", |builder| {
            builder.write_buffer(
                SKINNED_DEFORMATION_READY,
                acacia_gpu::BufferUsages::STORAGE,
                std::mem::size_of::<u32>() as u64,
            );
            builder.set_compute_execute(move |context, _resources| {
                let pass = context.pass();
                pass.set_pipeline(&pipeline);
                for dispatch in dispatches {
                    pass.set_bind_group(0, &dispatch.bind_group, &[]);
                    pass.dispatch_workgroups(dispatch.vertex_count.div_ceil(64), 1, 1);
                }
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn feature_metadata_is_stable() {
        let feature = SkinnedMeshDeformFeature;
        assert_eq!(feature.id(), "acacia::skinned_mesh_deform");
        assert!(feature.requires().is_empty());
        assert_eq!(
            feature.produces(),
            vec![PipelineSlot::Buffer(SKINNED_DEFORMATION_READY.into())]
        );
    }

    #[test]
    fn no_pending_deformation_adds_no_pass() {
        let world = World::new();
        let mut graph = RenderGraph::new(1, 1);
        SkinnedMeshDeformFeature.build(&mut graph, &world);
        assert_eq!(graph.pass_count(), 0);
    }
}
