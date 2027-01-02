//! Engine-internal helpers and validated check/apply hooks for `acacia-tilemap3d`.

use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{Vector3, Vector3Int};
use acacia_ecs::transform3d::WorldTransform3D;
use acacia_loader::Handle;
use acacia_tilemap_core::engine::{Stagger, validate_runtime_auto_tiles};
use acacia_tilemap_core::{AutoTileError, AutoTileSet, TilemapStaggerAxis, TilemapStaggerIndex};
use glam::{IVec3, Vec3};

use crate::tileset_loader::auto_tile_validation_to_tileset_error;
use crate::{
    CellHit, Chunk3D, TileCell3D, TileData3D, TileData3DDecodeError, TileDef3D, Tilemap3D, Tilemap3DSettingError,
    TilemapBoundsError3D, TilemapCellLayout, Tileset3D, Tileset3DError,
};

/// The loaded assets a tilemap holds, for the engine code that loads and reads
/// them. Scripts name assets by reference.
pub trait Tilemap3DHandles: Sized {
    fn tileset_handle(&self) -> &Handle<Tileset3D>;

    fn set_tileset_handle(&mut self, tileset: Handle<Tileset3D>);

    fn tile_data_handle(&self) -> &Handle<TileData3D>;

    fn set_tile_data_handle(&mut self, tile_data: Handle<TileData3D>);
}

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

pub fn tile_data_3d_get_used_cells_by_tile(data: &TileData3D, tile_id: u32) -> impl Iterator<Item = Vector3Int> + '_ {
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

/// A tileset of `tiles` and validated `auto_tile_sets`.
pub fn new_tileset_3d_with_auto_tiles(
    tiles: Vec<TileDef3D>,
    auto_tile_sets: Vec<AutoTileSet>,
) -> Result<Tileset3D, Tileset3DError> {
    validate_runtime_auto_tiles(
        &auto_tile_sets,
        tiles.iter().map(|tile| (tile.id, tile.auto_tile.as_ref())),
        true,
    )
    .map_err(auto_tile_validation_to_tileset_error)?;
    Tileset3D::from_parts(tiles, auto_tile_sets).map_err(Tileset3DError::DuplicateTileId)
}

pub fn tileset_3d_tiles(tileset: &Tileset3D) -> &[TileDef3D] {
    tileset.all_tiles()
}

pub fn tileset_3d_tile(tileset: &Tileset3D, id: u32) -> Option<&TileDef3D> {
    tileset.tile_by_id(id)
}

pub fn tileset_3d_auto_tile_sets(tileset: &Tileset3D) -> &[AutoTileSet] {
    tileset.auto_tile_sets()
}

pub fn auto_tile_mode_name_3d(mode: acacia_tilemap_core::AutoTileMode) -> &'static str {
    acacia_tilemap_core::engine::auto_tile_mode_name(mode)
}

pub fn inferred_auto_tile_terrain_3d(tile: &acacia_tilemap_core::AutoTile) -> Option<u8> {
    acacia_tilemap_core::engine::inferred_auto_tile_terrain(tile, true)
}

pub fn stagger_3d_from_names(axis: &str, index: &str) -> Result<Stagger, String> {
    let axis = match axis {
        "X" => TilemapStaggerAxis::X,
        "Y" => TilemapStaggerAxis::Y,
        other => return Err(format!("Invalid stagger axis '{other}': expected 'X' or 'Y'")),
    };
    let index = match index {
        "Odd" => TilemapStaggerIndex::Odd,
        "Even" => TilemapStaggerIndex::Even,
        other => return Err(format!("Invalid stagger index '{other}': expected 'Odd' or 'Even'")),
    };
    Ok(Stagger { axis, index })
}

/// Refuse a cell size that is not finite or not above zero.
pub(crate) fn check_cell_size(cell_size: Vector3) -> Result<(), Tilemap3DSettingError> {
    if !cell_size.is_finite() || cell_size.to_glam().cmple(Vec3::ZERO).any() {
        return Err(Tilemap3DSettingError::CellSize(cell_size));
    }
    Ok(())
}

/// Refuse a tile anchor that is not finite.
pub(crate) fn check_tile_anchor(tile_anchor: Vector3) -> Result<(), Tilemap3DSettingError> {
    if !tile_anchor.is_finite() {
        return Err(Tilemap3DSettingError::TileAnchor(tile_anchor));
    }
    Ok(())
}

/// Refuse a hex side length that is not finite or below zero.
pub(crate) fn check_hex_side_length(hex_side_length: f32) -> Result<(), Tilemap3DSettingError> {
    if !hex_side_length.is_finite() || hex_side_length < 0.0 {
        return Err(Tilemap3DSettingError::HexSideLength(hex_side_length));
    }
    Ok(())
}

