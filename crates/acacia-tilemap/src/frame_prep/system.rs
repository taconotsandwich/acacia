use crate::engine::tilemap2d::Tilemap2DHandles;
use acacia_app::{SortLayer, SortOrder, Time};
use acacia_core::RectInt;

use super::animation::TileAnimations;
use super::*;
use crate::camera_viewport::camera_viewport;
use acacia_ecs::{Active, RenderLayers, With};
use acacia_render2d::{RenderCamera2D, active_render_camera_2d};

/// Per-frame collected output: every visible tilemap layer ready to draw,
/// sorted ascending by `sort_key` so the consuming render feature can walk
/// the slice in painter's order without re-sorting. Stored as a `Resource`
/// in the World; rebuilt every frame by [`prepare_tilemap_frame_system`].
#[derive(Debug, Clone, Default)]
pub struct TilemapPreparedFrame {
    pub tilemaps: Vec<CollectedTilemap>,
}

impl Resource for TilemapPreparedFrame {}

impl TilemapPreparedFrame {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.tilemaps.clear();
    }

    pub fn is_empty(&self) -> bool {
        self.tilemaps.is_empty()
    }

    pub fn len(&self) -> usize {
        self.tilemaps.len()
    }
}

#[derive(Debug, Default)]
pub struct TilemapFramePrepCache {
    pub(super) tile_uvs: HashMap<TilemapLookupTableKey, Arc<[[f32; 4]]>>,
    pub(super) tile_geom: HashMap<TilemapGeometryTableKey, Arc<[[f32; 4]]>>,
    pub(super) tile_overhang: HashMap<TilemapGeometryTableKey, Vec2>,
    prepared: HashMap<TilemapPreparedCacheKey, CollectedTilemap>,
    tile_animations: TileAnimations,
}

impl Resource for TilemapFramePrepCache {}

impl TilemapFramePrepCache {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.tile_uvs.clear();
        self.tile_geom.clear();
        self.tile_overhang.clear();
        self.prepared.clear();
        self.tile_animations.clear();
    }

    pub(super) fn tile_uvs(
        &mut self,
        key: TilemapLookupTableKey,
        tileset: &Tileset2D,
        atlas: &TextureAtlas,
    ) -> Arc<[[f32; 4]]> {
        self.tile_uvs
            .entry(key)
            .or_insert_with(|| build_tile_uv_table(tileset, atlas).into())
            .clone()
    }

    pub(super) fn tile_geom(
        &mut self,
        key: TilemapGeometryTableKey,
        tileset: &Tileset2D,
        tile_world_size: Vec2,
    ) -> Arc<[[f32; 4]]> {
        self.tile_geom
            .entry(key)
            .or_insert_with(|| build_tile_geom_table(tileset, tile_world_size).into())
            .clone()
    }

    pub(super) fn tile_overhang(
        &mut self,
        key: TilemapGeometryTableKey,
        tile_geom: &[[f32; 4]],
        tile_world_size: Vec2,
    ) -> Vec2 {
        *self
            .tile_overhang
            .entry(key)
            .or_insert_with(|| max_tile_overhang(tile_geom, tile_world_size))
    }
}

/// Identity of a prepared tilemap. Its table keys are the tileset's
/// unanimated ones (`animation_step` 0), so a tile animation frame change
/// swaps lookup tables on the cached entry. The visible range is not part of
/// it: a camera move only re-points the cached entry's range.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct TilemapPreparedCacheKey {
    entity: acacia_core::Entity,
    tilemap_revision: u64,
    cell_bounds: RectInt,
    projection_kind: u32,
    world_origin: [u32; 2],
    sort_layer: SortLayer,
    sort_order: SortOrder,
    atlas_index: u32,
    atlas_asset: AssetId,
    atlas_texture: Option<GpuTextureId>,
    atlas_filter_mode: FilterMode,
    normal_texture: Option<GpuTextureId>,
    sort_mode: TilemapSortMode,
    tile_uvs: TilemapLookupTableKey,
    tile_geom: TilemapGeometryTableKey,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn tilemap_prepared_cache_key(
    entity: acacia_core::Entity,
    tilemap: &Tilemap2D,
    world_origin: Vec2,
    atlas_index: u32,
    atlas_asset: AssetId,
    atlas_texture: Option<GpuTextureId>,
    atlas_filter_mode: FilterMode,
    normal_texture: Option<GpuTextureId>,
    sort_mode: TilemapSortMode,
    tile_uvs: TilemapLookupTableKey,
    tile_geom: TilemapGeometryTableKey,
) -> TilemapPreparedCacheKey {
    TilemapPreparedCacheKey {
        entity,
        tilemap_revision: tilemap.content_revision(),
        cell_bounds: tilemap.cell_bounds(),
        projection_kind: tilemap.projection() as u32,
        world_origin: [world_origin.x.to_bits(), world_origin.y.to_bits()],
        sort_layer: tilemap.sort_layer(),
        sort_order: tilemap.sort_order(),
        atlas_index,
        atlas_asset,
        atlas_texture,
        atlas_filter_mode,
        normal_texture,
        sort_mode,
        tile_uvs,
        tile_geom,
    }
}

