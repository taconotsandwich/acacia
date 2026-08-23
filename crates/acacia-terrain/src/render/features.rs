use super::*;

/// Terrain contribution to the shared shadow atlas.
///
/// Iterates [`ShadowState::cascades`] and runs one depth-only draw
/// per cascade, each into its own atlas viewport with the cascade's
/// light-space view-projection bound at group 0. When `ShadowState`
/// is absent or has no cascades, the pass emits no terrain draws.
///
/// Spec the design notes §11.4 / §15 ("multi-cascade shadow"). The
/// "coarser clipmap for distant shadows" optimisation in §15 is
/// optional and still deferred — every cascade uses the same
/// clipmap geometry as the GBuffer pass.
#[derive(Debug, Default)]
pub struct TerrainShadowFeature;

impl RenderFeature for TerrainShadowFeature {
    fn id(&self) -> &'static str {
        "acacia::terrain_shadow"
    }
    fn name(&self) -> &str {
        "Terrain Shadow"
    }
    fn description(&self) -> &str {
        "Renders terrain depth into the shared shadow atlas per cascade."
    }

    fn build(&self, graph: &mut RenderGraph, world: &World) {
        // Only contribute when the shadow atlas is in use — without
        // it the pass would have nothing to write into and the
        // graph would fail validation.
        if !graph.has_resource(resources::SHADOW_ATLAS) {
            return;
        }
        let _ = world;
        graph.add_pass(TERRAIN_SHADOW_PASS, |b| {
            // The atlas is already declared by the mesh shadow pass as a
            // depth target. Attach it as a *depth* attachment that loads
            // (preserves) the mesh contribution so terrain depth
            // accumulates into the same texture. `read_depth` gives the
            // load-not-clear depth-stencil binding the depth-only shadow
            // pipeline needs — `write_to` would (incorrectly) bind the
            // `Depth32Float` atlas as a color attachment, which fails wgpu
            // validation ("not a color format") the moment this pass
            // actually executes against a real adapter.
            b.read_depth(resources::SHADOW_ATLAS);
            b.set_execute_with_world(|ctx, world, _res| {
                let Some(resources) = world.get_resource::<TerrainRenderResources>() else {
                    return;
                };
                let Some(gpu) = world.get_resource::<GpuDevice>() else {
                    return;
                };
                draw_terrain_shadow(ctx, world, &resources, &gpu);
            });
        });
    }
}

/// Run the terrain shadow pass, looping over every cascade in
/// [`acacia_light3d::ShadowState`]. Each cascade gets its own atlas
/// viewport + scissor, its own light-space view-projection uniform,
/// and a fresh group-0 bind group; everything else (frame uniform,
/// ring uniform, textures, per-terrain bindings) is rebuilt inside
/// [`draw_terrain_passes`] per terrain.
///
fn draw_terrain_shadow(
    context: &mut acacia_render::RenderPassContext<'_>,
    world: &World,
    resources: &TerrainRenderResources,
    gpu: &GpuDevice,
) {
    let shadow_state = world.get_resource::<acacia_light3d::ShadowState>();
    let cascades: &[acacia_light3d::CascadeData] = shadow_state
        .as_deref()
        .map(|s| s.cascades.as_slice())
        .unwrap_or(&[]);

    // Each cascade: build a per-cascade view-projection uniform +
    // bind group, set the atlas viewport, then issue the per-terrain
    // draws. The cascade buffer + bind group are dropped at the end
    // of the closure; wgpu's refcounted resource model keeps them
    // alive until the encoded commands are submitted.
    for cascade in cascades {
        let [vx, vy, vw, vh] = cascade.viewport;
        if vw == 0 || vh == 0 {
            continue;
        }
        context
            .pass()
            .set_viewport(vx as f32, vy as f32, vw as f32, vh as f32, 0.0, 1.0);
        context.pass().set_scissor_rect(vx, vy, vw, vh);

        let cascade_bg =
            match build_cascade_view_bind_group(context, gpu, resources, cascade.view_proj) {
                Ok(bind_group) => bind_group,
                Err(error) => {
                    tracing::warn!(%error, "failed to create terrain cascade bind group");
                    continue;
                }
            };
        draw_terrain_passes(
            context,
            world,
            resources,
            gpu,
            TerrainPassKind::Shadow,
            Some(&cascade_bg),
            Some(cascade.view_proj),
        );
    }
}

