use acacia_app::{SortLayer, SortOrder};
use acacia_core::FilterMode;
use acacia_ecs::world::World;
#[cfg(feature = "lighting-2d")]
use acacia_gpu::GpuTextureId;
use glam::Vec2;

use crate::atlas_index::SpriteAtlasIndex;
#[cfg(feature = "lighting-2d")]
use crate::atlas_index::SpriteNormalIndex;
use crate::gpu_cull::{GpuPreparedDrawBuffers, NonSpriteDraw, PreparedGpuView};
use crate::gpu_table::{
    PreparedMaskedSpriteDraw, PreparedMaterialSpriteDraw, PreparedPolygonDraw, SpriteCullParams, SpriteGpuTable,
};
use crate::instance::SpriteInstance;
use crate::polygon_mesh::SpritePolygonMeshCache;
use crate::render_resources::SpriteStencilPipelines;
use crate::sorting_group::{SORTING_GROUP_W1_TAG, sort_depth_bits};
use crate::sprite_mask::{MaskStencilOp, PreparedSpriteMaskDraw};
use crate::sprite_material::{SpriteMaterialDepthStencil, SpriteMaterialGpuCache, SpriteMaterialPipelineKey};

use super::quad_bounds;

#[allow(clippy::too_many_arguments)]
pub(crate) fn submit_gpu_sprite_slice(
    world: &World,
    pass: &mut acacia_gpu::api::RenderPass<'_>,
    gpu: &acacia_gpu::GpuDevice,
    textures: &acacia_gpu::TextureStore,
    resources: &crate::render_resources::SpriteRenderResources,
    pipelines: &crate::render_resources::SpritePipelines,
    buffers: &GpuPreparedDrawBuffers,
    use_bindless: bool,
    uniform_filter_mode: Option<FilterMode>,
    lit: bool,
    slice_index: usize,
) {
    use crate::gpu_table::DrawIndexedIndirectArgs;
    use crate::view_uniform::SpriteViewBuffer;

    let Some(view) = world.get_resource::<SpriteViewBuffer>() else {
        return;
    };

    if use_bindless {
        let Some(pipeline) = pipelines.sprite_bindless(lit) else {
            return;
        };
        let Some(atlas_bg) = buffers.bindless_atlas_bg.as_ref() else {
            return;
        };
        pass.set_pipeline(pipeline);
        pass.set_vertex_buffer(0, resources.quad_vertex_buffer.slice(..));
        pass.set_vertex_buffer(1, buffers.sorted_instances.slice(0..buffers.current_bytes));
        pass.set_index_buffer(resources.quad_index_buffer.slice(..), acacia_rhi::IndexFormat::Uint16);
        pass.set_bind_group(0, &view.bind_group, &[]);
        pass.set_bind_group(1, atlas_bg, &[]);
        #[cfg(feature = "lighting-2d")]
        if lit {
            let Some(normal_bg) = buffers.bindless_normal_bg.as_ref() else {
                return;
            };
            pass.set_bind_group(2, normal_bg, &[]);
        }
    } else {
        // Non-bindless single-atlas indirect path.
        let Some(atlas_index) = world.get_resource::<SpriteAtlasIndex>() else {
            return;
        };
        let Some(entry) = atlas_index.entries().first() else {
            return;
        };
        let Ok(atlas_view) = textures.view(entry.texture) else {
            return;
        };
        let filter_mode = uniform_filter_mode.unwrap_or(entry.filter_mode);
        let Ok(atlas_bg) = resources.atlas_bind_group(gpu, entry.texture, filter_mode, atlas_view) else {
            return;
        };
        pass.set_pipeline(pipelines.sprite(entry.alpha_mode, lit));
        pass.set_vertex_buffer(0, resources.quad_vertex_buffer.slice(..));
        pass.set_vertex_buffer(1, buffers.sorted_instances.slice(0..buffers.current_bytes));
        pass.set_index_buffer(resources.quad_index_buffer.slice(..), acacia_rhi::IndexFormat::Uint16);
        pass.set_bind_group(0, &view.bind_group, &[]);
        pass.set_bind_group(1, &atlas_bg, &[]);
        #[cfg(feature = "lighting-2d")]
        if lit {
            let normal_handle = world
                .get_resource::<SpriteNormalIndex>()
                .and_then(|idx| idx.textures().first().copied())
                .filter(|&tex| tex != GpuTextureId::PLACEHOLDER)
                .unwrap_or(resources.default_normal_texture);
            let Ok(normal_view) = textures.view(normal_handle) else {
                return;
            };
            let Ok(normal_bg) = resources.normal_bind_group(gpu, normal_handle, filter_mode, normal_view) else {
                return;
            };
            pass.set_bind_group(2, &normal_bg, &[]);
        }
    }

    let offset = (slice_index * std::mem::size_of::<DrawIndexedIndirectArgs>()) as u64;
    pass.draw_indexed_indirect(&buffers.indirect_args, offset);
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn submit_polygon_sprite_draw(
    world: &World,
    pass: &mut acacia_gpu::api::RenderPass<'_>,
    gpu: &acacia_gpu::GpuDevice,
    textures: &acacia_gpu::TextureStore,
    resources: &crate::render_resources::SpriteRenderResources,
    pipelines: &crate::render_resources::SpritePipelines,
    polygon_instances: &(acacia_gpu::api::Buffer, u64),
    draw: &PreparedPolygonDraw,
    poly_index: usize,
    lit: bool,
    #[cfg(feature = "lighting-2d")] lighting: Option<&acacia_gpu::api::BindGroup>,
) {
    use crate::view_uniform::SpriteViewBuffer;

    let (Some(view), Some(atlas_index), Some(mesh_cache)) = (
        world.get_resource::<SpriteViewBuffer>(),
        world.get_resource::<SpriteAtlasIndex>(),
        world.get_resource::<SpritePolygonMeshCache>(),
    ) else {
        return;
    };
    let Some(mesh) = mesh_cache.get(draw.sprite_id) else {
        return;
    };
    let Some(atlas_entry) = atlas_index.entries().get(draw.atlas_index as usize) else {
        return;
    };
    let Ok(atlas_view) = textures.view(atlas_entry.texture) else {
        return;
    };
    let Ok(atlas_bg) = resources.atlas_bind_group(gpu, atlas_entry.texture, draw.filter_mode, atlas_view) else {
        return;
    };
    pass.set_pipeline(pipelines.sprite(draw.alpha_mode, lit));
    pass.set_vertex_buffer(0, mesh.vertex_buffer.slice(..));
    pass.set_vertex_buffer(1, polygon_instances.0.slice(0..polygon_instances.1));
    pass.set_index_buffer(mesh.index_buffer.slice(..), acacia_rhi::IndexFormat::Uint16);
    pass.set_bind_group(0, &view.bind_group, &[]);
    pass.set_bind_group(1, &atlas_bg, &[]);
    #[cfg(feature = "lighting-2d")]
    if lit {
        let normal_handle = world
            .get_resource::<SpriteNormalIndex>()
            .and_then(|idx| idx.textures().get(draw.normal_index as usize).copied())
            .filter(|&tex| tex != GpuTextureId::PLACEHOLDER)
            .unwrap_or(resources.default_normal_texture);
        let Ok(normal_view) = textures.view(normal_handle) else {
            return;
        };
        let Ok(normal_bg) = resources.normal_bind_group(gpu, normal_handle, draw.filter_mode, normal_view) else {
            return;
        };
        pass.set_bind_group(2, &normal_bg, &[]);
        if let Some(group) = lighting {
            pass.set_bind_group(3, group, &[]);
        }
    }
    pass.draw_indexed(0..mesh.index_count, 0, (poly_index as u32)..(poly_index as u32 + 1));
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn submit_masked_sprite_draw(
    world: &World,
    pass: &mut acacia_gpu::api::RenderPass<'_>,
    gpu: &acacia_gpu::GpuDevice,
    textures: &acacia_gpu::TextureStore,
    resources: &crate::render_resources::SpriteRenderResources,
    pipelines: &crate::render_resources::SpritePipelines,
    stencil_pipelines: Option<&SpriteStencilPipelines>,
    masked_instances: &(acacia_gpu::api::Buffer, u64),
    draw: &PreparedMaskedSpriteDraw,
    masked_index: usize,
    lit: bool,
    #[cfg(feature = "lighting-2d")] lighting: Option<&acacia_gpu::api::BindGroup>,
) {
    use crate::view_uniform::SpriteViewBuffer;

    let (Some(view), Some(atlas_index)) = (
        world.get_resource::<SpriteViewBuffer>(),
        world.get_resource::<SpriteAtlasIndex>(),
    ) else {
        return;
    };
    let Some(atlas_entry) = atlas_index.entries().get(draw.atlas_index as usize) else {
        return;
    };
    let Ok(atlas_view) = textures.view(atlas_entry.texture) else {
        return;
    };
    let Ok(atlas_bg) = resources.atlas_bind_group(gpu, atlas_entry.texture, draw.filter_mode, atlas_view) else {
        return;
    };
    let pipeline = match stencil_pipelines {
        Some(sp) => sp.sprite_for(draw.mask_interaction, draw.alpha_mode, lit),
        None => pipelines.sprite(draw.alpha_mode, lit),
    };
    let index_count = if let Some(sprite_id) = draw.mesh_sprite_id {
        let Some(mesh_cache) = world.get_resource::<SpritePolygonMeshCache>() else {
            return;
        };
        let Some(mesh) = mesh_cache.get(sprite_id) else {
            return;
        };
        pass.set_vertex_buffer(0, mesh.vertex_buffer.slice(..));
        pass.set_index_buffer(mesh.index_buffer.slice(..), acacia_rhi::IndexFormat::Uint16);
        mesh.index_count
    } else {
        pass.set_vertex_buffer(0, resources.quad_vertex_buffer.slice(..));
        pass.set_index_buffer(resources.quad_index_buffer.slice(..), acacia_rhi::IndexFormat::Uint16);
        6
    };
    pass.set_pipeline(pipeline);
    pass.set_vertex_buffer(1, masked_instances.0.slice(0..masked_instances.1));
    pass.set_bind_group(0, &view.bind_group, &[]);
    pass.set_bind_group(1, &atlas_bg, &[]);
    #[cfg(feature = "lighting-2d")]
    if lit {
        let normal_handle = world
            .get_resource::<SpriteNormalIndex>()
            .and_then(|idx| idx.textures().get(draw.normal_index as usize).copied())
            .filter(|&tex| tex != GpuTextureId::PLACEHOLDER)
            .unwrap_or(resources.default_normal_texture);
        let Ok(normal_view) = textures.view(normal_handle) else {
            return;
        };
        let Ok(normal_bg) = resources.normal_bind_group(gpu, normal_handle, draw.filter_mode, normal_view) else {
            return;
        };
        pass.set_bind_group(2, &normal_bg, &[]);
        if let Some(group) = lighting {
            pass.set_bind_group(3, group, &[]);
        }
    }
    pass.draw_indexed(0..index_count, 0, (masked_index as u32)..(masked_index as u32 + 1));
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn submit_mask_op_draw(
    world: &World,
    pass: &mut acacia_gpu::api::RenderPass<'_>,
    gpu: &acacia_gpu::GpuDevice,
    textures: &acacia_gpu::TextureStore,
    resources: &crate::render_resources::SpriteRenderResources,
    stencil_pipelines: &SpriteStencilPipelines,
    mask_instances: &(acacia_gpu::api::Buffer, u64),
    draw: &PreparedSpriteMaskDraw,
    mask_index: usize,
    op: MaskStencilOp,
    lit: bool,
) {
    use crate::view_uniform::SpriteViewBuffer;

    let (Some(view), Some(atlas_index)) = (
        world.get_resource::<SpriteViewBuffer>(),
        world.get_resource::<SpriteAtlasIndex>(),
    ) else {
        return;
    };
    let Some(atlas_entry) = atlas_index.entries().get(draw.atlas_index as usize) else {
        return;
    };
    let Ok(atlas_view) = textures.view(atlas_entry.texture) else {
        return;
    };
    let Ok(atlas_bg) = resources.atlas_bind_group(gpu, atlas_entry.texture, draw.filter_mode, atlas_view) else {
        return;
    };
    let index_count = if let Some(sprite_id) = draw.mesh_sprite_id {
        let Some(mesh_cache) = world.get_resource::<SpritePolygonMeshCache>() else {
            return;
        };
        let Some(mesh) = mesh_cache.get(sprite_id) else {
            return;
        };
        pass.set_vertex_buffer(0, mesh.vertex_buffer.slice(..));
        pass.set_index_buffer(mesh.index_buffer.slice(..), acacia_rhi::IndexFormat::Uint16);
        mesh.index_count
    } else {
        pass.set_vertex_buffer(0, resources.quad_vertex_buffer.slice(..));
        pass.set_index_buffer(resources.quad_index_buffer.slice(..), acacia_rhi::IndexFormat::Uint16);
        6
    };
    pass.set_pipeline(stencil_pipelines.mask(op, lit));
    pass.set_vertex_buffer(1, mask_instances.0.slice(0..mask_instances.1));
    pass.set_bind_group(0, &view.bind_group, &[]);
    pass.set_bind_group(1, &atlas_bg, &[]);
    pass.draw_indexed(0..index_count, 0, (mask_index as u32)..(mask_index as u32 + 1));
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn submit_material_sprite_draw(
    world: &World,
    pass: &mut acacia_gpu::api::RenderPass<'_>,
    gpu: &acacia_gpu::GpuDevice,
    textures: &acacia_gpu::TextureStore,
    resources: &crate::render_resources::SpriteRenderResources,
    material_instances: &(acacia_gpu::api::Buffer, u64),
    draw: &PreparedMaterialSpriteDraw,
    material_index: usize,
    color_format: acacia_rhi::TextureFormat,
    sample_count: u32,
    depth_format: Option<acacia_rhi::TextureFormat>,
    stencil_format: Option<acacia_rhi::TextureFormat>,
    lit_mrt: bool,
) {
    use crate::view_uniform::SpriteViewBuffer;

    let (Some(view), Some(atlas_index), Some(material_cache)) = (
        world.get_resource::<SpriteViewBuffer>(),
        world.get_resource::<SpriteAtlasIndex>(),
        world.get_resource::<SpriteMaterialGpuCache>(),
    ) else {
        return;
    };
    let Some(atlas_entry) = atlas_index.entries().get(draw.atlas_index as usize) else {
        return;
    };
    let Ok(atlas_view) = textures.view(atlas_entry.texture) else {
        return;
    };
    let Ok(atlas_bg) = resources.atlas_bind_group(gpu, atlas_entry.texture, draw.filter_mode, atlas_view) else {
        return;
    };
    let depth_stencil = if let Some(format) = stencil_format {
        SpriteMaterialDepthStencil::Stencil {
            format,
            mask_interaction: draw.mask_interaction,
        }
    } else if let Some(format) = depth_format {
        SpriteMaterialDepthStencil::DepthTest(format)
    } else {
        SpriteMaterialDepthStencil::None
    };
    let key = SpriteMaterialPipelineKey {
        color_format,
        depth_stencil,
        sample_count,
        lit: lit_mrt,
    };
    let Some((pipelines, material_bg)) = material_cache.resolve_draw(gpu, draw.material_id, key) else {
        return;
    };
    let (vertex_buf, index_buf, index_count) = if let Some(sprite_id) = draw.mesh_sprite_id {
        let Some(mesh_cache) = world.get_resource::<SpritePolygonMeshCache>() else {
            return;
        };
        let Some(mesh) = mesh_cache.get(sprite_id) else {
            return;
        };
        (mesh.vertex_buffer.clone(), mesh.index_buffer.clone(), mesh.index_count)
    } else {
        (
            resources.quad_vertex_buffer.clone(),
            resources.quad_index_buffer.clone(),
            6,
        )
    };
    for pipeline in &pipelines {
        pass.set_pipeline(pipeline);
        pass.set_vertex_buffer(0, vertex_buf.slice(..));
        pass.set_vertex_buffer(1, material_instances.0.slice(0..material_instances.1));
        pass.set_index_buffer(index_buf.slice(..), acacia_rhi::IndexFormat::Uint16);
        pass.set_bind_group(0, &view.bind_group, &[]);
        pass.set_bind_group(1, &atlas_bg, &[]);
        pass.set_bind_group(2, &material_bg, &[]);
        pass.draw_indexed(0..index_count, 0, (material_index as u32)..(material_index as u32 + 1));
    }
}

pub(crate) struct FallbackSpriteEntry {
    pub sort_words: [u32; 4],
    pub atlas_index: u32,
    pub normal_index: u32,
    pub filter_mode: FilterMode,
    pub instance: SpriteInstance,
    pub previous: SpriteInstance,
}

/// Filter and sort persistent [`SpriteGpuTable`] records on the CPU when a
/// device lacks `TEXTURE_BINDING_ARRAY` (or exceeds bindless capacity) or lacks
/// `INDIRECT_FIRST_INSTANCE` with multiple interleaved slices.
pub(crate) fn cull_and_sort_table_records(
    records: &[crate::gpu_table::GpuSpriteRecord],
    params: &SpriteCullParams,
) -> Vec<FallbackSpriteEntry> {
    use crate::gpu_table::{
        FILTER_LINEAR_BIT, FLAG_ATLAS_READY, FLAG_IN_SORTING_GROUP, FLAG_VISIBLE, SORT_MODE_ISO, SORT_MODE_SHIFT,
        SORT_MODE_YSORT,
    };
    let viewport = acacia_core::engine::rect_between(
        Vec2::new(params.viewport_min_x, params.viewport_min_y),
        Vec2::new(params.viewport_max_x, params.viewport_max_y),
    );
    let mut entries = Vec::new();
    for rec in records {
        if rec.layer_mask == 0 || (rec.layer_mask & params.culling_mask) == 0 {
            continue;
        }
        if (rec.sort_meta & FLAG_VISIBLE) == 0 || (rec.sort_meta & FLAG_ATLAS_READY) == 0 {
            continue;
        }
        if params.cull_bounds != 0
            && !quad_bounds((rec.r0, rec.r1), Vec2::new(rec.pivot_x, rec.pivot_y)).intersects_open(viewport)
        {
            continue;
        }
        let mode = (rec.sort_meta >> SORT_MODE_SHIFT) & 3;
        let depth = match mode {
            SORT_MODE_YSORT => -rec.sort_pos_y,
            SORT_MODE_ISO => -(rec.sort_pos_x * params.iso_axis_x + rec.sort_pos_y * params.iso_axis_y),
            _ => 0.0,
        };
        let layer = SortLayer::new((rec.sort_meta & 0xFF) as u8);
        let order = SortOrder::new((((rec.sort_meta >> 8) & 0xFFFF) as i32 - 0x8000) as i16);
        let translucent = ((rec.sort_meta >> 24) & 1) != 0;
        let atlas_index = (rec.flags_atlas >> 8) & 0xFFFF;
        let sort_words = if (rec.sort_meta & FLAG_IN_SORTING_GROUP) != 0 {
            let depth_bits = sort_depth_bits(depth);
            let w0 = (u32::from(layer.index()) << 24)
                | (u32::from(acacia_render::sort_key::bias_order(order)) << 8)
                | (depth_bits >> 24);
            let w1 = ((depth_bits & 0x00FF_FFFF) << 8) | SORTING_GROUP_W1_TAG;
            [w0, w1, rec.entity_gen, rec.entity_index]
        } else {
            let sort_key = acacia_render::sort_key::encode(layer, translucent, order, depth, atlas_index, 0);
            [
                ((sort_key >> 64) & 0xFFFF_FFFF) as u32,
                ((sort_key >> 32) & 0xFFFF_FFFF) as u32,
                ((((sort_key >> 15) & 0x1_FFFF) as u32) << 15) | rec.entity_gen.min(0x7FFF),
                rec.entity_index,
            ]
        };

        let unpack_u16x2 = |v: u32| [v as u16, (v >> 16) as u16];
        let unpack_u8x4 = |v: u32| [v as u8, (v >> 8) as u8, (v >> 16) as u8, (v >> 24) as u8];
        let uv_lo = unpack_u16x2(rec.region_uv_lo);
        let uv_hi = unpack_u16x2(rec.region_uv_hi);
        let instance = SpriteInstance {
            affine2_row0: rec.r0,
            affine2_row1: rec.r1,
            region_uv: [uv_lo[0], uv_lo[1], uv_hi[0], uv_hi[1]],
            pivot: unpack_u16x2(rec.pivot_packed),
            color: unpack_u8x4(rec.color_packed),
            flags_atlas: rec.flags_atlas,
            fill: unpack_u8x4(rec.fill_packed),
        };
        let previous = SpriteInstance {
            affine2_row0: rec.prev_r0,
            affine2_row1: rec.prev_r1,
            region_uv: [0; 4],
            pivot: unpack_u16x2(rec.prev_pivot_packed),
            color: [0; 4],
            flags_atlas: 0,
            fill: [0; 4],
        };
        let filter_mode = if (rec.sort_meta & (1 << FILTER_LINEAR_BIT)) != 0 {
            FilterMode::Linear
        } else {
            FilterMode::Nearest
        };
        entries.push(FallbackSpriteEntry {
            sort_words,
            atlas_index,
            normal_index: rec.normal_index,
            filter_mode,
            instance,
            previous,
        });
    }
    entries.sort_unstable_by_key(|e| e.sort_words);
    entries
}

pub(crate) fn fallback_entry_matches_batch(
    entry: &FallbackSpriteEntry,
    atlas_index: u32,
    normal_index: u32,
    filter_mode: FilterMode,
    lit: bool,
) -> bool {
    entry.atlas_index == atlas_index && entry.filter_mode == filter_mode && (!lit || entry.normal_index == normal_index)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn submit_table_fallback(
    world: &World,
    pass: &mut acacia_gpu::api::RenderPass<'_>,
    gpu: &acacia_gpu::GpuDevice,
    textures: &acacia_gpu::TextureStore,
    resources: &crate::render_resources::SpriteRenderResources,
    pipelines: &crate::render_resources::SpritePipelines,
    view: &PreparedGpuView,
    non_sprite_draws: &[NonSpriteDraw],
    lit: bool,
    mut submit_non_sprite: impl FnMut(&mut acacia_gpu::api::RenderPass<'_>, NonSpriteDraw),
) {
    use crate::view_uniform::SpriteViewBuffer;

    let (Some(table), Some(atlas_index), Some(sprite_view)) = (
        world.get_resource::<SpriteGpuTable>(),
        world.get_resource::<SpriteAtlasIndex>(),
        world.get_resource::<SpriteViewBuffer>(),
    ) else {
        for &draw in non_sprite_draws {
            submit_non_sprite(pass, draw);
        }
        return;
    };
    let entries = cull_and_sort_table_records(table.records(), &view.params);
    if entries.is_empty() {
        for &draw in non_sprite_draws {
            submit_non_sprite(pass, draw);
        }
        return;
    }
    let instances: Vec<SpriteInstance> = entries.iter().map(|e| e.instance).collect();
    let Ok(vertex_buffer) = gpu.create_buffer_init(&acacia_gpu::api::BufferInitDescriptor {
        label: Some("acacia.render2d.fallback_instances"),
        contents: bytemuck::cast_slice(&instances),
        usage: acacia_rhi::BufferUsages::VERTEX,
    }) else {
        return;
    };
    #[cfg(feature = "lighting-2d")]
    let normal_index = world.get_resource::<SpriteNormalIndex>();

    let draw_sprite_range = |pass: &mut acacia_gpu::api::RenderPass<'_>, start: usize, end: usize| {
        let mut i = start;
        while i < end {
            let atlas_slot = entries[i].atlas_index;
            let normal_slot = entries[i].normal_index;
            let filter_mode = entries[i].filter_mode;
            let mut j = i + 1;
            while j < end && fallback_entry_matches_batch(&entries[j], atlas_slot, normal_slot, filter_mode, lit) {
                j += 1;
            }
            if let Some(atlas_entry) = atlas_index.entries().get(atlas_slot as usize)
                && let Ok(atlas_view) = textures.view(atlas_entry.texture)
                && let Ok(atlas_bg) = resources.atlas_bind_group(gpu, atlas_entry.texture, filter_mode, atlas_view)
            {
                pass.set_pipeline(pipelines.sprite(atlas_entry.alpha_mode, lit));
                pass.set_vertex_buffer(0, resources.quad_vertex_buffer.slice(..));
                pass.set_vertex_buffer(1, vertex_buffer.slice(..));
                pass.set_index_buffer(resources.quad_index_buffer.slice(..), acacia_rhi::IndexFormat::Uint16);
                pass.set_bind_group(0, &sprite_view.bind_group, &[]);
                pass.set_bind_group(1, &atlas_bg, &[]);
                #[cfg(feature = "lighting-2d")]
                let normal_ok = if lit {
                    let normal_handle = normal_index
                        .as_ref()
                        .and_then(|idx| idx.textures().get(normal_slot as usize).copied())
                        .filter(|&tex| tex != GpuTextureId::PLACEHOLDER)
                        .unwrap_or(resources.default_normal_texture);
                    if let Ok(normal_view) = textures.view(normal_handle)
                        && let Ok(normal_bg) = resources.normal_bind_group(gpu, normal_handle, filter_mode, normal_view)
                    {
                        pass.set_bind_group(2, &normal_bg, &[]);
                        true
                    } else {
                        false
                    }
                } else {
                    true
                };
                #[cfg(not(feature = "lighting-2d"))]
                let normal_ok = true;
                if normal_ok {
                    pass.draw_indexed(0..6, 0, (i as u32)..(j as u32));
                }
            }
            i = j;
        }
    };

    let mut sprite_cursor = 0usize;
    for &draw in non_sprite_draws {
        let mut next = sprite_cursor;
        // Contributors with equal boundary_key draw before sprites (`<`, not `<=`).
        while next < entries.len() && entries[next].sort_words < draw.boundary_key {
            next += 1;
        }
        if next > sprite_cursor {
            draw_sprite_range(pass, sprite_cursor, next);
            sprite_cursor = next;
        }
        submit_non_sprite(pass, draw);
    }
    if sprite_cursor < entries.len() {
        draw_sprite_range(pass, sprite_cursor, entries.len());
    }
}