pub(super) fn tilemap_lookup_table_key(
    tileset_asset: AssetId,
    tileset: &Tileset2D,
    atlas: &TextureAtlas,
) -> TilemapLookupTableKey {
    TilemapLookupTableKey {
        tileset: tileset_asset,
        atlas: tileset.atlas.id(),
        atlas_size_px: [
            (atlas.width().max(1) as f32).to_bits(),
            (atlas.height().max(1) as f32).to_bits(),
        ],
        tile_count: tileset.tiles.len() as u32,
        animation_step: 0,
    }
}

pub(super) fn tilemap_geometry_table_key(
    tileset_asset: AssetId,
    tileset: &Tileset2D,
    tile_world_size: Vec2,
) -> TilemapGeometryTableKey {
    TilemapGeometryTableKey {
        tileset: tileset_asset,
        tile_world_size: [tile_world_size.x.to_bits(), tile_world_size.y.to_bits()],
        tile_count: tileset.tiles.len() as u32,
        animation_step: 0,
    }
}

#[derive(Debug, Default)]
pub struct TilemapFramePrepScratch {
    candidates: Vec<(acacia_core::Entity, Vec2)>,
    atlas_ids: Vec<AssetId>,
    prepared: Vec<CollectedTilemap>,
    live_prepared_keys: HashSet<TilemapPreparedCacheKey>,
}

impl Resource for TilemapFramePrepScratch {}

impl TilemapFramePrepScratch {
    pub fn new() -> Self {
        Self::default()
    }
}

/// `PreRender` system. Walks every entity with `Tilemap2D + WorldTransform2D`,
/// resolves the referenced `Tileset2D` + `TextureAtlas` through their loaded
/// handles, computes the per-tilemap visible range and draw uniform,
/// assigns a per-frame dense atlas index, and stores a sorted list of
/// [`CollectedTilemap`]s in the [`TilemapPreparedFrame`] resource for the
/// render feature to consume.
///
/// Entities are skipped when:
/// - The active `Camera2D` is missing.
/// - The tileset asset isn't loaded yet (placeholder handle / pending load).
/// - The atlas asset isn't loaded yet.
/// - The tilemap is degenerate (`size = (0, 0)`) or doesn't intersect the
///   viewport.
///
/// The atlas-index assignment matches `acacia-render2d::collect_sprites`:
/// atlases are sorted by their stable `AssetId` so identical scenes produce
/// identical sort keys across runs.
///
/// Animated tiles draw their current frame's tile on the shared `Time` clock
/// (see [`TileDef2D::animation`](crate::tileset::TileDef2D::animation)); a frame
/// change swaps only the per-tile UV and geometry tables.
pub fn prepare_tilemap_frame_system(world: &mut World) {
    let camera = active_render_camera_2d(world);
    prepare_tilemap_frame(world, camera.as_ref());
}

