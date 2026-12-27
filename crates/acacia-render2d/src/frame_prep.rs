//! `PreRender`-phase systems and resources that maintain the persistent GPU
//! sprite table (`SpriteGpuTable`) and atlas/normal indices consumed by the
//! GPU cull, sort and indirect draw passes.

use std::collections::HashMap;

use acacia_core::{AssetId, FilterMode, Resource};
use acacia_ecs::world::World;
use acacia_gpu::{GpuDevice, GpuTextureId};
use acacia_loader::AssetServer;
use acacia_shader::ShaderVariantCache;

use crate::atlas_index::{SpriteAtlasIndex, SpriteNormalIndex};
use crate::camera_selection::{Render2DView, active_render_camera_2d};
use crate::gpu_cull::SpriteGpuCullerResource;
use crate::gpu_table::SpriteGpuTable;
use crate::polygon_mesh::SpritePolygonMeshCache;
use crate::render_feature::CollectedSprite;
use crate::render_resources::SpriteRenderResources;
use crate::sprite_asset::SpriteAlphaEncoding;
use crate::sprite_material::SpriteMaterialGpuCache;

/// `AssetId(Texture) → GpuTextureId` map for sprite normal-map images that
/// already have a GPU texture allocated.
///
/// Populated by `upload_sprite_atlas_textures_system` as it walks rendered
/// sprites, and directly by tests/tooling that drive the lit pass without a
/// real importer. Absent entries fall back to the 1×1 neutral default normal
/// stored on `SpriteRenderResources`.
#[derive(Default, Debug, Clone)]
pub struct SpriteNormalMapBindings {
    /// Asset-id-keyed map; the asset id is read from the sprite's
    /// `normal_map: Handle<Texture>` handle.
    pub map: HashMap<AssetId, GpuTextureId>,
}

impl Resource for SpriteNormalMapBindings {}

impl SpriteNormalMapBindings {
    pub fn new() -> Self {
        Self { map: HashMap::new() }
    }

    pub fn insert(&mut self, image_id: AssetId, texture: GpuTextureId) {
        self.map.insert(image_id, texture);
    }

    pub fn get(&self, image_id: AssetId) -> Option<GpuTextureId> {
        self.map.get(&image_id).copied()
    }
}

/// GPU vertex buffer holding this frame's sorted `SpriteInstance` data written
/// by the GPU cull/pack pass. Grown on demand; never shrunk.
pub struct SpriteInstanceBuffer {
    /// `acacia_gpu::api::Buffer` holding sorted `SpriteInstance` records.
    /// `None` until first frame with any sprites.
    buffer: Option<acacia_gpu::api::Buffer>,
    /// Capacity in **`SpriteInstance` records**, not bytes.
    capacity: usize,
    /// Live sprites matching the active view's layer mask this frame.
    written: usize,
}

impl Resource for SpriteInstanceBuffer {}

impl Default for SpriteInstanceBuffer {
    fn default() -> Self {
        Self::new()
    }
}

impl SpriteInstanceBuffer {
    pub fn new() -> Self {
        Self {
            buffer: None,
            capacity: 0,
            written: 0,
        }
    }

    /// Construct an instance buffer wrapping a pre-uploaded `acacia_gpu::api::Buffer`.
    pub fn from_buffer(buffer: acacia_gpu::api::Buffer, capacity: usize, written: usize) -> Self {
        Self {
            buffer: Some(buffer),
            capacity,
            written,
        }
    }

    /// The underlying GPU buffer, or `None` if no sprite has ever been
    /// prepared.
    pub fn buffer(&self) -> Option<&acacia_gpu::api::Buffer> {
        self.buffer.as_ref()
    }

    /// Capacity in `SpriteInstance` records.
    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// Live sprite count prepared for the view.
    pub fn written(&self) -> usize {
        self.written
    }

    pub fn next_capacity(current: usize, required: usize) -> usize {
        acacia_gpu::grow_capacity_pow2(current, required, 64)
    }
}

/// Per-frame sprite preparation summary and atlas metadata, written by
/// `prepare_sprite_frame_system` and read by editor stats and render outputs.
#[derive(Default)]
pub struct SpritePreparedFrame {
    /// Unused by the GPU-driven render path (kept empty); CPU inspection uses
    /// [`crate::collect_sprites`].
    pub sprites: Vec<CollectedSprite>,
    /// Atlases referenced by live visible sprites in the last prepared view,
    /// in ascending UUID order.
    pub atlases: Vec<PreparedAtlas>,
    /// The sprites prepared for every output rendered this frame, each output
    /// counted once.
    pub frame_sprites: usize,
}

