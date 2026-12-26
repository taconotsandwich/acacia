//! GPU sprite cull compute-pass setup, non-sprite draw collection, and pass
//! viewport resolution shared by [`super::feature::AcaciaSpritesFeature`].

use acacia_ecs::world::World;
use acacia_render::camera_pass_rect;
use acacia_render::engine::RhiRenderGraph;
use glam::Vec2;

use crate::atlas_index::{SpriteAtlasIndex, SpriteNormalIndex};
use crate::camera_selection::Render2DView;
use crate::camera2d::pixel_perfect::output_is_capture;
use crate::camera2d::{PixelsPerUnit, camera_2d_target_size, render_viewport_rect_for_output};
use crate::gpu_cull::{
    NonSpriteDraw, NonSpriteDrawKind, PreparedGpuView, SpriteGpuCullerResource, build_slice_schedule, can_use_bindless,
    can_use_gpu_indirect,
};
use crate::gpu_table::{PreparedPolygonDraw, SpriteCullParams, SpriteGpuTable};
use crate::sort::IsometricProjection;

use super::contributor::RenderDrawRegistry2D;

#[derive(Clone, Copy)]
pub(crate) struct PassOutputSizing {
    pub(crate) job_native: Option<(u32, u32, u32, u32)>,
    pub(crate) native: (u32, u32, u32, u32),
    pub(crate) writes_output: bool,
    pub(crate) output_import: Option<acacia_gpu::GpuTextureId>,
}

pub(crate) fn build_cull_params(
    world: &World,
    view: Render2DView,
    sprite_count: u32,
    supports_first_instance: bool,
) -> SpriteCullParams {
    let ppu = world
        .get_resource::<PixelsPerUnit>()
        .map(|ppu| *ppu)
        .unwrap_or_default();
    let iso_axis = world
        .get_resource::<IsometricProjection>()
        .map(|proj| proj.axis)
        .unwrap_or(Vec2::ONE);
    let (viewport_min, viewport_max, cull_bounds, culling_mask) = match view {
        Render2DView::Camera2D(camera) => {
            let screen = camera_2d_target_size(world, &camera.camera);
            let capture = output_is_capture(world);
            let rect =
                render_viewport_rect_for_output(&camera.camera, camera.transform.position(), &screen, &ppu, capture);
            (rect.min(), rect.max(), 1u32, camera.camera.culling_mask)
        }
        Render2DView::World3D { culling_mask, .. } => (Vec2::ZERO, Vec2::ZERO, 0u32, culling_mask),
    };
    SpriteCullParams {
        viewport_min_x: viewport_min.x,
        viewport_min_y: viewport_min.y,
        viewport_max_x: viewport_max.x,
        viewport_max_y: viewport_max.y,
        iso_axis_x: iso_axis.x,
        iso_axis_y: iso_axis.y,
        cull_bounds,
        culling_mask,
        sprite_count,
        sort_capacity: 0,
        slice_count: 1,
        use_first_instance: u32::from(supports_first_instance),
    }
}

pub(crate) fn collect_non_sprite_draws(
    world: &World,
    contributes: bool,
    world_ui_keys: &[u128],
    world_text_keys: &[u128],
    polygon_draws: &[PreparedPolygonDraw],
) -> Vec<NonSpriteDraw> {
    let mut ordered = Vec::new();
    let mut contributed = Vec::new();
    if contributes && let Some(registry) = world.get_resource::<RenderDrawRegistry2D>() {
        for (contributor_index, contributor) in registry.iter().enumerate() {
            contributed.clear();
            contributor.collect(world, &mut contributed);
            ordered.extend(contributed.iter().map(|draw| NonSpriteDraw {
                sort_key: draw.sort_key,
                kind: NonSpriteDrawKind::Contributor {
                    contributor_index,
                    item_index: draw.item_index,
                },
            }));
        }
    }
    for (poly_index, poly) in polygon_draws.iter().enumerate() {
        ordered.push(NonSpriteDraw {
            sort_key: poly.sort_key,
            kind: NonSpriteDrawKind::PolygonSprite(poly_index),
        });
    }
    #[cfg(feature = "ui-integration")]
    for (ui_index, &sort_key) in world_ui_keys.iter().enumerate() {
        ordered.push(NonSpriteDraw {
            sort_key,
            kind: NonSpriteDrawKind::WorldUI(ui_index),
        });
    }
    #[cfg(not(feature = "ui-integration"))]
    let _ = world_ui_keys;
    for (text_index, &sort_key) in world_text_keys.iter().enumerate() {
        ordered.push(NonSpriteDraw {
            sort_key,
            kind: NonSpriteDrawKind::WorldText(text_index),
        });
    }
    // Stable sort preserves contributor registration order and polygon tie-break order.
    ordered.sort_by_key(|draw| draw.sort_key);
    ordered
}

