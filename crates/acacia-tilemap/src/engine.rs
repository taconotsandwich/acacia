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

    use crate::{TileData2D, TileData2DDecodeError};
    #[cfg(feature = "tilemap2d")]
    use crate::{
        TileDef2D, Tilemap2D, TilemapAnimationClip, TilemapAnimationClipError, TilemapAnimationFrame, TilemapTintError,
        Tileset2D,
    };
    #[cfg(feature = "tilemap2d")]
    use acacia_core::Color;

    pub fn tile_data_2d_to_bytes(data: &TileData2D) -> Result<Vec<u8>, acacia_binary::BinaryError> {
        data.encode_bytes()
    }

    pub fn tile_data_2d_from_bytes(bytes: &[u8]) -> Result<TileData2D, TileData2DDecodeError> {
        TileData2D::decode_bytes(bytes)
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
        tilemap.grid(tileset.tile_size(), pixels_per_unit).outline(cell)
    }

    #[cfg(feature = "tilemap2d")]
    pub fn new_tileset_2d(atlas: Handle<TextureAtlas>, tile_size: UVec2, tiles: Vec<TileDef2D>) -> Tileset2D {
        Tileset2D {
            atlas,
            tile_size,
            tiles,
        }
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
    pub fn check_tilemap_2d_color(_tilemap: &Tilemap2D, color: Color) -> Result<Color, TilemapTintError> {
        TilemapTintError::check_color(color)?;
        Ok(color)
    }

    #[cfg(feature = "tilemap2d")]
    pub fn apply_tilemap_2d_color(tilemap: &mut Tilemap2D, color: Color) {
        tilemap.set_color(color).expect("validated color must apply");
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
}

#[cfg(feature = "tilemap3d")]
pub mod tilemap3d {
    use acacia_ecs::transform3d::WorldTransform3D;
    use glam::{IVec3, Vec3};

    use crate::grid::{TilemapStaggerAxis, TilemapStaggerIndex};
    use crate::tilemap3d::{
        CellHit, Chunk3D, TileData3D, TileData3DDecodeError, TileDef3D, Tilemap3D, Tilemap3DSettingError,
        TilemapCellLayout, Tileset3D,
    };

    pub fn tilemap_3d_revision(tilemap: &Tilemap3D) -> u64 {
        tilemap.content_revision()
    }

    pub fn tilemap_3d_apply_tile_data(tilemap: &mut Tilemap3D, data: &TileData3D) {
        tilemap.replace_tile_data(data);
    }

    pub fn tilemap_3d_raycast(
        tilemap: &Tilemap3D,
        origin: Vec3,
        direction: Vec3,
        max_distance: f32,
        transform: &WorldTransform3D,
    ) -> Option<CellHit> {
        tilemap.raycast_world(origin, direction, max_distance, transform)
    }

    pub fn tilemap_3d_tile_to_world(tilemap: &Tilemap3D, cell: IVec3, transform: &WorldTransform3D) -> Vec3 {
        tilemap.cell_to_world(cell, transform)
    }

    pub fn tilemap_3d_world_to_tile(tilemap: &Tilemap3D, world: Vec3, transform: &WorldTransform3D) -> Option<IVec3> {
        tilemap.world_to_cell(world, transform)
    }

    pub fn tile_data_3d_revision(data: &TileData3D) -> u64 {
        data.content_revision()
    }

    pub fn tile_data_3d_chunk(data: &TileData3D, key: IVec3) -> Option<&Chunk3D> {
        data.chunk_by_key(key)
    }

    pub fn tile_data_3d_get_used_cells_by_tile(data: &TileData3D, tile_id: u32) -> impl Iterator<Item = IVec3> + '_ {
        data.used_cells_by_tile(tile_id)
    }

    pub fn tile_data_3d_clear_all_cells(data: &mut TileData3D) -> bool {
        data.clear_cells()
    }

    pub fn tile_data_3d_to_bytes(data: &TileData3D) -> Result<Vec<u8>, acacia_binary::BinaryError> {
        data.encode_bytes()
    }

    pub fn tile_data_3d_from_bytes(bytes: &[u8]) -> Result<TileData3D, TileData3DDecodeError> {
        TileData3D::decode_bytes(bytes)
    }

    /// A tileset of `tiles`, sorted by id, or the first id two tiles share.
    /// Tilesets are authored data: games load them, never build them.
    pub fn new_tileset_3d(tiles: Vec<TileDef3D>) -> Result<Tileset3D, u32> {
        Tileset3D::new(tiles)
    }

    pub fn tileset_3d_tiles(tileset: &Tileset3D) -> &[TileDef3D] {
        tileset.all_tiles()
    }

    pub fn tileset_3d_tile(tileset: &Tileset3D, id: u32) -> Option<&TileDef3D> {
        tileset.tile_by_id(id)
    }

    pub fn check_tilemap_3d_cell_size(_tilemap: &Tilemap3D, cell_size: Vec3) -> Result<Vec3, Tilemap3DSettingError> {
        Tilemap3DSettingError::check_cell_size(cell_size)?;
        Ok(cell_size)
    }

    pub fn apply_tilemap_3d_cell_size(tilemap: &mut Tilemap3D, cell_size: Vec3) {
        tilemap
            .set_cell_size(cell_size)
            .expect("validated cell_size must apply");
    }

    pub fn check_tilemap_3d_tile_anchor(
        _tilemap: &Tilemap3D,
        tile_anchor: Vec3,
    ) -> Result<Vec3, Tilemap3DSettingError> {
        Tilemap3DSettingError::check_tile_anchor(tile_anchor)?;
        Ok(tile_anchor)
    }

    pub fn apply_tilemap_3d_tile_anchor(tilemap: &mut Tilemap3D, tile_anchor: Vec3) {
        tilemap
            .set_tile_anchor(tile_anchor)
            .expect("validated tile_anchor must apply");
    }

    pub fn check_tilemap_3d_casts_shadows(
        _tilemap: &Tilemap3D,
        casts_shadows: bool,
    ) -> Result<bool, Tilemap3DSettingError> {
        Ok(casts_shadows)
    }

    pub fn apply_tilemap_3d_casts_shadows(tilemap: &mut Tilemap3D, casts_shadows: bool) {
        tilemap.set_casts_shadows(casts_shadows);
    }

    pub fn check_tilemap_3d_cell_layout(
        _tilemap: &Tilemap3D,
        cell_layout: TilemapCellLayout,
    ) -> Result<TilemapCellLayout, Tilemap3DSettingError> {
        Ok(cell_layout)
    }

    pub fn apply_tilemap_3d_cell_layout(tilemap: &mut Tilemap3D, cell_layout: TilemapCellLayout) {
        tilemap.set_cell_layout(cell_layout);
    }

    pub fn check_tilemap_3d_stagger_axis(
        _tilemap: &Tilemap3D,
        stagger_axis: TilemapStaggerAxis,
    ) -> Result<TilemapStaggerAxis, Tilemap3DSettingError> {
        Ok(stagger_axis)
    }

    pub fn apply_tilemap_3d_stagger_axis(tilemap: &mut Tilemap3D, stagger_axis: TilemapStaggerAxis) {
        tilemap.set_stagger_axis(stagger_axis);
    }

    pub fn check_tilemap_3d_stagger_index(
        _tilemap: &Tilemap3D,
        stagger_index: TilemapStaggerIndex,
    ) -> Result<TilemapStaggerIndex, Tilemap3DSettingError> {
        Ok(stagger_index)
    }

    pub fn apply_tilemap_3d_stagger_index(tilemap: &mut Tilemap3D, stagger_index: TilemapStaggerIndex) {
        tilemap.set_stagger_index(stagger_index);
    }

    pub fn check_tilemap_3d_hex_side_length(
        _tilemap: &Tilemap3D,
        hex_side_length: f32,
    ) -> Result<f32, Tilemap3DSettingError> {
        Tilemap3DSettingError::check_hex_side_length(hex_side_length)?;
        Ok(hex_side_length)
    }

    pub fn apply_tilemap_3d_hex_side_length(tilemap: &mut Tilemap3D, hex_side_length: f32) {
        tilemap
            .set_hex_side_length(hex_side_length)
            .expect("validated hex_side_length must apply");
    }
}
