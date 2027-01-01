//! GPU sprite cull compute-pass setup, non-sprite draw collection, and pass
//! viewport resolution shared by [`super::feature::AcaciaSpritesFeature`].

use acacia_core::engine::ToGlam;
use acacia_ecs::world::World;
use acacia_render::camera_pass_rect;
use acacia_render::engine::RhiRenderGraph;
use glam::Vec2;

use crate::atlas_index::{SpriteAtlasIndex, SpriteNormalIndex};
use crate::camera_selection::Render2DView;
use crate::camera2d::pixel_perfect::output_is_capture;
use crate::camera2d::{Render2DSettings, camera_2d_target_size, render_viewport_rect_for_output};
use crate::gpu_cull::{
    NonSpriteDraw, NonSpriteDrawKind, PreparedGpuView, SpriteGpuCullerResource, build_slice_schedule_from_boundaries,
    can_use_bindless, can_use_gpu_indirect,
};
use crate::gpu_table::groups::GroupedDrawPlacer;
use crate::gpu_table::{
    PreparedMaskedSpriteDraw, PreparedMaterialSpriteDraw, PreparedPolygonDraw, SpriteCullParams, SpriteGpuTable,
    encode_slice_boundary_key,
};
use crate::sort::IsometricProjection;
use crate::sprite_mask::{
    PreparedSpriteMaskDraw, ScheduledMaskOp, SpriteMaskInteraction, collect_visible_sprite_masks,
};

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
    let settings = Render2DSettings::from_world(world);
    let iso_axis = world
        .get_resource::<IsometricProjection>()
        .map(|proj| proj.axis)
        .unwrap_or(Vec2::ONE);
    let (viewport_min, viewport_max, cull_bounds, culling_mask) = match view {
        Render2DView::Camera2D(camera) => {
            let screen = camera_2d_target_size(world, &camera.camera);
            let capture = output_is_capture(world);
            let rect = render_viewport_rect_for_output(
                &camera.camera,
                camera.transform.position().to_glam(),
                &screen,
                &settings,
                capture,
            );
            (
                rect.min().to_glam(),
                rect.max().to_glam(),
                1u32,
                camera.camera.culling_mask,
            )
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

pub(crate) fn has_masked_contributor_draw(world: &World) -> bool {
    let Some(registry) = world.get_resource::<RenderDrawRegistry2D>() else {
        return false;
    };
    let mut contributed = Vec::new();
    for contributor in registry.iter() {
        contributed.clear();
        contributor.collect(world, &mut contributed);
        if contributed
            .iter()
            .any(|draw| draw.mask_interaction != SpriteMaskInteraction::None)
        {
            return true;
        }
    }
    false
}

pub(crate) fn collect_view_masks(
    world: &World,
    params: &SpriteCullParams,
    table: Option<&SpriteGpuTable>,
) -> (Vec<PreparedSpriteMaskDraw>, Vec<ScheduledMaskOp>) {
    let Some(atlas_index) = world.get_resource::<SpriteAtlasIndex>() else {
        return (Vec::new(), Vec::new());
    };
    if let Some(group_index) = table.and_then(|t| t.sorting_group_index()) {
        return collect_visible_sprite_masks(world, params, &atlas_index, Some(group_index));
    }
    if crate::sorting_group::world_has_sorting_groups(world) {
        let any_previous = acacia_ecs::engine::has_any_previous_pose_2d(world);
        let alpha = if any_previous {
            acacia_ecs::engine::world_interpolation_alpha(world)
        } else {
            1.0
        };
        let temp = crate::sorting_group::SortingGroupIndex::build(world, any_previous, alpha);
        return collect_visible_sprite_masks(world, params, &atlas_index, Some(&temp));
    }
    collect_visible_sprite_masks(world, params, &atlas_index, None)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn collect_non_sprite_draws(
    world: &World,
    table: Option<&SpriteGpuTable>,
    contributes: bool,
    world_ui_keys: &[u128],
    world_text_keys: &[u128],
    polygon_draws: &[PreparedPolygonDraw],
    masked_draws: &[PreparedMaskedSpriteDraw],
    material_draws: &[PreparedMaterialSpriteDraw],
    mask_ops: &[ScheduledMaskOp],
) -> Vec<NonSpriteDraw> {
    let mut ordered = Vec::new();
    if contributes && let Some(registry) = world.get_resource::<RenderDrawRegistry2D>() {
        let placer = table.and_then(|table| GroupedDrawPlacer::new(world, table));
        let mut contributed = Vec::new();
        let mut placed = Vec::new();
        for (contributor_index, contributor) in registry.iter().enumerate() {
            contributed.clear();
            contributor.collect(world, &mut contributed);
            placed.extend(contributed.iter().map(|draw| {
                let (boundary_key, levels) = placer.as_ref().and_then(|placer| placer.place(draw)).map_or_else(
                    || (encode_slice_boundary_key(draw.sort_key), Vec::new()),
                    |place| (place.boundary_key, place.levels),
                );
                let kind = NonSpriteDrawKind::Contributor {
                    contributor_index,
                    item_index: draw.item_index,
                    mask_interaction: draw.mask_interaction,
                };
                (levels, NonSpriteDraw { boundary_key, kind })
            }));
        }
        // Draws of one group that fall between the same two sprites share a
        // boundary, so their own levels order them.
        placed.sort_by(|(a_levels, a), (b_levels, b)| (a.boundary_key, a_levels).cmp(&(b.boundary_key, b_levels)));
        ordered.extend(placed.into_iter().map(|(_, draw)| draw));
    }
    for (poly_index, poly) in polygon_draws.iter().enumerate() {
        ordered.push(NonSpriteDraw {
            boundary_key: poly.boundary_key,
            kind: NonSpriteDrawKind::PolygonSprite(poly_index),
        });
    }
    for (masked_index, masked) in masked_draws.iter().enumerate() {
        ordered.push(NonSpriteDraw {
            boundary_key: masked.boundary_key,
            kind: NonSpriteDrawKind::MaskedSprite(masked_index),
        });
    }
    for (material_index, material) in material_draws.iter().enumerate() {
        ordered.push(NonSpriteDraw {
            boundary_key: material.boundary_key,
            kind: NonSpriteDrawKind::MaterialSprite(material_index),
        });
    }
    for &op in mask_ops {
        ordered.push(NonSpriteDraw {
            boundary_key: op.boundary_key,
            kind: NonSpriteDrawKind::MaskOp {
                mask_index: op.mask_index,
                op: op.op,
            },
        });
    }
    #[cfg(feature = "ui-integration")]
    for (ui_index, &sort_key) in world_ui_keys.iter().enumerate() {
        ordered.push(NonSpriteDraw {
            boundary_key: encode_slice_boundary_key(sort_key),
            kind: NonSpriteDrawKind::WorldUI(ui_index),
        });
    }
    #[cfg(not(feature = "ui-integration"))]
    let _ = world_ui_keys;
    for (text_index, &sort_key) in world_text_keys.iter().enumerate() {
        ordered.push(NonSpriteDraw {
            boundary_key: encode_slice_boundary_key(sort_key),
            kind: NonSpriteDrawKind::WorldText(text_index),
        });
    }
    // Stable sort preserves contributor registration order and polygon/masked
    // tie-break order while ensuring MaskOp(Increment) runs before tied draws
    // and MaskOp(Decrement) runs after them.
    ordered.sort_by_key(|draw| (draw.boundary_key, draw.kind_tie_rank()));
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
    use_sprite_stencil: bool,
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
            let masked_draws = table.cull_and_sort_masked(&params);
            let material_draws = table.cull_and_sort_materials(&params);
            let (mask_draws, mask_ops) = if use_sprite_stencil {
                collect_view_masks(world, &params, Some(&table))
            } else {
                (Vec::new(), Vec::new())
            };
            let contributes = matches!(active_view, Render2DView::Camera2D(_));
            let non_sprite_draws = collect_non_sprite_draws(
                world,
                Some(&table),
                contributes,
                &ui_keys_for_cull,
                &text_keys_for_cull,
                &polygon_draws,
                &masked_draws,
                &material_draws,
                &mask_ops,
            );
            let boundaries: Vec<[u32; 4]> = non_sprite_draws.iter().map(|d| d.boundary_key).collect();
            let schedule = build_slice_schedule_from_boundaries(&boundaries);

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
                masked_draws,
                material_draws,
                mask_draws,
            });
        });
    });
}

