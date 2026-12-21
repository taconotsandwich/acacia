use acacia_render::RenderPassEvent;
use acacia_render::feature::{AcaciaRenderFeature, PipelineSlot};
use acacia_rhi::TextureFormat;

use crate::ssr_temporal::SsrTemporalState;

use super::resources::{SsrShaderPackages, TextureCopyDispatch, run_texture_copy};

/// The SSR source snapshot after scene shading and before display-colour draws.
/// It shares SsrTemporalState and the existing copy kernel with the trace.
///
/// On a camera with depth of field the snapshot already holds the lens blur, so
/// reflections can blur twice and follow the camera's focus. This is accepted:
/// the snapshot must follow the world sprites, and depth of field must precede
/// them because they have no depth to blur by.
pub struct AcaciaSsrSceneHistoryFeature;
impl AcaciaRenderFeature for AcaciaSsrSceneHistoryFeature {
    fn id(&self) -> &'static str {
        "acacia::ssr_scene_history"
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(RenderPassEvent::AfterTransparents)
    }

    fn order(&self) -> i32 {
        200
    }
    fn name(&self) -> &str {
        "SSR scene history"
    }
    fn in_capture(&self) -> bool {
        false
    }
    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, world| {
            let Some(attempt) = SsrTemporalState::attempt(world, graph) else {
                return;
            };
            let scene = graph.scene_color().to_owned();
            if !graph.has_resource(&scene) || !graph.has_resource("ssr_result") {
                return;
            }
            let Some(history) = world.get_resource::<acacia_render::CurrentViewHistory>() else {
                return;
            };
            let Some(state) = history.state().get::<SsrTemporalState>() else {
                return;
            };
            let shaders = SsrShaderPackages::from_world(world);
            let width = graph.viewport_width();
            let height = graph.viewport_height();
            graph.add_compute_pass("ssr_scene_history", |builder| {
                let scene_id = builder.read(&scene);
                builder.read("ssr_result");
                let output_id = builder.write_color("ssr_scene_color", TextureFormat::Rgba16Float);
                builder.set_compute_execute(move |context, resources| {
                    if !attempt.source_ready() {
                        return;
                    }
                    let Some(package) = shaders.history_copy.as_ref() else {
                        return;
                    };
                    let (Some(input), Some(output)) = (
                        resources.allocations.texture_handle(scene_id),
                        resources.allocations.texture_handle(output_id),
                    ) else {
                        return;
                    };
                    let (Ok(input), Ok(output_view)) =
                        (resources.textures.view(input), resources.textures.view(output))
                    else {
                        return;
                    };
                    if let Err(error) = run_texture_copy(
                        resources.gpu,
                        context.pass(),
                        TextureCopyDispatch {
                            src: input,
                            dst: output_view,
                            extent: [width, height],
                            format: TextureFormat::Rgba16Float,
                            shader_package: package,
                        },
                    ) {
                        tracing::warn!("ssr scene history encoding failed: {error}");
                        return;
                    }
                    state.record_source(&attempt, output, width, height);
                });
            });
            graph.keep_texture("ssr_scene_color");
        });
    }
}

impl acacia_render::engine::NativeRenderFeature for AcaciaSsrSceneHistoryFeature {
    fn requires(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("hdr".into())]
    }
}