impl Resource for SpritePreparedFrame {}

pub struct PreparedAtlas {
    pub asset_id: AssetId,
    pub texture: GpuTextureId,
    pub alpha_mode: SpriteAlphaEncoding,
    pub filter_mode: FilterMode,
}

/// The view and capture flag the sprites in `SpritePreparedFrame` were last
/// prepared for.
#[derive(Default)]
pub(crate) struct PreparedRender2DView(pub(crate) Option<(Render2DView, bool)>);

impl Resource for PreparedRender2DView {}

/// `PreRender` exclusive system: incrementally sync changed sprites into the
/// persistent [`SpriteGpuTable`] and upload dirty slot ranges to the GPU.
///
/// No-ops when `GpuDevice` or `SpriteRenderResources` is missing (headless
/// builds, or before lazy init in PreRender runs).
pub fn prepare_sprite_frame_system(world: &mut World) {
    if let Some(mut frame) = world.get_resource_mut::<SpritePreparedFrame>() {
        frame.frame_sprites = 0;
    }
    let view = active_render_camera_2d(world).map(Render2DView::Camera2D);
    if let Some(Render2DView::Camera2D(camera)) = view {
        crate::parallax::prepare_parallax_for_camera_2d(world, &camera);
    } else {
        crate::parallax::remove_stale_parallax_state(world);
    }
    prepare_sprite_frame(world, view.as_ref(), true);
}

pub(crate) fn view_culling_mask(view: Option<&Render2DView>) -> u32 {
    match view {
        Some(Render2DView::Camera2D(camera)) => camera.camera.culling_mask,
        Some(Render2DView::World3D { culling_mask, .. }) => *culling_mask,
        None => 0,
    }
}

/// Incrementally synchronize the persistent GPU sprite table and prepare view
/// metadata for `view`.
pub(crate) fn prepare_sprite_frame(world: &mut World, view: Option<&Render2DView>, advance_motion_history: bool) {
    let Some(gpu) = world.get_resource::<GpuDevice>().map(|gpu| gpu.clone()) else {
        return;
    };
    if world.get_resource::<SpriteRenderResources>().is_none() {
        return;
    }
    let capture = crate::camera2d::pixel_perfect::output_is_capture(world);
    world.insert_resource(PreparedRender2DView(view.copied().map(|v| (v, capture))));

    let mut atlas_index = world.remove_resource::<SpriteAtlasIndex>().unwrap_or_default();
    let mut normal_index = world.remove_resource::<SpriteNormalIndex>().unwrap_or_default();
    let mut table = world.remove_resource::<SpriteGpuTable>().unwrap_or_default();
    let mut polygon_cache = world.remove_resource::<SpritePolygonMeshCache>().unwrap_or_default();

    table.sync_cpu(world, &mut atlas_index, &mut normal_index, advance_motion_history);
    if let Err(error) = table.upload(&gpu) {
        tracing::warn!(%error, "failed to upload persistent sprite GPU table");
    }
    if let Err(error) = polygon_cache.sync_gpu(&gpu, world, &table) {
        tracing::warn!(%error, "failed to synchronize polygon sprite GPU mesh cache");
    }

    let culling_mask = view_culling_mask(view);
    let visible_in_mask = table.live_count_for_mask(culling_mask);
    let high_water = table.high_water();

    if world.get_resource::<SpriteGpuCullerResource>().is_none() {
        world.insert_resource(SpriteGpuCullerResource::new());
    }
    if world.get_resource::<SpriteInstanceBuffer>().is_none() {
        world.insert_resource(SpriteInstanceBuffer::new());
    }
    if world.get_resource::<SpritePreparedFrame>().is_none() {
        world.insert_resource(SpritePreparedFrame::default());
    }
    if world.get_resource::<SpriteMaterialGpuCache>().is_none() {
        world.insert_resource(SpriteMaterialGpuCache::default());
    }

    {
        let material_cache = world.resource::<SpriteMaterialGpuCache>();
        if table.has_material_records() || !material_cache.is_empty() {
            let resources = world.resource::<SpriteRenderResources>();
            let assets = world.get_resource::<AssetServer>();
            let shaders = world.get_resource::<ShaderVariantCache>();
            let active_materials = table.collect_material_handles();
            material_cache.prepare(
                &gpu,
                &resources,
                assets.as_deref(),
                shaders.as_deref(),
                &active_materials,
            );
        }
    }

    let sorted_buffer = if high_water > 0 {
        let resources = world.resource::<SpriteRenderResources>();
        let culler = world.resource::<SpriteGpuCullerResource>();
        let mut guard = culler.lock();
        match guard.ensure_sorted_instances_buffer(&gpu, &resources, high_water) {
            Ok(pair) => Some(pair),
            Err(error) => {
                tracing::warn!(%error, "failed to allocate GPU sprite cull buffers");
                None
            }
        }
    } else {
        None
    };

    if let Some(mut buf) = world.get_resource_mut::<SpriteInstanceBuffer>() {
        if let Some((buffer, capacity)) = sorted_buffer {
            buf.buffer = Some(buffer);
            buf.capacity = capacity;
        }
        buf.written = visible_in_mask;
    }
    if let Some(mut frame) = world.get_resource_mut::<SpritePreparedFrame>() {
        frame.sprites.clear();
        table.write_prepared_atlases_for_mask(&atlas_index, culling_mask, &mut frame.atlases);
    }

    world.insert_resource(polygon_cache);
    world.insert_resource(table);
    world.insert_resource(normal_index);
    world.insert_resource(atlas_index);
}

