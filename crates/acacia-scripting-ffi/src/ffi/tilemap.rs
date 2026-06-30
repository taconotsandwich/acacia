//! FFI exports for the `Tilemap` 2D component.
//!
//! Scripts read and write cells (`acacia_tilemap_get_tile` /
//! `acacia_tilemap_set_tile`), query collision and tile properties off the
//! tilemap's loaded [`Tileset`], and convert between world space and grid
//! cells through the same projection math the renderer and the collider
//! generator use. Tile ids cross the boundary as `i32` with `-1` meaning
//! "empty cell".

use std::sync::Arc;

use acacia_ecs::transform2d::GlobalTransform2D;
use acacia_ecs::World;
use acacia_loader::AssetServer;
use acacia_render2d::{PixelsPerUnit, DEFAULT_PIXELS_PER_UNIT};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::script_commands::{
    is_deferred, overlay_get_tilemap_tile, overlay_record_tilemap_tile,
};
use acacia_scripting_core::{FfiEntity, FfiVec2, StatusCode};
use acacia_tilemap::{canonical_tileset_handle, Projection, Tilemap, Tileset};
use glam::{IVec2, Vec2};

/// Run `f` against the entity's live `Tilemap`, mapping the shared failure
/// modes (no world, dead entity, missing component) onto status codes.
fn with_tilemap(
    entity: FfiEntity,
    f: impl FnOnce(&World, acacia_core::Entity, &Tilemap) -> StatusCode,
) -> StatusCode {
    let result = with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        let Some(tilemap) = world.get_component::<Tilemap>(e) else {
            set_last_error("entity has no Tilemap");
            return StatusCode::ComponentNotFound;
        };
        f(world, e, tilemap)
    });
    match result {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Resolve the tilemap's tileset through the asset server and require its
/// data to be loaded — id validation, collision lookups, and tile-size math
/// all read the actual asset.
fn loaded_tileset(world: &World, tilemap: &Tilemap) -> Result<Arc<Tileset>, StatusCode> {
    let server = world.get_resource::<AssetServer>();
    match canonical_tileset_handle(server, &tilemap.tileset).get() {
        Some(tileset) => Ok(tileset),
        None => {
            set_last_error("tileset asset is not loaded");
            Err(StatusCode::InvalidArgument)
        }
    }
}

/// Bounds-check a signed FFI cell coordinate against the grid.
fn checked_cell(tilemap: &Tilemap, x: i32, y: i32) -> Result<(u32, u32), StatusCode> {
    let (width, height) = (tilemap.size.x, tilemap.size.y);
    if x < 0 || y < 0 || x as u32 >= width || y as u32 >= height {
        set_last_error(&format!(
            "tile coordinate ({x}, {y}) is outside tilemap of size ({width}, {height})"
        ));
        return Err(StatusCode::InvalidArgument);
    }
    Ok((x as u32, y as u32))
}

/// Validate a signed FFI tile id against the tileset's definition table.
fn checked_tile_id(tileset: &Tileset, tile_id: i32) -> Result<u16, StatusCode> {
    let count = tileset.tiles.len();
    if tile_id < 0 || tile_id as usize >= count {
        set_last_error(&format!(
            "tile id {tile_id} is outside the {count}-tile tileset"
        ));
        return Err(StatusCode::InvalidArgument);
    }
    match u16::try_from(tile_id) {
        Ok(id) => Ok(id),
        Err(_) => {
            set_last_error(&format!("tile id {tile_id} does not fit in 16 bits"));
            Err(StatusCode::InvalidArgument)
        }
    }
}

/// The cell's current tile as a script sees it: the per-script overlay wins
/// during deferred dispatch, the live component otherwise.
fn observed_tile(e: acacia_core::Entity, tilemap: &Tilemap, x: u32, y: u32) -> Option<u16> {
    if is_deferred() {
        if let Some(pending) = overlay_get_tilemap_tile(e, x, y) {
            return pending;
        }
    }
    tilemap.get_tile(x, y)
}

/// Decode a UTF-8 property key passed as pointer + length.
///
/// # Safety
///
/// `key_ptr` must point to at least `key_len` readable bytes.
unsafe fn property_key(key_ptr: *const u8, key_len: i32) -> Result<String, StatusCode> {
    if key_ptr.is_null() {
        set_last_error("null property key pointer");
        return Err(StatusCode::InvalidArgument);
    }
    if key_len < 0 {
        set_last_error("negative property key length");
        return Err(StatusCode::InvalidArgument);
    }
    let bytes = unsafe { std::slice::from_raw_parts(key_ptr, key_len as usize) };
    match std::str::from_utf8(bytes) {
        Ok(key) => Ok(key.to_owned()),
        Err(_) => {
            set_last_error("property key is not valid UTF-8");
            Err(StatusCode::InvalidArgument)
        }
    }
}

/// The tilemap's world-space frame: grid origin, per-cell world size, and
/// projection. Everything the shared `Projection` cell<->local math needs.
struct MapFrame {
    origin: Vec2,
    tile_world_size: Vec2,
    projection: Projection,
}

fn map_frame(
    world: &World,
    e: acacia_core::Entity,
    tilemap: &Tilemap,
) -> Result<MapFrame, StatusCode> {
    let Some(transform) = world.get_component::<GlobalTransform2D>(e) else {
        set_last_error("entity has no GlobalTransform2D");
        return Err(StatusCode::MissingRequiredComponent);
    };
    let tileset = loaded_tileset(world, tilemap)?;
    if tileset.tile_size.x == 0 || tileset.tile_size.y == 0 {
        set_last_error("tileset tile size is zero");
        return Err(StatusCode::InternalError);
    }
    let ppu = world
        .get_resource::<PixelsPerUnit>()
        .map(|p| p.0)
        .unwrap_or(DEFAULT_PIXELS_PER_UNIT);
    if !(ppu > 0.0) {
        set_last_error("PixelsPerUnit must be positive");
        return Err(StatusCode::InternalError);
    }
    Ok(MapFrame {
        origin: transform.position,
        tile_world_size: Vec2::new(tileset.tile_size.x as f32, tileset.tile_size.y as f32) / ppu,
        projection: tilemap.projection,
    })
}

/// Read the grid dimensions of an entity's `Tilemap` component.
///
/// # Safety
///
/// `out_width` and `out_height` must be valid, writable `u32` pointers.
#[no_mangle]
pub unsafe extern "C" fn acacia_tilemap_get_size(
    entity: FfiEntity,
    out_width: *mut u32,
    out_height: *mut u32,
) -> StatusCode {
    if out_width.is_null() || out_height.is_null() {
        set_last_error("null size output pointer");
        return StatusCode::InvalidArgument;
    }
    with_tilemap(entity, |_, _, tilemap| {
        unsafe {
            *out_width = tilemap.size.x;
            *out_height = tilemap.size.y;
        }
        StatusCode::Ok
    })
}

/// Read the `Tilemap` projection: 0 = Orthogonal, 1 = Isometric.
///
/// # Safety
///
/// `out_projection` must be a valid, writable `u8` pointer.
#[no_mangle]
pub unsafe extern "C" fn acacia_tilemap_get_projection(
    entity: FfiEntity,
    out_projection: *mut u8,
) -> StatusCode {
    if out_projection.is_null() {
        set_last_error("null projection output pointer");
        return StatusCode::InvalidArgument;
    }
    with_tilemap(entity, |_, _, tilemap| {
        unsafe {
            *out_projection = match tilemap.projection {
                Projection::Orthogonal => 0,
                Projection::Isometric => 1,
            };
        }
        StatusCode::Ok
    })
}

/// Read the tile id at a cell (`-1` = empty). During deferred dispatch the
/// calling script's own pending `set_tile` writes are visible.
///
/// # Safety
///
/// `out_tile` must be a valid, writable `i32` pointer.
#[no_mangle]
pub unsafe extern "C" fn acacia_tilemap_get_tile(
    entity: FfiEntity,
    x: i32,
    y: i32,
    out_tile: *mut i32,
) -> StatusCode {
    if out_tile.is_null() {
        set_last_error("null tile output pointer");
        return StatusCode::InvalidArgument;
    }
    with_tilemap(entity, |_, e, tilemap| {
        let (cx, cy) = match checked_cell(tilemap, x, y) {
            Ok(cell) => cell,
            Err(status) => return status,
        };
        let tile = observed_tile(e, tilemap, cx, cy);
        unsafe { *out_tile = tile.map_or(-1, i32::from) };
        StatusCode::Ok
    })
}

/// Write the tile id at a cell (`-1` clears). Real ids are validated against
/// the loaded tileset; the write defers like every other component setter
/// during script dispatch, with read-through via `acacia_tilemap_get_tile`.
#[no_mangle]
pub extern "C" fn acacia_tilemap_set_tile(
    entity: FfiEntity,
    x: i32,
    y: i32,
    tile_id: i32,
) -> StatusCode {
    // Validate against a read-only view first so the deferred path rejects
    // bad writes at call time instead of dropping them at flush time.
    let validated = with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return Err(StatusCode::EntityDead);
        }
        let Some(tilemap) = world.get_component::<Tilemap>(e) else {
            set_last_error("entity has no Tilemap");
            return Err(StatusCode::ComponentNotFound);
        };
        let (cx, cy) = checked_cell(tilemap, x, y)?;
        let tile = if tile_id == -1 {
            None
        } else {
            let tileset = loaded_tileset(world, tilemap)?;
            Some(checked_tile_id(&tileset, tile_id)?)
        };
        Ok((cx, cy, tile))
    });
    let (cx, cy, tile) = match validated {
        Some(Ok(write)) => write,
        Some(Err(status)) => return status,
        None => {
            set_last_error("no world pointer set");
            return StatusCode::InternalError;
        }
    };

    if is_deferred() {
        let e = acacia_core::Entity::from(entity);
        overlay_record_tilemap_tile(e, cx, cy, tile);
        crate::domain_commands::push_domain_command(
            crate::domain_commands::Render2dCommand::SetTilemapTile {
                entity: e,
                x: cx,
                y: cy,
                tile,
            },
        );
        return StatusCode::Ok;
    }

    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        let Some(tilemap) = world.get_component_mut::<Tilemap>(e) else {
            set_last_error("entity has no Tilemap");
            return StatusCode::ComponentNotFound;
        };
        match tilemap.set_tile(cx, cy, tile) {
            Ok(()) => StatusCode::Ok,
            Err(err) => {
                set_last_error(&err.to_string());
                StatusCode::InvalidArgument
            }
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Whether the cell holds a tile whose tileset definition carries a collision
/// shape. Sees the calling script's pending writes during deferred dispatch.
///
/// # Safety
///
/// `out_has_collision` must be a valid, writable `u8` pointer.
#[no_mangle]
pub unsafe extern "C" fn acacia_tilemap_cell_has_collision(
    entity: FfiEntity,
    x: i32,
    y: i32,
    out_has_collision: *mut u8,
) -> StatusCode {
    if out_has_collision.is_null() {
        set_last_error("null collision output pointer");
        return StatusCode::InvalidArgument;
    }
    with_tilemap(entity, |world, e, tilemap| {
        let (cx, cy) = match checked_cell(tilemap, x, y) {
            Ok(cell) => cell,
            Err(status) => return status,
        };
        let tileset = match loaded_tileset(world, tilemap) {
            Ok(tileset) => tileset,
            Err(status) => return status,
        };
        let has = observed_tile(e, tilemap, cx, cy)
            .and_then(|id| tileset.tiles.get(usize::from(id)))
            .is_some_and(|def| def.collision.is_some());
        unsafe { *out_has_collision = u8::from(has) };
        StatusCode::Ok
    })
}

/// Whether a tileset tile definition carries a collision shape.
///
/// # Safety
///
/// `out_has_collision` must be a valid, writable `u8` pointer.
#[no_mangle]
pub unsafe extern "C" fn acacia_tilemap_tile_has_collision(
    entity: FfiEntity,
    tile_id: i32,
    out_has_collision: *mut u8,
) -> StatusCode {
    if out_has_collision.is_null() {
        set_last_error("null collision output pointer");
        return StatusCode::InvalidArgument;
    }
    with_tilemap(entity, |world, _, tilemap| {
        let tileset = match loaded_tileset(world, tilemap) {
            Ok(tileset) => tileset,
            Err(status) => return status,
        };
        let id = match checked_tile_id(&tileset, tile_id) {
            Ok(id) => id,
            Err(status) => return status,
        };
        let has = tileset.tiles[usize::from(id)].collision.is_some();
        unsafe { *out_has_collision = u8::from(has) };
        StatusCode::Ok
    })
}

/// Look up one tile property. `extract` enforces the exact TOML value type
/// and writes the typed output, returning whether it matched. A missing key
/// or a type mismatch reports `out_found = 0` and still returns `Ok`.
fn tile_property(
    entity: FfiEntity,
    tile_id: i32,
    key: String,
    out_found: *mut u8,
    extract: impl FnOnce(&toml::Value) -> bool,
) -> StatusCode {
    with_tilemap(entity, |world, _, tilemap| {
        let tileset = match loaded_tileset(world, tilemap) {
            Ok(tileset) => tileset,
            Err(status) => return status,
        };
        let id = match checked_tile_id(&tileset, tile_id) {
            Ok(id) => id,
            Err(status) => return status,
        };
        let value = tileset.tiles[usize::from(id)].properties.get(&key);
        let found = value.map(extract).unwrap_or(false);
        unsafe { *out_found = u8::from(found) };
        StatusCode::Ok
    })
}

/// Look up a boolean tile property.
///
/// # Safety
///
/// `key_ptr` must point to `key_len` readable bytes; `out_value` and
/// `out_found` must be valid, writable `u8` pointers.
#[no_mangle]
pub unsafe extern "C" fn acacia_tilemap_tile_property_bool(
    entity: FfiEntity,
    tile_id: i32,
    key_ptr: *const u8,
    key_len: i32,
    out_value: *mut u8,
    out_found: *mut u8,
) -> StatusCode {
    if out_value.is_null() || out_found.is_null() {
        set_last_error("null property output pointer");
        return StatusCode::InvalidArgument;
    }
    let key = match unsafe { property_key(key_ptr, key_len) } {
        Ok(key) => key,
        Err(status) => return status,
    };
    tile_property(entity, tile_id, key, out_found, |value| {
        match value.as_bool() {
            Some(v) => {
                unsafe { *out_value = u8::from(v) };
                true
            }
            None => false,
        }
    })
}

/// Look up an integer tile property.
///
/// # Safety
///
/// `key_ptr` must point to `key_len` readable bytes; `out_value` must be a
/// valid, writable `i64` pointer and `out_found` a writable `u8` pointer.
#[no_mangle]
pub unsafe extern "C" fn acacia_tilemap_tile_property_i64(
    entity: FfiEntity,
    tile_id: i32,
    key_ptr: *const u8,
    key_len: i32,
    out_value: *mut i64,
    out_found: *mut u8,
) -> StatusCode {
    if out_value.is_null() || out_found.is_null() {
        set_last_error("null property output pointer");
        return StatusCode::InvalidArgument;
    }
    let key = match unsafe { property_key(key_ptr, key_len) } {
        Ok(key) => key,
        Err(status) => return status,
    };
    tile_property(entity, tile_id, key, out_found, |value| {
        match value.as_integer() {
            Some(v) => {
                unsafe { *out_value = v };
                true
            }
            None => false,
        }
    })
}

/// Look up a float tile property.
///
/// # Safety
///
/// `key_ptr` must point to `key_len` readable bytes; `out_value` must be a
/// valid, writable `f64` pointer and `out_found` a writable `u8` pointer.
#[no_mangle]
pub unsafe extern "C" fn acacia_tilemap_tile_property_f64(
    entity: FfiEntity,
    tile_id: i32,
    key_ptr: *const u8,
    key_len: i32,
    out_value: *mut f64,
    out_found: *mut u8,
) -> StatusCode {
    if out_value.is_null() || out_found.is_null() {
        set_last_error("null property output pointer");
        return StatusCode::InvalidArgument;
    }
    let key = match unsafe { property_key(key_ptr, key_len) } {
        Ok(key) => key,
        Err(status) => return status,
    };
    tile_property(entity, tile_id, key, out_found, |value| {
        match value.as_float() {
            Some(v) => {
                unsafe { *out_value = v };
                true
            }
            None => false,
        }
    })
}

/// Look up a string tile property. `out_len` always receives the value's
/// UTF-8 byte length; the bytes are copied into `out_buf` only when `buf_len`
/// is large enough, so callers probe with `buf_len = 0` and retry.
///
/// # Safety
///
/// `key_ptr` must point to `key_len` readable bytes; `out_buf` must point to
/// at least `buf_len` writable bytes (it may be null only when `buf_len` is
/// 0); `out_len` and `out_found` must be valid, writable pointers.
#[no_mangle]
pub unsafe extern "C" fn acacia_tilemap_tile_property_string(
    entity: FfiEntity,
    tile_id: i32,
    key_ptr: *const u8,
    key_len: i32,
    out_buf: *mut u8,
    buf_len: i32,
    out_len: *mut i32,
    out_found: *mut u8,
) -> StatusCode {
    if out_len.is_null() || out_found.is_null() {
        set_last_error("null property output pointer");
        return StatusCode::InvalidArgument;
    }
    if buf_len < 0 {
        set_last_error("negative property buffer length");
        return StatusCode::InvalidArgument;
    }
    if out_buf.is_null() && buf_len != 0 {
        set_last_error("null property buffer with non-zero length");
        return StatusCode::InvalidArgument;
    }
    let key = match unsafe { property_key(key_ptr, key_len) } {
        Ok(key) => key,
        Err(status) => return status,
    };
    unsafe { *out_len = 0 };
    tile_property(entity, tile_id, key, out_found, |value| {
        match value.as_str() {
            Some(s) => {
                let bytes = s.as_bytes();
                unsafe {
                    *out_len = bytes.len() as i32;
                    if buf_len as usize >= bytes.len() && !bytes.is_empty() {
                        std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_buf, bytes.len());
                    }
                }
                true
            }
            None => false,
        }
    })
}

