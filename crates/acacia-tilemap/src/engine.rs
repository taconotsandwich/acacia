//! Engine-internal helpers and validated check/apply hooks for `acacia-tilemap`.

pub mod tilemap2d {
    #[cfg(feature = "tilemap2d")]
    use acacia_animation_core::PlaybackDirection;
    #[cfg(feature = "tilemap2d")]
    use acacia_loader::Handle;
    #[cfg(feature = "tilemap2d")]
    use acacia_render2d::TextureAtlas;
    #[cfg(feature = "tilemap2d")]
    use glam::{IVec2, UVec2, Vec2};

    #[cfg(feature = "tilemap2d")]
    use crate::TileCell2D;
    use crate::{TileData2D, TileData2DDecodeError, TilemapBoundsError2D};
    #[cfg(feature = "tilemap2d")]
    use crate::{
        TileDef2D, Tilemap2D, TilemapAnimationClip, TilemapAnimationClipError, TilemapAnimationFrame, TilemapTintError,
        Tileset2D,
    };
    #[cfg(feature = "tilemap2d")]
    use acacia_core::{AssetId, Color};
    #[cfg(feature = "render")]
    use acacia_image::Texture;
    #[cfg(feature = "tilemap2d")]
    use acacia_tilemap_core::engine::{GridKind, validate_runtime_auto_tiles};
    #[cfg(feature = "tilemap2d")]
    use acacia_tilemap_core::{AutoTileError, AutoTileSet, AutoTileValidationError};

    /// The loaded assets a tilemap holds, for the engine code that loads and reads
    /// them. Scripts name assets by reference.
    #[cfg(feature = "tilemap2d")]
    pub trait Tilemap2DHandles: Sized {
        fn tileset_handle(&self) -> &Handle<Tileset2D>;

        fn set_tileset_handle(&mut self, tileset: Handle<Tileset2D>);

        fn tile_data_handle(&self) -> &Handle<TileData2D>;

        fn set_tile_data_handle(&mut self, tile_data: Handle<TileData2D>);

        #[must_use]
        fn with_tileset_handle(mut self, tileset: Handle<Tileset2D>) -> Self {
            self.set_tileset_handle(tileset);
            self
        }

        #[must_use]
        fn with_tile_data_handle(mut self, tile_data: Handle<TileData2D>) -> Self {
            self.set_tile_data_handle(tile_data);
            self
        }
    }

    pub fn tile_data_2d_to_bytes(data: &TileData2D) -> Result<Vec<u8>, acacia_binary::BinaryError> {
        data.encode_bytes()
    }

    pub fn tile_data_2d_from_bytes(bytes: &[u8]) -> Result<TileData2D, TileData2DDecodeError> {
        TileData2D::decode_bytes(bytes)
    }

    /// The place of `error` in C# `TilemapBoundsError2D`.
    pub const fn tilemap_2d_bounds_error_code(error: &TilemapBoundsError2D) -> u8 {
        match error {
            TilemapBoundsError2D::Overflow { .. } => 0,
            TilemapBoundsError2D::Allocation { .. } => 1,
        }
    }

    #[cfg(feature = "tilemap2d")]
    pub fn tilemap_2d_revision(tilemap: &Tilemap2D) -> u64 {
        tilemap.content_revision()
    }

    #[cfg(feature = "tilemap2d")]
    pub fn tilemap_2d_apply_tile_data(tilemap: &mut Tilemap2D, data: &TileData2D) {
        tilemap.replace_tile_data(data);
    }

    /// The tilemap-local corners of `cell`'s outline, counter-clockwise: a
    /// rectangle, a diamond or a hexagon by the projection.
    #[cfg(feature = "tilemap2d")]
    pub fn tilemap_2d_tile_outline(
        tilemap: &Tilemap2D,
        cell: IVec2,
        tileset: &Tileset2D,
        pixels_per_unit: f32,
    ) -> Vec<Vec2> {
        tilemap.grid(tileset.tile_size, pixels_per_unit).outline(cell)
    }