/// Prepare the tilemaps `camera` draws, or none without a camera.
pub(crate) fn prepare_tilemap_frame(world: &mut World, camera: Option<&RenderCamera2D>) {
    let tilemap_tid = TypedComponentTypeId::<Tilemap2D>::of();

    let Some(camera) = camera else {
        if let Some(mut frame) = world.get_resource_mut::<TilemapPreparedFrame>() {
            frame.clear();
        }
        return;
    };
    let viewport = camera_viewport(world, camera);
    let culling_mask = camera.camera.culling_mask().value();
    let ppu = world
        .get_resource::<PixelsPerUnit>()
        .map(|ppu| *ppu)
        .unwrap_or_default()
        .value();
    let clock_secs = world.get_resource::<Time>().map_or(0.0, |time| time.elapsed_time());

    // Collect every (entity, world_origin) candidate first, so we can release
    // archetype borrows before we look up assets and mutate the prepared
    // frame.
    let mut scratch = world.remove_resource::<TilemapFramePrepScratch>().unwrap_or_default();
    scratch.candidates.clear();
    scratch.atlas_ids.clear();
    scratch.prepared.clear();
    scratch.live_prepared_keys.clear();

    world.query_each::<(acacia_core::Entity, &WorldTransform2D, Option<&RenderLayers>), Active, With<Tilemap2D>>(
        |(entity, transform, layers)| {
            // A tilemap without `RenderLayers` sits on the default layer.
            if layers.copied().unwrap_or_default().intersects(culling_mask) {
                scratch.candidates.push((entity, transform.position().to_glam()));
            }
        },
    );
    // Tileset2D asset references the atlas through `Handle<TextureAtlas>` fields
    // populated by `Tileset2DLoader` using `Handle::<TextureAtlas>::new(id)` —
    // these are *independent* HandleInner objects, not the server's tracked
    // handles. To observe atlas load completion we resolve through the
    // server's canonical handle table (mirrors
    // `acacia_render2d::atlas_upload::upload_sprite_atlas_textures_system`).

    // First pass: gather distinct loaded atlases by AssetId so we can assign
    // a deterministic per-frame index. Sort the resulting list by AssetId for
    // stability across runs. Prefer the baked handle on the tileset (test
    // fixtures hand-populate it via `set_loaded`); fall back to the server's
    // canonical handle table for runtime-loaded atlases whose bake-time
    // handle was created bare by `Tileset2DLoader`.
    for (entity, _) in &scratch.candidates {
        if let Some(atlas_id) = (|| {
            let tilemap = world.get_component_with_id(*entity, tilemap_tid)?;
            let server = world.get_resource::<AssetServer>();
            let tileset_handle = AssetServer::canonical_handle(server.as_deref(), tilemap.tileset_handle());
            let tileset = tileset_handle.get()?;
            let atlas_id = tileset.atlas.id();
            if atlas_id == AssetId::NIL {
                return None;
            }
            if tileset.atlas.get().is_some() {
                return Some(atlas_id);
            }
            let server = world.get_resource::<AssetServer>()?;
            let canonical = server
                .get_handle::<TextureAtlas>(atlas_id)
                .unwrap_or_else(|| server.load::<TextureAtlas>(atlas_id));
            canonical.get().map(|_| atlas_id)
        })() {
            scratch.atlas_ids.push(atlas_id);
        }
    }
    scratch.atlas_ids.sort_by_key(|id| id.value());
    scratch.atlas_ids.dedup();

    let mut prep_cache = world.remove_resource::<TilemapFramePrepCache>().unwrap_or_default();
    scratch.prepared.reserve(scratch.candidates.len());
    scratch.live_prepared_keys.reserve(scratch.candidates.len());
    let mut candidates = std::mem::take(&mut scratch.candidates);
    for (entity, world_origin) in candidates.drain(..) {
        let Some(tilemap) = world.get_component_with_id(entity, tilemap_tid) else {
            continue;
        };
        let tileset_asset = tilemap.tileset().id();
        let server = world.get_resource::<AssetServer>();
        let tileset_handle = AssetServer::canonical_handle(server.as_deref(), tilemap.tileset_handle());
        let Some(tileset) = tileset_handle.get() else {
            continue;
        };
        let atlas_id = tileset.atlas.id();
        // Prefer the baked handle (test fixtures use `set_loaded` directly).
        // Fall back to the server's canonical handle table for runtime-loaded
        // atlases — `Tileset2DLoader::add_dependency` makes the server load the
        // atlas, but the handle baked into the Tileset2D asset stays bare and
        // never observes the load completion.
        let atlas_handle = if tileset.atlas.get().is_some() {
            tileset.atlas.clone()
        } else {
            match world.get_resource::<AssetServer>() {
                Some(server) if atlas_id != AssetId::NIL => server
                    .get_handle::<TextureAtlas>(atlas_id)
                    .unwrap_or_else(|| server.load::<TextureAtlas>(atlas_id)),
                _ => tileset.atlas.clone(),
            }
        };
        let Some(atlas) = atlas_handle.get() else {
            continue;
        };
        let atlas_index = match scratch.atlas_ids.iter().position(|id| *id == atlas_id) {
            Some(i) => i as u32,
            None => continue,
        };
        let layout = render_layout(&tilemap, &tileset, ppu);
        let tile_world_size = layout.size();
        let tile_geom_key = tilemap_geometry_table_key(tileset_asset, &tileset, tile_world_size);
        let tile_uvs_key = tilemap_lookup_table_key(tileset_asset, &tileset, &atlas);
        let tile_geom = prep_cache.tile_geom(tile_geom_key, &tileset, tile_world_size);
        let tile_uvs = prep_cache.tile_uvs(tile_uvs_key, &tileset, &atlas);
        let overhang = prep_cache.tile_overhang(tile_geom_key, tile_geom.as_ref(), tile_world_size);
        let range = tilemap_visible_range_with_overhang(&tilemap, world_origin, &layout, viewport, overhang);
        if range.is_empty() {
            continue;
        }
        let atlas_texture = acacia_render2d::engine::atlas_gpu_texture(&atlas).or_else(|| {
            world
                .get_resource::<SpriteAtlasTextures>()
                .and_then(|cache| cache.get(atlas_id))
        });
        let atlas_filter_mode = atlas.filter_mode();
        let normal_texture = tileset.normal_atlas_id.and_then(|normal_id| {
            world
                .get_resource::<SpriteNormalMapBindings>()
                .and_then(|bindings| bindings.get(normal_id))
        });
        let sort_mode = TilemapSortMode::from_world(world, entity);
        let prepared_key = tilemap_prepared_cache_key(
            entity,
            &tilemap,
            world_origin,
            atlas_index,
            tileset.atlas.id(),
            atlas_texture,
            atlas_filter_mode,
            normal_texture,
            sort_mode,
            tile_uvs_key,
            tile_geom_key,
        );
        // Cached entries keep the unanimated tables and empty draw slices;
        // animation swaps lookup tables and depth sorting builds slices for
        // the active range on the per-frame copy below.
        let mut collected = if let Some(cached) = prep_cache.prepared.get(&prepared_key) {
            let mut collected = cached.clone();
            collected.set_range(range);
            collected
        } else {
            let Some(mut collected) = prepare_tilemap_with_prepared_tables(
                TilemapPreparation {
                    entity,
                    tilemap: &tilemap,
                    tileset: &tileset,
                    atlas: &atlas,
                    atlas_index,
                    world_origin,
                    pixels_per_unit: ppu,
                },
                TilemapPreparedTables {
                    range,
                    tile_geom,
                    tile_uvs,
                },
            ) else {
                continue;
            };
            // The atlas asset's `gpu_texture` field is None for runtime-loaded
            // atlases; the actual handle lives in the shared
            // `SpriteAtlasTextures` side-table written by
            // `upload_tilemap_atlas_textures_system` (mirrors the sprite path's
            // `acacia_render2d::render_feature::collect_sprites` fallback).
            collected.atlas_texture = atlas_texture;
            collected.atlas_filter_mode = atlas_filter_mode;
            collected.normal_texture = normal_texture;
            collected.sort_mode = sort_mode;
            prep_cache.prepared.insert(prepared_key, collected.clone());
            collected
        };
        scratch.live_prepared_keys.insert(prepared_key);
        collected.set_lit_sort_layer(acacia_render2d::engine::effective_sort_layer(
            world,
            entity,
            tilemap.sort_layer(),
        ));
        prep_cache.tile_animations.apply(&tileset, clock_secs, &mut collected);
        if sort_mode != TilemapSortMode::None {
            collected.draw_slices = build_tilemap_draw_slices(
                &tilemap,
                &collected.info,
                tilemap.sort_layer(),
                tilemap.sort_order(),
                atlas_index,
                sort_mode,
            );
            if let Some(min_key) = collected.draw_slices.iter().map(|slice| slice.sort_key).min() {
                collected.sort_key = min_key;
            }
        }
        scratch.prepared.push(collected);
    }
    candidates.clear();
    scratch.candidates = candidates;
    prep_cache
        .prepared
        .retain(|key, _| scratch.live_prepared_keys.contains(key));
    world.insert_resource(prep_cache);

    scratch.prepared.sort_unstable_by_key(|c| c.sort_key);

    let mut frame = match world.get_resource_mut::<TilemapPreparedFrame>() {
        Some(existing) => existing,
        None => {
            world.insert_resource(TilemapPreparedFrame::new());
            world.resource_mut::<TilemapPreparedFrame>()
        }
    };
    frame.clear();
    frame.tilemaps.append(&mut scratch.prepared);
    world.insert_resource(scratch);
}
