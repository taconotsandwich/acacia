use super::*;
use acacia_render::RenderPassEvent;

use acacia_light3d::shadow::{
    LocalShadowKind, MAX_CASCADES, MAX_SPOT_SHADOWS, POINT_CUBE_ARRAY_LAYERS, POINT_SHADOW_FACE_COUNT,
};
use acacia_light3d::{ShadowConfig, ShadowState};
use acacia_material::shadow_feature::{cascade_array_resolution, point_cube_resolution, spot_array_resolution};

/// Terrain contribution to the existing directional and local shadow maps.
#[derive(Debug, Default)]
pub struct AcaciaTerrainShadowFeature;

impl AcaciaRenderFeature for AcaciaTerrainShadowFeature {
    fn id(&self) -> &'static str {
        "acacia::terrain_shadow"
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(RenderPassEvent::Shadows)
    }

    fn order(&self) -> i32 {
        100
    }

    fn name(&self) -> &str {
        "Terrain Shadow"
    }

    fn description(&self) -> &str {
        "Renders terrain depth into the shared directional and local shadow maps."
    }

    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, world| {
            if graph.has_resource("shadow_cascades") {
                let Some(state) = world.get_resource::<ShadowState>() else {
                    return;
                };
                let config = world
                    .get_resource::<ShadowConfig>()
                    .map(|config| config.clone())
                    .unwrap_or_default();
                let bias = acacia_light3d::engine::shadow_depth_bias_state(
                    config.depth_bias,
                    config.slope_bias,
                    state.directional_bias,
                    false,
                );
                let count = state.cascades.len() as u32;
                let resolution = cascade_array_resolution(&config, count);
                for (index, cascade) in state.cascades.iter().copied().enumerate() {
                    graph.add_pass(&format!("terrain_shadow_cascade_{index}"), move |builder| {
                        builder.read_depth("shadow_cascades");
                        builder.write_depth_array_layer(
                            "shadow_cascades",
                            TextureFormat::Depth32Float,
                            resolution,
                            count,
                            index as u32,
                        );
                        builder.set_execute_with_world(move |context, world, res| {
                            let Some(resources) = world.get_resource::<TerrainRenderResources>() else {
                                return;
                            };
                            draw_terrain_shadow_view(
                                context,
                                world,
                                &resources,
                                res.gpu,
                                (
                                    index,
                                    cascade.view_proj,
                                    camera_xz(world),
                                    [0, 0, resolution, resolution],
                                ),
                                TerrainUniformUse::Output,
                                bias,
                            );
                        });
                    });
                }
                return;
            }
            if !graph.has_resource(resources::SHADOW_ATLAS) {
                return;
            }
            graph.add_pass(TERRAIN_SHADOW_PASS, |builder| {
                builder.write_depth(resources::SHADOW_ATLAS, TextureFormat::Depth32Float);
                builder.set_execute_with_world(|context, world, res| {
                    let Some(resources) = world.get_resource::<TerrainRenderResources>() else {
                        return;
                    };
                    let Some(state) = world.get_resource::<ShadowState>() else {
                        return;
                    };
                    let config = world
                        .get_resource::<ShadowConfig>()
                        .map(|config| config.clone())
                        .unwrap_or_default();
                    let bias = acacia_light3d::engine::shadow_depth_bias_state(
                        config.depth_bias,
                        config.slope_bias,
                        state.directional_bias,
                        false,
                    );
                    let center = camera_xz(world);
                    for (index, cascade) in state.cascades.iter().enumerate() {
                        draw_terrain_shadow_view(
                            context,
                            world,
                            &resources,
                            res.gpu,
                            (index, cascade.view_proj, center, cascade.viewport),
                            TerrainUniformUse::Output,
                            bias,
                        );
                    }
                });
            });
        });
    }

    fn add_frame_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, world| {
            let Some(state) = world.get_resource::<ShadowState>() else {
                return;
            };
            let config = world
                .get_resource::<ShadowConfig>()
                .map(|config| config.clone())
                .unwrap_or_default();
            for (index, shadow) in state.local_shadows.iter().copied().enumerate() {
                let (resource, resolution, layers, layer, name) = match shadow.kind {
                    LocalShadowKind::PointFace => (
                        "shadow_point_cubes",
                        point_cube_resolution(&config),
                        POINT_CUBE_ARRAY_LAYERS,
                        shadow.point_cube_index * POINT_SHADOW_FACE_COUNT + shadow.face_index,
                        format!(
                            "terrain_shadow_point_{}_face_{}",
                            shadow.point_cube_index, shadow.face_index
                        ),
                    ),
                    LocalShadowKind::Spot | LocalShadowKind::Area => (
                        "shadow_spot_array",
                        spot_array_resolution(&config),
                        MAX_SPOT_SHADOWS,
                        shadow.spot_array_index,
                        format!("terrain_shadow_spot_{}", shadow.spot_array_index),
                    ),
                };
                if !graph.has_resource(resource) {
                    continue;
                }
                let bias = acacia_light3d::engine::shadow_depth_bias_state(
                    config.depth_bias,
                    config.slope_bias,
                    shadow.bias,
                    shadow.kind == LocalShadowKind::Area,
                );
                graph.add_pass(&name, move |builder| {
                    builder.read_depth(resource);
                    builder.write_depth_array_layer(resource, TextureFormat::Depth32Float, resolution, layers, layer);
                    builder.set_execute_with_world(move |context, world, res| {
                        let Some(resources) = world.get_resource::<TerrainRenderResources>() else {
                            return;
                        };
                        let center = Vec2::new(shadow.world_position.x, shadow.world_position.z);
                        draw_terrain_shadow_view(
                            context,
                            world,
                            &resources,
                            res.gpu,
                            (MAX_CASCADES + index, shadow.view_proj, center, shadow.viewport),
                            TerrainUniformUse::FrameShadow(index),
                            bias,
                        );
                    });
                });
            }
        });
    }
}