    #[cfg(feature = "tilemap2d")]
    pub fn new_tileset_2d(atlas: Handle<TextureAtlas>, tile_size: UVec2, tiles: Vec<TileDef2D>) -> Tileset2D {
        Tileset2D {
            atlas,
            normal_atlas_id: None,
            #[cfg(feature = "render")]
            normal_atlas: None,
            tile_size,
            tiles,
            auto_tile_sets: Vec::new(),
        }
    }

    #[cfg(feature = "tilemap2d")]
    pub fn new_tileset_2d_with_auto_tiles(
        atlas: Handle<TextureAtlas>,
        tile_size: UVec2,
        tiles: Vec<TileDef2D>,
        auto_tile_sets: Vec<AutoTileSet>,
    ) -> Result<Tileset2D, AutoTileValidationError> {
        validate_runtime_auto_tiles(
            &auto_tile_sets,
            tiles
                .iter()
                .enumerate()
                .map(|(tile_id, tile)| (tile_id as u32, tile.auto_tile.as_ref())),
            false,
        )?;
        Ok(Tileset2D {
            atlas,
            normal_atlas_id: None,
            #[cfg(feature = "render")]
            normal_atlas: None,
            tile_size,
            tiles,
            auto_tile_sets,
        })
    }

    #[cfg(feature = "tilemap2d")]
    pub fn tileset_2d_auto_tile_sets(tileset: &Tileset2D) -> &[AutoTileSet] {
        &tileset.auto_tile_sets
    }

    #[cfg(feature = "tilemap2d")]
    pub fn tileset_2d_normal_atlas_id(tileset: &Tileset2D) -> Option<AssetId> {
        tileset.normal_atlas_id
    }

    #[cfg(feature = "render")]
    pub fn tileset_2d_normal_atlas(tileset: &Tileset2D) -> Option<&Handle<Texture>> {
        tileset.normal_atlas.as_ref()
    }

    #[cfg(feature = "render")]
    pub fn tileset_2d_set_normal_atlas(tileset: &mut Tileset2D, normal_atlas: Option<Handle<Texture>>) {
        tileset.normal_atlas_id = normal_atlas.as_ref().map(Handle::id).filter(|&id| id != AssetId::NIL);
        tileset.normal_atlas = normal_atlas.filter(|handle| handle.id() != AssetId::NIL);
    }

    #[cfg(feature = "tilemap2d")]
    pub fn tileset_2d_atlas(tileset: &Tileset2D) -> &Handle<TextureAtlas> {
        &tileset.atlas
    }

    #[cfg(feature = "tilemap2d")]
    pub fn tileset_2d_tiles(tileset: &Tileset2D) -> &[TileDef2D] {
        &tileset.tiles
    }

    #[cfg(feature = "tilemap2d")]
    pub fn tileset_2d_tile(tileset: &Tileset2D, id: u32) -> Option<&TileDef2D> {
        tileset.tile_by_id(id)
    }

    #[cfg(feature = "tilemap2d")]
    pub fn new_tilemap_animation_clip(
        frames: Vec<TilemapAnimationFrame>,
        frame_durations: Vec<f32>,
        repeat_count: u32,
        direction: PlaybackDirection,
    ) -> Result<TilemapAnimationClip, TilemapAnimationClipError> {
        TilemapAnimationClip::build(frames, frame_durations, repeat_count, direction)
    }

    #[cfg(feature = "tilemap2d")]
    pub fn tilemap_animation_clip_frame_offsets(clip: &TilemapAnimationClip) -> &[f32] {
        clip.offsets()
    }

    #[cfg(feature = "tilemap2d")]
    pub fn tilemap_animation_clip_repeat_count(clip: &TilemapAnimationClip) -> u32 {
        clip.repeats()
    }

    #[cfg(feature = "tilemap2d")]
    pub fn tilemap_animation_clip_direction(clip: &TilemapAnimationClip) -> PlaybackDirection {
        clip.playback_direction()
    }

    #[cfg(feature = "tilemap2d")]
    pub fn tilemap_animation_clip_traversal_duration(clip: &TilemapAnimationClip) -> f32 {
        clip.traversal_secs()
    }

