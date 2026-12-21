use acacia_render::RenderPassEvent;
use acacia_render::engine::RhiRenderGraph;
use acacia_render::feature::{AcaciaRenderFeature, PipelineSlot};

use super::SkinnedMeshGpuStore;

pub const SKINNED_DEFORMATION_READY: &str = "skinned_deformation_ready";

/// Written by deformation when surface frames follow it in the same frame.
const DEFORMED_POSITIONS: &str = "skinned_mesh_deformed";

pub fn depend_on_skinned_deformation(builder: &mut acacia_render::PassBuilder<'_>) {
    if builder.has_resource(SKINNED_DEFORMATION_READY) {
        builder.read_buffer(SKINNED_DEFORMATION_READY);
    }
}

pub struct AcaciaSkinnedMeshDeformFeature;

impl AcaciaRenderFeature for AcaciaSkinnedMeshDeformFeature {
    fn id(&self) -> &'static str {
        "acacia::skinned_mesh_deform"
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(RenderPassEvent::BeforeRendering)
    }

    fn order(&self) -> i32 {
        0
    }

    fn name(&self) -> &str {
        "Skinned Mesh Deformation"
    }

    fn description(&self) -> &str {
        "Deforms skinned and morphed mesh vertices on the GPU"
    }

    fn add_frame_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        self.add_passes(graph, ctx);
    }

    /// Both passes are kept: their outputs persist across frames and are
    /// dispatched only when their inputs change, so a frame that draws
    /// nothing must still deform.
    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, world| {
            let Some(batch) = world
                .get_resource::<SkinnedMeshGpuStore>()
                .and_then(|store| store.take_dispatch_batch())
            else {
                return;
            };
            let plan = plan_deform_passes(batch.deform.len(), batch.surface.len());
            let deform_pipeline = batch.deform_pipeline;
            let deform_dispatches = batch.deform;
            let surface_pipeline = batch.surface_pipeline;
            let surface_dispatches = batch.surface;
            add_deform_passes(
                graph,
                plan,
                move |builder| {
                    builder.set_compute_execute(move |context, _resources| {
                        let pass = context.pass();
                        pass.set_pipeline(&deform_pipeline);
                        for dispatch in deform_dispatches {
                            pass.set_bind_group(0, &dispatch.bind_group, &[]);
                            pass.dispatch_workgroups(workgroup_count(dispatch.vertex_count), 1, 1);
                        }
                    });
                },
                move |builder| {
                    builder.set_compute_execute(move |context, _resources| {
                        let pass = context.pass();
                        pass.set_pipeline(&surface_pipeline);
                        for dispatch in surface_dispatches {
                            pass.set_bind_group(0, &dispatch.bind_group, &[]);
                            pass.dispatch_workgroups(workgroup_count(dispatch.vertex_count), 1, 1);
                        }
                    });
                },
            );
        });
    }
}

impl acacia_render::engine::NativeRenderFeature for AcaciaSkinnedMeshDeformFeature {
    fn requires(&self) -> Vec<PipelineSlot> {
        Vec::new()
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Buffer(SKINNED_DEFORMATION_READY.into())]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct DeformPassPlan {
    run_deform: bool,
    run_surface: bool,
    deform_output: &'static str,
}

fn plan_deform_passes(deform_count: usize, surface_count: usize) -> DeformPassPlan {
    let run_surface = surface_count > 0;
    DeformPassPlan {
        run_deform: deform_count > 0,
        run_surface,
        deform_output: if run_surface {
            DEFORMED_POSITIONS
        } else {
            SKINNED_DEFORMATION_READY
        },
    }
}

fn add_deform_passes<FD, FS>(graph: &mut RhiRenderGraph, plan: DeformPassPlan, on_deform: FD, on_surface: FS)
where
    FD: FnOnce(&mut acacia_render::PassBuilder<'_>),
    FS: FnOnce(&mut acacia_render::PassBuilder<'_>),
{
    if plan.run_deform {
        graph.add_compute_pass("skinned_mesh_deform", |builder| {
            builder.keep();
            builder.write_buffer(
                plan.deform_output,
                acacia_rhi::BufferUsages::STORAGE,
                size_of::<u32>() as u64,
            );
            on_deform(builder);
        });
    }

    if plan.run_surface {
        graph.add_compute_pass("mesh_surface_frame", |builder| {
            builder.keep();
            if builder.has_resource(DEFORMED_POSITIONS) {
                builder.read_buffer(DEFORMED_POSITIONS);
            }
            builder.write_buffer(
                SKINNED_DEFORMATION_READY,
                acacia_rhi::BufferUsages::STORAGE,
                size_of::<u32>() as u64,
            );
            on_surface(builder);
        });
    }
}

fn workgroup_count(vertex_count: u32) -> u32 {
    vertex_count.div_ceil(64)
}

#[cfg(test)]
#[path = "../tests/skinned_mesh/feature/mod.rs"]
mod tests;