/// Resolved per-pass special sprite and non-sprite draw lists.
pub(crate) struct ResolvedPassDraws {
    pub(crate) polygon_draws: Vec<PreparedPolygonDraw>,
    pub(crate) masked_draws: Vec<PreparedMaskedSpriteDraw>,
    pub(crate) material_draws: Vec<PreparedMaterialSpriteDraw>,
    pub(crate) mask_draws: Vec<PreparedSpriteMaskDraw>,
    pub(crate) non_sprite_draws: Vec<NonSpriteDraw>,
}

/// Resolve the pass's special draw lists from the prepared GPU view (when the
/// cull pass ran) or directly from `SpriteGpuTable` and active `SpriteMask`s.
#[allow(clippy::too_many_arguments)]
pub(crate) fn resolve_pass_draws(
    world: &World,
    view: Render2DView,
    gpu_view: Option<&PreparedGpuView>,
    has_polygon_sprites: bool,
    has_masked_sprites: bool,
    has_material_sprites: bool,
    use_sprite_stencil: bool,
    world_ui_keys: &[u128],
    world_text_keys: &[u128],
) -> ResolvedPassDraws {
    if let Some(v) = gpu_view {
        return ResolvedPassDraws {
            polygon_draws: v.polygon_draws.clone(),
            masked_draws: v.masked_draws.clone(),
            material_draws: v.material_draws.clone(),
            mask_draws: v.mask_draws.clone(),
            non_sprite_draws: v.non_sprite_draws.clone(),
        };
    }
    let table = world.get_resource::<SpriteGpuTable>();
    let params = build_cull_params(world, view, 0, false);
    let polygon_draws = if has_polygon_sprites {
        table
            .as_deref()
            .map(|t| t.cull_and_sort_polygons(&params))
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let masked_draws = if has_masked_sprites {
        table
            .as_deref()
            .map(|t| t.cull_and_sort_masked(&params))
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let material_draws = if has_material_sprites {
        table
            .as_deref()
            .map(|t| t.cull_and_sort_materials(&params))
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let (mask_draws, mask_ops) = if use_sprite_stencil {
        collect_view_masks(world, &params, table.as_deref())
    } else {
        (Vec::new(), Vec::new())
    };
    if (!polygon_draws.is_empty() || !masked_draws.is_empty() || !material_draws.is_empty())
        && let Some(culler_res) = world.get_resource::<SpriteGpuCullerResource>()
    {
        culler_res.lock().set_prepared_view(PreparedGpuView {
            params,
            polygon_draws: polygon_draws.clone(),
            masked_draws: masked_draws.clone(),
            material_draws: material_draws.clone(),
            mask_draws: mask_draws.clone(),
            ..Default::default()
        });
    }
    let non_sprite_draws = collect_non_sprite_draws(
        world,
        table.as_deref(),
        matches!(view, Render2DView::Camera2D(_)),
        world_ui_keys,
        world_text_keys,
        &polygon_draws,
        &masked_draws,
        &material_draws,
        &mask_ops,
    );
    ResolvedPassDraws {
        polygon_draws,
        masked_draws,
        material_draws,
        mask_draws,
        non_sprite_draws,
    }
}

#[derive(Default)]
pub(crate) struct SpecialInstanceBuffers {
    pub(crate) polygon: Option<(acacia_gpu::api::Buffer, u64)>,
    pub(crate) masked: Option<(acacia_gpu::api::Buffer, u64)>,
    pub(crate) material: Option<(acacia_gpu::api::Buffer, u64)>,
    pub(crate) mask: Option<(acacia_gpu::api::Buffer, u64)>,
}

/// Upload reusable GPU instance buffers for polygon sprites, masked sprites,
/// custom-material sprites, and stencil mask draws when any are non-empty.
pub(crate) fn ensure_special_instance_buffers(
    world: &World,
    gpu: &acacia_gpu::GpuDevice,
    draws: &ResolvedPassDraws,
    target_srgb_encode: bool,
) -> SpecialInstanceBuffers {
    if draws.polygon_draws.is_empty()
        && draws.masked_draws.is_empty()
        && draws.material_draws.is_empty()
        && draws.mask_draws.is_empty()
    {
        return SpecialInstanceBuffers::default();
    }
    let Some(culler_res) = world.get_resource::<SpriteGpuCullerResource>() else {
        return SpecialInstanceBuffers::default();
    };
    let mut guard = culler_res.lock();
    let polygon = guard
        .ensure_polygon_instances_buffer(gpu, &draws.polygon_draws)
        .ok()
        .flatten();
    let masked = guard
        .ensure_masked_instances_buffer(gpu, &draws.masked_draws)
        .ok()
        .flatten();
    let material = guard
        .ensure_material_instances_buffer(gpu, &draws.material_draws, target_srgb_encode)
        .ok()
        .flatten();
    let mask = guard
        .ensure_mask_instances_buffer(gpu, &draws.mask_draws)
        .ok()
        .flatten();
    SpecialInstanceBuffers {
        polygon,
        masked,
        material,
        mask,
    }
}
