use super::ReflectionLighting;
use acacia_ecs::World;
use acacia_light3d::{EnvironmentLighting, PREFILTER_BASE_SIZE};
use acacia_render::{RenderFeature, RenderGraph, RenderingPaths};
use std::sync::Arc;

pub struct ReflectionProbesFeature;

impl RenderFeature for ReflectionProbesFeature {
    fn id(&self) -> &'static str {
        "acacia::reflection_probes"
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
    fn required_by(&self) -> RenderingPaths {
        RenderingPaths::ALL
    }
    fn build(&self, graph: &mut RenderGraph, world: &World) {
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
        graph.add_compute_pass("reflection_sky_copy", |builder| {
            // Shared environment captures precede view graphs. This copy
            // therefore observes this frame's capture, including in-place
            // updates, before any surface samples layer zero.
            builder.set_side_effect();
            builder.set_compute_execute_with_world(move |context, world, resources| {
                let sky = world.get_resource::<EnvironmentLighting>();
                let groups = match atlas
                    .sky_groups(resources.gpu, sky.as_deref().map(|sky| &sky.cube.texture))
                {
                    Ok(groups) => groups,
                    Err(error) => {
                        tracing::warn!("reflection sky copy failed: {error}");
                        return;
                    }
                };
                let pass = context.pass();
                pass.set_pipeline(&atlas.pipeline);
                for (mip, group) in groups.iter().enumerate() {
                    let edge = PREFILTER_BASE_SIZE >> mip;
                    pass.set_bind_group(0, group, &[]);
                    pass.dispatch_workgroups(edge.div_ceil(8), edge.div_ceil(8), 6);
                }
            });
        });
    }
}