/// Convert a world position to the containing cell using the tilemap's global
/// transform, projection, and tile size. Pure math: out-of-range cells are
/// returned, not clamped, so callers range-check against the grid size.
///
/// # Safety
///
/// `out_x` and `out_y` must be valid, writable `i32` pointers.
#[no_mangle]
pub unsafe extern "C" fn acacia_tilemap_world_to_tile(
    entity: FfiEntity,
    world_position: FfiVec2,
    out_x: *mut i32,
    out_y: *mut i32,
) -> StatusCode {
    if out_x.is_null() || out_y.is_null() {
        set_last_error("null cell output pointer");
        return StatusCode::InvalidArgument;
    }
    with_tilemap(entity, |world, e, tilemap| {
        let frame = match map_frame(world, e, tilemap) {
            Ok(frame) => frame,
            Err(status) => return status,
        };
        let local = Vec2::new(world_position.x, world_position.y) - frame.origin;
        let cell = frame
            .projection
            .cell_from_local(local, frame.tile_world_size);
        unsafe {
            *out_x = cell.x;
            *out_y = cell.y;
        }
        StatusCode::Ok
    })
}

/// Convert a cell to its world-space centre using the tilemap's global
/// transform, projection, and tile size. Pure math: out-of-range cells are
/// accepted.
///
/// # Safety
///
/// `out_world_position` must be a valid, writable `FfiVec2` pointer.
#[no_mangle]
pub unsafe extern "C" fn acacia_tilemap_tile_to_world(
    entity: FfiEntity,
    cell_x: i32,
    cell_y: i32,
    out_world_position: *mut FfiVec2,
) -> StatusCode {
    if out_world_position.is_null() {
        set_last_error("null world output pointer");
        return StatusCode::InvalidArgument;
    }
    with_tilemap(entity, |world, e, tilemap| {
        let frame = match map_frame(world, e, tilemap) {
            Ok(frame) => frame,
            Err(status) => return status,
        };
        let centre = frame.origin
            + frame
                .projection
                .cell_centre_local(IVec2::new(cell_x, cell_y), frame.tile_world_size);
        unsafe {
            *out_world_position = FfiVec2 {
                x: centre.x,
                y: centre.y,
            };
        }
        StatusCode::Ok
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_core::AssetId;
    use acacia_loader::Handle;
    use acacia_render2d::{Rect2, TextureAtlas};
    use acacia_scripting_core::ffi::entity::acacia_entity_create;
    use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};
    use acacia_scripting_core::script_commands::{
        begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred,
    };
    use acacia_tilemap::{TileCollision, TileDef};
    use glam::UVec2;

    fn setup_world() -> World {
        let mut world = World::new();
        world.register_component::<Tilemap>("Tilemap");
        world.register_component::<GlobalTransform2D>("GlobalTransform2D");
        world
    }

    fn reset_dispatch_state() {
        exit_deferred();
        end_script_overlay();
        let _ = crate::domain_commands::take_domain_commands();
    }

    fn loaded_tileset_handle(tile_size: UVec2, defs: Vec<TileDef>) -> Handle<Tileset> {
        let atlas = Handle::<TextureAtlas>::new(AssetId::new());
        atlas.set_loading();
        atlas.set_loaded(TextureAtlas {
            width: 64,
            height: 64,
            ..Default::default()
        });
        let handle = Handle::<Tileset>::new(AssetId::new());
        handle.set_loading();
        handle.set_loaded(Tileset {
            atlas,
            tile_size,
            tiles: defs,
        });
        handle
    }

    fn solid_def() -> TileDef {
        TileDef {
            sprite_rect: Rect2::new(Vec2::ZERO, Vec2::splat(16.0)),
            anchor: None,
            collision: Some(TileCollision::Full),
            properties: Default::default(),
        }
    }

    fn open_def() -> TileDef {
        TileDef::from_rect(Rect2::new(Vec2::ZERO, Vec2::splat(16.0)))
    }

    fn spawn_tilemap(tileset: Handle<Tileset>, size: UVec2, tiles: Vec<Option<u16>>) -> FfiEntity {
        let entity = acacia_entity_create();
        let tilemap = Tilemap::with_tiles(tileset, Handle::new(AssetId::new()), size, 0, 0, tiles)
            .expect("tile data length matches grid size");
        with_world_mut(|w| w.add_component(acacia_core::Entity::from(entity), tilemap));
        entity
    }

    #[test]
    fn size_and_projection_report_component_state() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let tileset = loaded_tileset_handle(UVec2::new(16, 16), vec![open_def()]);
        let entity = spawn_tilemap(tileset, UVec2::new(3, 2), vec![None; 6]);

        let (mut width, mut height) = (0u32, 0u32);
        assert_eq!(
            unsafe { acacia_tilemap_get_size(entity, &mut width, &mut height) },
            StatusCode::Ok
        );
        assert_eq!((width, height), (3, 2));

        let mut projection = u8::MAX;
        assert_eq!(
            unsafe { acacia_tilemap_get_projection(entity, &mut projection) },
            StatusCode::Ok
        );
        assert_eq!(projection, 0);

        with_world_mut(|w| {
            w.get_component_mut::<Tilemap>(acacia_core::Entity::from(entity))
                .expect("tilemap present")
                .projection = Projection::Isometric;
        });
        assert_eq!(
            unsafe { acacia_tilemap_get_projection(entity, &mut projection) },
            StatusCode::Ok
        );
        assert_eq!(projection, 1);

        clear_world_ptr();
    }

    #[test]
    fn missing_component_reports_component_not_found() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let mut tile = 0i32;
        assert_eq!(
            unsafe { acacia_tilemap_get_tile(entity, 0, 0, &mut tile) },
            StatusCode::ComponentNotFound
        );

        clear_world_ptr();
    }

    #[test]
    fn set_tile_writes_and_get_tile_reads_immediately() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let tileset = loaded_tileset_handle(UVec2::new(16, 16), vec![solid_def(), open_def()]);
        let entity = spawn_tilemap(tileset, UVec2::new(2, 2), vec![None; 4]);

        let mut tile = 0i32;
        assert_eq!(
            unsafe { acacia_tilemap_get_tile(entity, 0, 0, &mut tile) },
            StatusCode::Ok
        );
        assert_eq!(tile, -1);

        assert_eq!(acacia_tilemap_set_tile(entity, 0, 0, 1), StatusCode::Ok);
        assert_eq!(
            unsafe { acacia_tilemap_get_tile(entity, 0, 0, &mut tile) },
            StatusCode::Ok
        );
        assert_eq!(tile, 1);

        assert_eq!(acacia_tilemap_set_tile(entity, 0, 0, -1), StatusCode::Ok);
        assert_eq!(
            unsafe { acacia_tilemap_get_tile(entity, 0, 0, &mut tile) },
            StatusCode::Ok
        );
        assert_eq!(tile, -1);

        // Out-of-bounds coordinates and unknown ids are rejected up front.
        assert_eq!(
            acacia_tilemap_set_tile(entity, 2, 0, 0),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            unsafe { acacia_tilemap_get_tile(entity, -1, 0, &mut tile) },
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_tilemap_set_tile(entity, 0, 0, 2),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_tilemap_set_tile(entity, 0, 0, -2),
            StatusCode::InvalidArgument
        );

        clear_world_ptr();
    }

    #[test]
    fn set_tile_requires_loaded_tileset_only_for_real_ids() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let bare = Handle::<Tileset>::new(AssetId::new());
        let entity = spawn_tilemap(bare, UVec2::new(1, 1), vec![Some(0)]);

        assert_eq!(
            acacia_tilemap_set_tile(entity, 0, 0, 0),
            StatusCode::InvalidArgument
        );
        // Clearing needs no id validation, so it works without the asset.
        assert_eq!(acacia_tilemap_set_tile(entity, 0, 0, -1), StatusCode::Ok);

        let mut tile = 0i32;
        assert_eq!(
            unsafe { acacia_tilemap_get_tile(entity, 0, 0, &mut tile) },
            StatusCode::Ok
        );
        assert_eq!(tile, -1);

        clear_world_ptr();
    }

    #[test]
    fn collision_queries_read_the_tileset_defs() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let tileset = loaded_tileset_handle(UVec2::new(16, 16), vec![solid_def(), open_def()]);
        let entity = spawn_tilemap(
            tileset,
            UVec2::new(2, 2),
            vec![Some(0), Some(1), None, None],
        );

        let mut has = u8::MAX;
        assert_eq!(
            unsafe { acacia_tilemap_cell_has_collision(entity, 0, 0, &mut has) },
            StatusCode::Ok
        );
        assert_eq!(has, 1);
        assert_eq!(
            unsafe { acacia_tilemap_cell_has_collision(entity, 1, 0, &mut has) },
            StatusCode::Ok
        );
        assert_eq!(has, 0);
        assert_eq!(
            unsafe { acacia_tilemap_cell_has_collision(entity, 0, 1, &mut has) },
            StatusCode::Ok
        );
        assert_eq!(has, 0);
        assert_eq!(
            unsafe { acacia_tilemap_cell_has_collision(entity, 5, 0, &mut has) },
            StatusCode::InvalidArgument
        );

        assert_eq!(
            unsafe { acacia_tilemap_tile_has_collision(entity, 0, &mut has) },
            StatusCode::Ok
        );
        assert_eq!(has, 1);
        assert_eq!(
            unsafe { acacia_tilemap_tile_has_collision(entity, 1, &mut has) },
            StatusCode::Ok
        );
        assert_eq!(has, 0);
        assert_eq!(
            unsafe { acacia_tilemap_tile_has_collision(entity, 5, &mut has) },
            StatusCode::InvalidArgument
        );

        clear_world_ptr();
    }

    #[test]
    fn tile_property_lookups_enforce_exact_types() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let mut def = open_def();
        def.properties.insert("solid".into(), true.into());
        def.properties.insert("damage".into(), 7i64.into());
        def.properties.insert("speed".into(), 0.5f64.into());
        let tileset = loaded_tileset_handle(UVec2::new(16, 16), vec![def]);
        let entity = spawn_tilemap(tileset, UVec2::new(1, 1), vec![Some(0)]);

        let (mut found, mut b, mut i, mut f) = (u8::MAX, u8::MAX, 0i64, 0f64);
        let key = "solid";
        assert_eq!(
            unsafe {
                acacia_tilemap_tile_property_bool(
                    entity,
                    0,
                    key.as_ptr(),
                    key.len() as i32,
                    &mut b,
                    &mut found,
                )
            },
            StatusCode::Ok
        );
        assert_eq!((found, b), (1, 1));

        let key = "damage";
        assert_eq!(
            unsafe {
                acacia_tilemap_tile_property_i64(
                    entity,
                    0,
                    key.as_ptr(),
                    key.len() as i32,
                    &mut i,
                    &mut found,
                )
            },
            StatusCode::Ok
        );
        assert_eq!((found, i), (1, 7));

        let key = "speed";
        assert_eq!(
            unsafe {
                acacia_tilemap_tile_property_f64(
                    entity,
                    0,
                    key.as_ptr(),
                    key.len() as i32,
                    &mut f,
                    &mut found,
                )
            },
            StatusCode::Ok
        );
        assert_eq!(found, 1);
        assert_eq!(f, 0.5);

        // Missing key and type mismatch both report not-found, still Ok.
        let key = "absent";
        assert_eq!(
            unsafe {
                acacia_tilemap_tile_property_bool(
                    entity,
                    0,
                    key.as_ptr(),
                    key.len() as i32,
                    &mut b,
                    &mut found,
                )
            },
            StatusCode::Ok
        );
        assert_eq!(found, 0);
        let key = "damage";
        assert_eq!(
            unsafe {
                acacia_tilemap_tile_property_f64(
                    entity,
                    0,
                    key.as_ptr(),
                    key.len() as i32,
                    &mut f,
                    &mut found,
                )
            },
            StatusCode::Ok
        );
        assert_eq!(found, 0);

        // Out-of-range tile ids are an error, not a not-found.
        let key = "solid";
        assert_eq!(
            unsafe {
                acacia_tilemap_tile_property_bool(
                    entity,
                    3,
                    key.as_ptr(),
                    key.len() as i32,
                    &mut b,
                    &mut found,
                )
            },
            StatusCode::InvalidArgument
        );

        clear_world_ptr();
    }

    #[test]
    fn tile_property_string_probes_then_copies() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let mut def = open_def();
        def.properties.insert("kind".into(), "lava".into());
        let tileset = loaded_tileset_handle(UVec2::new(16, 16), vec![def]);
        let entity = spawn_tilemap(tileset, UVec2::new(1, 1), vec![Some(0)]);

        let key = "kind";
        let (mut len, mut found) = (0i32, u8::MAX);
        assert_eq!(
            unsafe {
                acacia_tilemap_tile_property_string(
                    entity,
                    0,
                    key.as_ptr(),
                    key.len() as i32,
                    std::ptr::null_mut(),
                    0,
                    &mut len,
                    &mut found,
                )
            },
            StatusCode::Ok
        );
        assert_eq!((len, found), (4, 1));

        // Too-small buffer: length still reported, bytes untouched.
        let mut small = [0xAAu8; 2];
        assert_eq!(
            unsafe {
                acacia_tilemap_tile_property_string(
                    entity,
                    0,
                    key.as_ptr(),
                    key.len() as i32,
                    small.as_mut_ptr(),
                    small.len() as i32,
                    &mut len,
                    &mut found,
                )
            },
            StatusCode::Ok
        );
        assert_eq!((len, found), (4, 1));
        assert_eq!(small, [0xAA, 0xAA]);

        let mut buf = [0u8; 4];
        assert_eq!(
            unsafe {
                acacia_tilemap_tile_property_string(
                    entity,
                    0,
                    key.as_ptr(),
                    key.len() as i32,
                    buf.as_mut_ptr(),
                    buf.len() as i32,
                    &mut len,
                    &mut found,
                )
            },
            StatusCode::Ok
        );
        assert_eq!((len, found), (4, 1));
        assert_eq!(&buf, b"lava");

        let key = "absent";
        assert_eq!(
            unsafe {
                acacia_tilemap_tile_property_string(
                    entity,
                    0,
                    key.as_ptr(),
                    key.len() as i32,
                    buf.as_mut_ptr(),
                    buf.len() as i32,
                    &mut len,
                    &mut found,
                )
            },
            StatusCode::Ok
        );
        assert_eq!((len, found), (0, 0));

        clear_world_ptr();
    }

    #[test]
    fn world_round_trips_cells_in_both_projections() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let tileset = loaded_tileset_handle(UVec2::new(64, 32), vec![open_def()]);
        let entity = spawn_tilemap(tileset, UVec2::new(4, 4), vec![None; 16]);
        let e = acacia_core::Entity::from(entity);
        with_world_mut(|w| {
            let mut transform = GlobalTransform2D::identity();
            transform.position = Vec2::new(3.0, -1.5);
            w.add_component(e, transform);
        });

        for projection in [Projection::Orthogonal, Projection::Isometric] {
            with_world_mut(|w| {
                w.get_component_mut::<Tilemap>(e)
                    .expect("tilemap present")
                    .projection = projection;
            });
            for (cx, cy) in [(0, 0), (3, 1), (-2, 4)] {
                let mut centre = FfiVec2 { x: 0.0, y: 0.0 };
                assert_eq!(
                    unsafe { acacia_tilemap_tile_to_world(entity, cx, cy, &mut centre) },
                    StatusCode::Ok
                );
                let (mut out_x, mut out_y) = (i32::MIN, i32::MIN);
                assert_eq!(
                    unsafe { acacia_tilemap_world_to_tile(entity, centre, &mut out_x, &mut out_y) },
                    StatusCode::Ok
                );
                assert_eq!((out_x, out_y), (cx, cy), "{projection:?}");
            }
        }

        // Orthogonal origin is cell (0, 0)'s min corner: with 64x32 px tiles
        // at the default 100 ppu the centre of (0, 0) sits half a tile in.
        with_world_mut(|w| {
            w.get_component_mut::<Tilemap>(e)
                .expect("tilemap present")
                .projection = Projection::Orthogonal;
        });
        let mut centre = FfiVec2 { x: 0.0, y: 0.0 };
        assert_eq!(
            unsafe { acacia_tilemap_tile_to_world(entity, 0, 0, &mut centre) },
            StatusCode::Ok
        );
        assert_eq!((centre.x, centre.y), (3.0 + 0.32, -1.5 + 0.16));

        clear_world_ptr();
    }

    #[test]
    fn coordinate_conversion_requires_global_transform() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let tileset = loaded_tileset_handle(UVec2::new(16, 16), vec![open_def()]);
        let entity = spawn_tilemap(tileset, UVec2::new(1, 1), vec![None]);

        let (mut out_x, mut out_y) = (0i32, 0i32);
        assert_eq!(
            unsafe {
                acacia_tilemap_world_to_tile(
                    entity,
                    FfiVec2 { x: 0.0, y: 0.0 },
                    &mut out_x,
                    &mut out_y,
                )
            },
            StatusCode::MissingRequiredComponent
        );

        clear_world_ptr();
    }

    #[test]
    fn deferred_set_tile_overlays_reads_and_flushes() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let tileset = loaded_tileset_handle(UVec2::new(16, 16), vec![solid_def(), open_def()]);
        let entity = spawn_tilemap(tileset, UVec2::new(1, 1), vec![Some(1)]);
        let e = acacia_core::Entity::from(entity);

        enter_deferred();
        begin_script_overlay();

        assert_eq!(acacia_tilemap_set_tile(entity, 0, 0, 0), StatusCode::Ok);

        // Bad writes are still rejected at call time in deferred mode.
        assert_eq!(
            acacia_tilemap_set_tile(entity, 1, 0, 0),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_tilemap_set_tile(entity, 0, 0, 9),
            StatusCode::InvalidArgument
        );

        // The calling script reads its own pending write...
        let mut tile = 0i32;
        assert_eq!(
            unsafe { acacia_tilemap_get_tile(entity, 0, 0, &mut tile) },
            StatusCode::Ok
        );
        assert_eq!(tile, 0);
        let mut has = u8::MAX;
        assert_eq!(
            unsafe { acacia_tilemap_cell_has_collision(entity, 0, 0, &mut has) },
            StatusCode::Ok
        );
        assert_eq!(has, 1);

        // ...while the live component is untouched until the flush.
        let live = world.get_component::<Tilemap>(e).expect("tilemap present");
        assert_eq!(live.get_tile(0, 0), Some(1));

        end_script_overlay();
        assert!(
            acacia_scripting_core::script_commands::overlay_get_tilemap_tile(e, 0, 0).is_none(),
            "overlay must be cleared after the script scope"
        );

        exit_deferred();
        crate::domain_commands::flush_domain_commands(&mut world);

        let live = world.get_component::<Tilemap>(e).expect("tilemap present");
        assert_eq!(live.get_tile(0, 0), Some(0));

        clear_world_ptr();
        reset_dispatch_state();
    }
}
