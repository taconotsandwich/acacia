use super::*;

/// The render layers a terrain carries: the entity's, or the default layer.
pub(super) fn terrain_layer_mask(world: &World, entity: Entity) -> u32 {
    world
        .get_component::<acacia_ecs::RenderLayers>(entity)
        .map_or(acacia_ecs::RenderLayers::DEFAULT, |layers| *layers)
        .0
}

/// Construct the per-terrain `TerrainFrameUniform` from the runtime
/// inputs. Pulled out of the draw loop so the resource → uniform
/// mapping is testable without a GPU adapter: the production path
/// passes the world-resolved values; tests pass synthetic settings
/// and assert the bit-flag mapping (`bool` → `0`/`1`).
///
/// The toggle fields (`enable_triplanar`, `triplanar_threshold`,
/// `triplanar_sharpness`, `debug_lod_overlay`) come from
/// [`TerrainRenderSettings`]; everything else (origin, height range,
/// hole-mask layout, `use_precomputed_normals`) is derived from the
/// terrain itself. `pre_exposure` is the drawing camera's and
/// `layer_mask` is the terrain entity's `RenderLayers` bitmask.
pub(super) fn build_frame_uniform(
    terrain: &Terrain3D,
    terrain_data: &TerrainData,
    storage: &TerrainGpuStorage,
    render_settings: TerrainRenderSettings,
    pre_exposure: f32,
    layer_mask: u32,
) -> TerrainFrameUniform {
    TerrainFrameUniform {
        origin: terrain.world_origin_xz.to_array(),
        tile_world_size: terrain.tile_world_size,
        base_resolution: rendered_base_resolution(terrain.clipmap_base_resolution) as f32,
        height_min: terrain_data.height_range.0,
        height_max: terrain_data.height_range.1,
        num_layers: terrain_data.layers.len().min(16) as u32,
        heightmap_format: match terrain_data.heightmap_format {
            acacia_core::HeightmapFormat::R16Unorm => 0,
            acacia_core::HeightmapFormat::R32Float => 1,
        },
        grid_size: terrain.grid_size.to_array(),
        hole_mask_words_per_slot: storage.hole_mask_words_per_slot(),
        enable_triplanar: u32::from(render_settings.enable_triplanar),
        triplanar_threshold: render_settings.triplanar_threshold,
        triplanar_sharpness: render_settings.triplanar_sharpness,
        // Inline LOD-color overlay: `TERRAIN_DEBUG_LOD`.
        // Distinct from `TerrainDebugSettings::lod_overlay`, which
        // gates the dedicated replacement-mode debug pipeline. This
        // flag mixes the LOD tint into the GBuffer fragment output
        // without replacing the underlying shading.
        debug_lod_overlay: u32::from(render_settings.debug_lod_overlay),
        // Default: 10% of the ring's edge length is the
        // blend band where the vertex shader morphs this ring's
        // height samples into the next-coarser ring's sample
        // resolution. The outermost ring (flagged in
        // `RingUniform.is_outermost`) skips the blend.
        lod_transition_width: 0.1,
        // `TERRAIN_PRECOMPUTED_NORMALS`. Auto-on
        // once the upload system has populated a resident slot with
        // its required baked normal map. Baked tiles all carry the
        // normal-map payload, and a slot whose upload fails is withheld
        // from rendering. The marker keeps startup frames on the
        // central-difference path before the first tile is resident.
        use_precomputed_normals: u32::from(storage.has_any_normal_map()),
        pre_exposure,
        layer_mask,
        _frame_pad_2: 0,
    }
}

/// Round `size` up to the nearest multiple of `alignment`.
///
/// wgpu requires that the dynamic offset passed to
/// `set_bind_group` be a multiple of the device's
/// `min_uniform_buffer_offset_alignment` (commonly 256 on desktop,
/// 16 on some integrated profiles). Padding each `RingUniform` slot
/// to that alignment lets a single underlying buffer hold every
/// ring's data with `ring_index * ring_aligned` as the offset.
pub(super) fn align_dynamic_offset(size: u32, alignment: u32) -> u32 {
    if alignment <= 1 {
        return size;
    }
    size.div_ceil(alignment) * alignment
}

pub(super) fn camera_xz(world: &World) -> Vec2 {
    let pos = active_camera_world_position(world);
    Vec2::new(pos.x, pos.z)
}