/// Helper to register the prepare system and persistent GPU resources.
pub(crate) fn register_frame_prep_system(app: &mut acacia_app::App) {
    if app.world.get_resource::<SpriteAtlasIndex>().is_none() {
        app.add_resource(SpriteAtlasIndex::new());
    }
    if app.world.get_resource::<SpriteNormalIndex>().is_none() {
        app.add_resource(SpriteNormalIndex::new());
    }
    if app.world.get_resource::<SpriteGpuTable>().is_none() {
        app.add_resource(SpriteGpuTable::new());
    }
    if app.world.get_resource::<SpritePolygonMeshCache>().is_none() {
        app.add_resource(SpritePolygonMeshCache::new());
    }
    if app.world.get_resource::<SpriteGpuCullerResource>().is_none() {
        app.add_resource(SpriteGpuCullerResource::new());
    }
    if app.world.get_resource::<SpriteMaterialGpuCache>().is_none() {
        app.add_resource(SpriteMaterialGpuCache::default());
    }
    app.add_exclusive_system(acacia_ecs::Phase::PreRender, prepare_sprite_frame_system);
}

fn build_prepared_atlases(sprites: &[CollectedSprite], atlas_list: &[AssetId]) -> Vec<PreparedAtlas> {
    let mut metadata: HashMap<AssetId, (GpuTextureId, SpriteAlphaEncoding, FilterMode)> = HashMap::new();
    for sprite in sprites {
        metadata.entry(sprite.atlas_asset).or_insert((
            sprite.atlas_texture.unwrap_or(GpuTextureId::PLACEHOLDER),
            sprite.atlas_alpha_mode,
            sprite.atlas_filter_mode,
        ));
    }
    atlas_list
        .iter()
        .map(|id| {
            let entry = metadata.get(id).copied();
            PreparedAtlas {
                asset_id: *id,
                texture: entry.map_or(GpuTextureId::PLACEHOLDER, |(tex, _, _)| tex),
                alpha_mode: entry.map_or(SpriteAlphaEncoding::Premultiplied, |(_, mode, _)| mode),
                filter_mode: entry.map_or(FilterMode::Nearest, |(_, _, filter)| filter),
            }
        })
        .collect()
}

/// Test-facing thin wrapper around the private `build_prepared_atlases`.
/// Exposed so integration tests can exercise the resolver in isolation
/// from the full frame-prep flow (which needs a real `GpuDevice`).
///
/// Not part of the public render API — callers in production code use
/// `prepare_sprite_frame_system` instead.
pub fn build_prepared_atlases_for_test(sprites: &[CollectedSprite], atlas_list: &[AssetId]) -> Vec<PreparedAtlas> {
    build_prepared_atlases(sprites, atlas_list)
}

#[cfg(test)]
#[path = "tests/frame_prep/mod.rs"]
mod tests;