/// Build a per-cascade group-0 bind group that satisfies the terrain
/// shadow pipeline's view-uniform layout. The shader only reads the
/// 4x4 view-projection (first 64 bytes of `ViewUniform`); the
/// remaining `camera_world` slot is left zeroed since the shadow
/// shader does not sample it. The buffer is sized to the full
/// `ViewUniform` so it matches the bind-group layout's binding-size
/// expectations without needing a separate layout.
pub(super) fn build_cascade_view_bind_group(
    context: &mut acacia_render::RenderPassContext<'_>,
    gpu: &GpuDevice,
    resources: &TerrainRenderResources,
    view_proj: glam::Mat4,
) -> Result<acacia_gpu::api::BindGroup, acacia_gpu::GpuError> {
    let view_uniform = crate::pipeline::ViewUniform {
        view_projection: view_proj.to_cols_array_2d(),
        // `camera_world` is unused by the shadow shader — pad with
        // zero. A non-zero w would be misleading; the shadow vertex
        // stage never reads this field anyway.
        camera_world: [0.0, 0.0, 0.0, 0.0],
    };
    let buffer = gpu.create_buffer(&acacia_gpu::api::BufferDescriptor {
        label: Some("acacia.terrain.shadow.cascade_view_proj"),
        size: std::mem::size_of::<crate::pipeline::ViewUniform>() as u64,
        usage: acacia_gpu::api::BufferUsages::UNIFORM | acacia_gpu::api::BufferUsages::COPY_DST,
    })?;
    context.write_buffer(&buffer, 0, bytemuck::bytes_of(&view_uniform));
    gpu.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
        label: Some("acacia.terrain.shadow.cascade_view_bg"),
        layout: &resources.view_bgl,
        entries: &[acacia_gpu::api::BindGroupEntry {
            binding: 0,
            resource: buffer.as_entire_binding(),
        }],
    })
}

/// LOD-color debug overlay. Toggled by
/// [`crate::debug::TerrainDebugSettings`].
#[derive(Debug, Default)]
pub struct TerrainDebugLodFeature;

impl RenderFeature for TerrainDebugLodFeature {
    fn id(&self) -> &'static str {
        "acacia::terrain_debug_lod"
    }
    fn name(&self) -> &str {
        "Terrain Debug LOD"
    }
    fn description(&self) -> &str {
        "Replacement overlay that tints each clipmap ring with a distinct LOD colour."
    }

    fn build(&self, graph: &mut RenderGraph, world: &World) {
        let Some(settings) = world
            .get_resource::<TerrainDebugSettings>()
            .map(|settings| *settings)
        else {
            return;
        };
        if !settings.lod_overlay {
            return;
        }
        let debug_format = world
            .get_resource::<acacia_render::FrameTarget>()
            .map(|ft| ft.format)
            .unwrap_or_else(|| {
                world
                    .get_resource::<RenderTargetSettings>()
                    .map(|settings| *settings)
                    .map(|s| s.ldr_format)
                    .unwrap_or(TextureFormat::Rgba8UnormSrgb)
            });
        graph.add_pass(TERRAIN_DEBUG_LOD_PASS, |b| {
            b.write_color(resources::OUTPUT, debug_format);
            b.set_execute_with_world(|ctx, world, _res| {
                let Some(resources) = world.get_resource::<TerrainRenderResources>() else {
                    return;
                };
                let Some(gpu) = world.get_resource::<GpuDevice>() else {
                    return;
                };
                draw_terrain_passes(
                    ctx,
                    world,
                    &resources,
                    &gpu,
                    TerrainPassKind::Debug,
                    None,
                    None,
                );
            });
        });
    }
}