impl acacia_render::engine::NativeRenderFeature for AcaciaTerrainShadowFeature {}

fn draw_terrain_shadow_view(
    context: &mut acacia_render::RenderPassContext<'_>,
    world: &World,
    resources: &TerrainRenderResources,
    gpu: &GpuDevice,
    view: (usize, Mat4, Vec2, [u32; 4]),
    uniform_use: TerrainUniformUse,
    bias: acacia_rhi::DepthBiasState,
) {
    let (index, view_projection, center, [x, y, width, height]) = view;
    if width == 0 || height == 0 {
        return;
    }
    context
        .pass()
        .set_viewport(x as f32, y as f32, width as f32, height as f32, 0.0, 1.0);
    context.pass().set_scissor_rect(x, y, width, height);
    let group = match build_cascade_view_bind_group(context, gpu, resources, index, view_projection) {
        Ok(group) => group,
        Err(error) => {
            tracing::warn!(%error, "failed to create terrain shadow view bind group");
            return;
        }
    };
    draw_terrain_passes(
        context,
        world,
        resources,
        gpu,
        TerrainPassKind::Shadow {
            center,
            uniform_use,
            bias,
        },
        Some(&group),
        Some(view_projection),
    );
}

/// Bind the canonical shadow projection. Shadow displacement uses its
/// explicit clipmap centre; the shader does not read camera_world.
pub(super) fn build_cascade_view_bind_group(
    context: &mut acacia_render::RenderPassContext<'_>,
    gpu: &GpuDevice,
    resources: &TerrainRenderResources,
    index: usize,
    view_projection: Mat4,
) -> Result<acacia_gpu::api::BindGroup, acacia_gpu::GpuError> {
    let uniform = crate::pipeline::ViewUniform {
        view_projection: view_projection.to_cols_array_2d(),
        camera_world: [0.0; 4],
    };
    let buffer = stream_uniform(
        context,
        gpu,
        &resources.cascade_views,
        index,
        bytemuck::bytes_of(&uniform),
    )?;
    gpu.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
        label: Some("acacia.terrain.shadow.cascade_view_bg"),
        layout: &resources.view_bgl,
        lifetime: acacia_rhi::BindGroupLifetime::Transient,
        entries: &[acacia_gpu::api::BindGroupEntry {
            binding: 0,
            resource: buffer.as_entire_binding(),
        }],
    })
}

/// LOD-color debug overlay. Toggled by
/// [`crate::debug::TerrainDebugSettings`].
#[derive(Debug, Default)]
pub struct AcaciaTerrainDebugLodFeature;

impl AcaciaRenderFeature for AcaciaTerrainDebugLodFeature {
    fn in_capture(&self) -> bool {
        false
    }

    fn id(&self) -> &'static str {
        "acacia::terrain_debug_lod"
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(RenderPassEvent::AfterComposite)
    }

    fn order(&self) -> i32 {
        200
    }
    fn name(&self) -> &str {
        "Terrain Debug LOD"
    }
    fn description(&self) -> &str {
        "Replacement overlay that tints each clipmap ring with a distinct LOD colour."
    }

    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, world| {
            let Some(settings) = world.get_resource::<TerrainDebugSettings>().map(|settings| *settings) else {
                return;
            };
            if !settings.lod_overlay || !graph.has_resource(FRAME_TARGET_GRAPH_OUTPUT) {
                return;
            }
            // The format of the output this graph renders, which differs from
            // the window's for a camera drawing into a render texture.
            let Some(color_format) = acacia_render::graph_output_format(graph, world) else {
                return;
            };
            graph.add_pass(TERRAIN_DEBUG_LOD_PASS, |b| {
                // Over what the camera drew into its output before.
                b.write_to(FRAME_TARGET_GRAPH_OUTPUT);
                b.set_execute_with_world(move |ctx, world, res| {
                    let Some(resources) = world.get_resource::<TerrainRenderResources>() else {
                        return;
                    };
                    draw_terrain_passes(
                        ctx,
                        world,
                        &resources,
                        res.gpu,
                        TerrainPassKind::Debug(color_format),
                        None,
                        None,
                    );
                });
            });
        });
    }
}

impl acacia_render::engine::NativeRenderFeature for AcaciaTerrainDebugLodFeature {}
