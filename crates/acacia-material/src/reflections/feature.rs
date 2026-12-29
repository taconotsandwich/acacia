use super::ReflectionLighting;
use acacia_light3d::{EnvironmentLighting, PREFILTER_BASE_SIZE};
use acacia_render::RenderPassEvent;
use acacia_render::{AcaciaRenderFeature, RenderingPaths};
use std::sync::Arc;

pub struct AcaciaReflectionProbesFeature;

impl AcaciaRenderFeature for AcaciaReflectionProbesFeature {
    fn id(&self) -> &'static str {
        "acacia::reflection_probes"
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(RenderPassEvent::PrePasses)
    }

    fn order(&self) -> i32 {
        0
    }
    fn name(&self) -> &str {
        "Reflection Probes"
    }
    fn description(&self) -> &str {
        "Prepares the shared sky and local reflection array"
    }
    fn rendering_paths(&self) -> RenderingPaths {
        RenderingPaths::ALL
    }
    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, world| {
            if world
                .get_resource::<acacia_render::camera::CurrentRenderCameraOutput>()
                .is_some_and(|output| output.capture)
            {
                return;
            }
            let Some(lighting) = world.get_resource::<ReflectionLighting>() else {
                return;
            };
            let atlas = Arc::clone(&lighting.atlas);
            let local_groups = lighting.local_groups.clone();
            graph.add_compute_pass("reflection_sky_copy", |builder| {
                // Shared environment captures precede view graphs. This copy
                // therefore observes this frame's capture, including in-place
                // updates, before any surface samples layer zero.
                builder.set_side_effect();
                builder.set_compute_execute_with_world(move |context, world, resources| {
                    let sky = world.get_resource::<EnvironmentLighting>();
                    let mut groups = match atlas.copy_groups(
                        resources.gpu,
                        sky.as_deref().map(|sky| &sky.cube.texture),
                        0,
                        acacia_rhi::BindGroupLifetime::Transient,
                    ) {
                        Ok(groups) => groups,
                        Err(error) => {
                            tracing::warn!("reflection sky copy failed: {error}");
                            return;
                        }
                    };
                    groups.extend(local_groups.iter().cloned());
                    let pass = context.pass();
                    pass.set_pipeline(&atlas.copy.pipeline);
                    for (mip, group) in groups.iter().enumerate() {
                        let edge = PREFILTER_BASE_SIZE >> (mip % acacia_light3d::PREFILTER_MIP_COUNT as usize);
                        pass.set_bind_group(0, group, &[]);
                        pass.dispatch_workgroups(edge.div_ceil(8), edge.div_ceil(8), 6);
                    }
                });
            });
        });
    }
}

impl acacia_render::engine::NativeRenderFeature for AcaciaReflectionProbesFeature {
    fn required_by(&self) -> RenderingPaths {
        RenderingPaths::ALL
    }
}