/// The place of `error` in C# `TilemapBoundsError3D`.
pub const fn tilemap_3d_bounds_error_code(error: &TilemapBoundsError3D) -> u8 {
    match error {
        TilemapBoundsError3D::Overflow { .. } => 0,
        TilemapBoundsError3D::Allocation { .. } => 1,
    }
}

pub fn check_tilemap_3d_cell_size(_tilemap: &Tilemap3D, cell_size: Vec3) -> Result<Vec3, Tilemap3DSettingError> {
    check_cell_size(cell_size.to_script())?;
    Ok(cell_size)
}

pub fn apply_tilemap_3d_cell_size(tilemap: &mut Tilemap3D, cell_size: Vec3) {
    tilemap
        .set_cell_size(cell_size.to_script())
        .expect("validated cell_size must apply");
}

pub fn check_tilemap_3d_tile_anchor(_tilemap: &Tilemap3D, tile_anchor: Vec3) -> Result<Vec3, Tilemap3DSettingError> {
    check_tile_anchor(tile_anchor.to_script())?;
    Ok(tile_anchor)
}

pub fn apply_tilemap_3d_tile_anchor(tilemap: &mut Tilemap3D, tile_anchor: Vec3) {
    tilemap
        .set_tile_anchor(tile_anchor.to_script())
        .expect("validated tile_anchor must apply");
}

pub fn check_tilemap_3d_shadow_casting_mode(
    _tilemap: &Tilemap3D,
    shadow_casting_mode: acacia_core::ShadowCastingMode,
) -> Result<acacia_core::ShadowCastingMode, Tilemap3DSettingError> {
    Ok(shadow_casting_mode)
}

pub fn apply_tilemap_3d_shadow_casting_mode(
    tilemap: &mut Tilemap3D,
    shadow_casting_mode: acacia_core::ShadowCastingMode,
) {
    tilemap.set_shadow_casting_mode(shadow_casting_mode);
}

pub fn check_tilemap_3d_receive_shadows(
    _tilemap: &Tilemap3D,
    receive_shadows: bool,
) -> Result<bool, Tilemap3DSettingError> {
    Ok(receive_shadows)
}

pub fn apply_tilemap_3d_receive_shadows(tilemap: &mut Tilemap3D, receive_shadows: bool) {
    tilemap.set_receive_shadows(receive_shadows);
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
    check_hex_side_length(hex_side_length)?;
    Ok(hex_side_length)
}

pub fn apply_tilemap_3d_hex_side_length(tilemap: &mut Tilemap3D, hex_side_length: f32) {
    tilemap
        .set_hex_side_length(hex_side_length)
        .expect("validated hex_side_length must apply");
}

pub fn check_tilemap_3d_auto_tile_seed(_tilemap: &Tilemap3D, seed: u64) -> Result<u64, Tilemap3DSettingError> {
    Ok(seed)
}

pub fn apply_tilemap_3d_auto_tile_seed(tilemap: &mut Tilemap3D, seed: u64) {
    tilemap.set_auto_tile_seed(seed);
}

#[allow(clippy::too_many_arguments)]
pub fn solve_auto_tiles_3d(
    layout: TilemapCellLayout,
    stagger: Stagger,
    tileset: &Tileset3D,
    seed: u64,
    set: u32,
    terrain: Option<u32>,
    cells: &[IVec3],
    get_cell: impl Fn(IVec3) -> TileCell3D,
) -> Result<Vec<(IVec3, TileCell3D)>, AutoTileError> {
    crate::auto_tile::solve_auto_tiles_3d(layout, stagger, tileset, seed, set, terrain, cells, get_cell)
}

#[allow(clippy::too_many_arguments)]
pub fn apply_auto_tiles_3d(
    data: &mut TileData3D,
    layout: TilemapCellLayout,
    stagger: Stagger,
    tileset: &Tileset3D,
    seed: u64,
    set: u32,
    terrain: u32,
    cells: &[IVec3],
) -> Result<Vec<(IVec3, TileCell3D)>, AutoTileError> {
    crate::auto_tile::apply_auto_tiles_3d(data, layout, stagger, tileset, seed, set, terrain, cells)
}

#[allow(clippy::too_many_arguments)]
pub fn erase_auto_tiles_3d(
    data: &mut TileData3D,
    layout: TilemapCellLayout,
    stagger: Stagger,
    tileset: &Tileset3D,
    seed: u64,
    set: u32,
    cells: &[IVec3],
) -> Result<Vec<(IVec3, TileCell3D)>, AutoTileError> {
    crate::auto_tile::erase_auto_tiles_3d(data, layout, stagger, tileset, seed, set, cells)
}