    #[cfg(feature = "tilemap2d")]
    pub fn tilemap_animation_clip_playback_duration(clip: &TilemapAnimationClip) -> Option<f32> {
        clip.playback_secs()
    }

    #[cfg(feature = "tilemap2d")]
    pub fn tilemap_animation_clip_cycle_duration(clip: &TilemapAnimationClip) -> f32 {
        clip.cycle_secs()
    }

    #[cfg(feature = "tilemap2d")]
    pub fn tilemap_animation_clip_frame_at(clip: &TilemapAnimationClip, time: f32) -> usize {
        clip.frame_index_at(time)
    }

    #[cfg(feature = "tilemap2d")]
    pub fn apply_tilemap_2d_color(tilemap: &mut Tilemap2D, color: Color) {
        tilemap.set_color(color);
    }

    #[cfg(feature = "tilemap2d")]
    pub fn check_tilemap_2d_tint_palette(
        _tilemap: &Tilemap2D,
        palette: &[Color],
    ) -> Result<Vec<Color>, TilemapTintError> {
        TilemapTintError::check_palette(palette)?;
        Ok(palette.to_vec())
    }

    #[cfg(feature = "tilemap2d")]
    pub fn apply_tilemap_2d_tint_palette(tilemap: &mut Tilemap2D, palette: Vec<Color>) {
        tilemap
            .set_tint_palette(&palette)
            .expect("validated tint palette must apply");
    }

    #[cfg(feature = "tilemap2d")]
    pub fn check_tilemap_2d_auto_tile_seed(_tilemap: &Tilemap2D, seed: u64) -> Result<u64, std::convert::Infallible> {
        Ok(seed)
    }

    #[cfg(feature = "tilemap2d")]
    pub fn apply_tilemap_2d_auto_tile_seed(tilemap: &mut Tilemap2D, seed: u64) {
        tilemap.set_auto_tile_seed(seed);
    }

    #[cfg(feature = "tilemap2d")]
    pub fn grid_kind_for_projection(
        projection: crate::tilemap::TilemapProjection,
        stagger: acacia_tilemap_core::engine::Stagger,
    ) -> GridKind {
        match projection {
            crate::tilemap::TilemapProjection::Orthogonal => GridKind::Square,
            crate::tilemap::TilemapProjection::Isometric => GridKind::Isometric,
            crate::tilemap::TilemapProjection::Staggered => GridKind::Staggered(stagger),
            crate::tilemap::TilemapProjection::Hexagonal => GridKind::Hexagonal(stagger),
        }
    }

    #[cfg(feature = "tilemap2d")]
    pub fn solve_auto_tiles_2d(
        grid_kind: GridKind,
        tileset: &Tileset2D,
        seed: u64,
        set: u32,
        terrain: Option<u32>,
        cells: &[IVec2],
        get_cell: impl Fn(IVec2) -> TileCell2D,
    ) -> Result<Vec<(IVec2, TileCell2D)>, AutoTileError> {
        crate::auto_tile::solve_auto_tiles_2d(grid_kind, tileset, seed, set, terrain, cells, get_cell)
    }

    #[cfg(feature = "tilemap2d")]
    pub fn apply_auto_tiles_2d(
        data: &mut TileData2D,
        grid_kind: GridKind,
        tileset: &Tileset2D,
        seed: u64,
        set: u32,
        terrain: u32,
        cells: &[IVec2],
    ) -> Result<Vec<(IVec2, TileCell2D)>, AutoTileError> {
        crate::auto_tile::apply_auto_tiles_2d(data, grid_kind, tileset, seed, set, terrain, cells)
    }

    #[cfg(feature = "tilemap2d")]
    pub fn erase_auto_tiles_2d(
        data: &mut TileData2D,
        grid_kind: GridKind,
        tileset: &Tileset2D,
        seed: u64,
        set: u32,
        cells: &[IVec2],
    ) -> Result<Vec<(IVec2, TileCell2D)>, AutoTileError> {
        crate::auto_tile::erase_auto_tiles_2d(data, grid_kind, tileset, seed, set, cells)
    }
}