pub(crate) fn resolve_pass_viewport(
    view: Render2DView,
    sizing: PassOutputSizing,
    target_extent: (u32, u32),
    resources: &acacia_render::context::RenderResources<'_>,
) -> Option<acacia_render::CameraViewportPixels> {
    let (width, height) = target_extent;
    match (view, sizing.job_native) {
        (Render2DView::Camera2D(camera), Some(native)) => {
            let output = if sizing.writes_output {
                Some((width, height))
            } else {
                sizing
                    .output_import
                    .and_then(|handle| resources.textures.texture(handle).ok())
                    .map(|output| (output.width(), output.height()))
            };
            let (output_width, output_height) = output?;
            camera_pass_rect(
                acacia_render::engine::viewport_pixel_rect(camera.camera.viewport(), output_width, output_height),
                native,
                (!sizing.writes_output).then_some((width, height)),
            )
        }
        (Render2DView::Camera2D(camera), None) => Some(acacia_render::engine::viewport_pixel_rect(
            camera.camera.viewport(),
            width,
            height,
        )),
        (Render2DView::World3D { .. }, _) if sizing.writes_output => {
            let (x, y, width, height) = sizing.native;
            Some(acacia_render::CameraViewportPixels { x, y, width, height })
        }
        (Render2DView::World3D { .. }, _) => Some(acacia_render::CameraViewportPixels {
            x: 0,
            y: 0,
            width,
            height,
        }),
    }
}

pub(crate) fn add_sprite_cull_pass(
    graph: &mut RhiRenderGraph,
    cull_pass_name: &'static str,
    cull_ready_name: &'static str,
    active_view: Render2DView,
    lit_any: bool,
    interleaved_keys: (Vec<u128>, Vec<u128>),
) {
    let (ui_keys_for_cull, text_keys_for_cull) = interleaved_keys;
    graph.add_compute_pass(cull_pass_name, move |builder| {
        builder.write_buffer(cull_ready_name, acacia_rhi::BufferUsages::STORAGE, 4);
        builder.set_compute_execute_with_world(move |context, world, resources| {
            use crate::render_resources::SpriteRenderResources;

            let (Some(table), Some(sprite_resources), Some(culler_res)) = (
                world.get_resource::<SpriteGpuTable>(),
                world.get_resource::<SpriteRenderResources>(),
                world.get_resource::<SpriteGpuCullerResource>(),
            ) else {
                return;
            };
            let Some(table_buffer) = table.gpu_buffer() else {
                return;
            };
            let params = build_cull_params(
                world,
                active_view,
                table.high_water() as u32,
                sprite_resources.supports_first_instance,
            );
            let polygon_draws = table.cull_and_sort_polygons(&params);
            let contributes = matches!(active_view, Render2DView::Camera2D(_));
            let non_sprite_draws = collect_non_sprite_draws(
                world,
                contributes,
                &ui_keys_for_cull,
                &text_keys_for_cull,
                &polygon_draws,
            );
            let keys: Vec<u128> = non_sprite_draws.iter().map(|d| d.sort_key).collect();
            let schedule = build_slice_schedule(&keys);

            let atlas_count = world
                .get_resource::<SpriteAtlasIndex>()
                .map_or(0, |idx| idx.entries().len());
            let normal_count = world
                .get_resource::<SpriteNormalIndex>()
                .map_or(1, |idx| idx.textures().len());
            let uniform_filter_mode = table.uniform_filter_mode_for_mask(params.culling_mask);
            let use_bindless = can_use_bindless(
                atlas_count,
                normal_count,
                lit_any,
                sprite_resources.bindless_atlas_capacity,
                sprite_resources.bindless_normal_capacity,
            );
            let gpu_indirect_ok = can_use_gpu_indirect(
                use_bindless,
                atlas_count,
                normal_count,
                lit_any,
                sprite_resources.supports_first_instance,
                schedule.slice_count(),
                uniform_filter_mode.is_some(),
            );
            let mut culler = culler_res.lock();
            let encoded_ok = if gpu_indirect_ok {
                match culler.prepare_and_encode(
                    resources.gpu,
                    &sprite_resources,
                    table_buffer,
                    table.gpu_buffer_generation(),
                    context.pass(),
                    params,
                    &schedule.boundary_keys,
                ) {
                    Ok(()) => true,
                    Err(error) => {
                        tracing::warn!(%error, "GPU sprite cull pass failed");
                        false
                    }
                }
            } else {
                false
            };
            culler.set_prepared_view(PreparedGpuView {
                gpu_indirect_ok: encoded_ok,
                use_bindless: encoded_ok && use_bindless,
                uniform_filter_mode,
                params,
                schedule,
                non_sprite_draws,
                polygon_draws,
            });
        });
    });
}
