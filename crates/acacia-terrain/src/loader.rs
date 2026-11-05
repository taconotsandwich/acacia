//! Strict v1 loader for `*.acaciadata/` terrain directories.

use std::path::Path;

use acacia_core::AssetId;
use acacia_image::Texture;
use acacia_loader::Handle;
use acacia_loader::error::AssetError;
use glam::{UVec2, Vec2};
use uuid::Uuid;

use crate::MAX_RESOLUTION;
use crate::data::TerrainData;
use crate::hole_mask::HOLE_SENTINEL_HEIGHT;
use crate::layer::TerrainLayer;
use crate::stored::{
    StoredPhysicsSection, StoredTerrainData, StoredTerrainHeader, StoredTerrainLayer,
};
use crate::{MAX_GRID_AXIS, is_power_of_two_plus_one_resolution};

/// File-name suffix that marks a directory as a terrain composite
/// asset (spec §9.1).
pub const ACACIA_TERRAIN_DIR_SUFFIX: &str = ".acaciadata";

/// Base name of the TOML header file inside a `.acaciadata/`
/// directory.
pub const ACACIA_TERRAIN_HEADER_FILE: &str = "terrain.toml";

/// Sub-directory name (relative to the directory composite root) that
/// holds per-tile binary `*.terrain-tile` blobs.
pub const ACACIA_TERRAIN_TILES_DIR: &str = "tiles";

/// File-name stem used as the per-tile blob prefix inside
/// [`ACACIA_TERRAIN_TILES_DIR`].
pub const ACACIA_TERRAIN_TILE_STEM: &str = "tile";

/// Loads the sole v1 `*.acaciadata/` terrain representation.
pub struct TerrainDirectoryLoader;

impl TerrainDirectoryLoader {
    /// Load a `.acaciadata/` directory composite (spec §9).
    ///
    /// `path` must end with [`ACACIA_TERRAIN_DIR_SUFFIX`] and be a
    /// directory containing [`ACACIA_TERRAIN_HEADER_FILE`]. The
    /// returned [`TerrainData`] carries:
    ///
    /// - `tile_path_prefix` = `<dir>/tiles/tile`, so
    ///   [`TerrainData::tile_asset_key`] resolves tile `(x, y)` to
    ///   `<dir>/tiles/tile-x{X}-y{Y}.terrain-tile`.
    /// - `layers[i]` with handles built from deterministic v5 UUIDs
    ///   hashed over each absolute texture path — re-loading the
    ///   same directory produces stable [`acacia_core::AssetId`]s
    ///   for the eviction pool and the C# handle cache.
    ///
    /// Missing `tiles/` and `layers/` subdirectories are tolerated;
    /// the header still loads and downstream streaming/upload fails
    /// later with a clear "not found" if it actually opens the files.
    /// This keeps authoring iteration fast for an in-progress terrain.
    ///
    /// Errors:
    /// - `path` doesn't end with `.acaciadata` or isn't a
    ///   directory → [`AssetError::NotFound`].
    /// - `terrain.toml` is missing → [`AssetError::NotFound`].
    /// - `terrain.toml` is unreadable → [`AssetError::Io`].
    /// - TOML parsing or any header/layer validator fails →
    ///   [`AssetError::Deserialize`].
    pub fn load_directory(path: &Path) -> Result<TerrainData, AssetError> {
        let is_terrain_dir = path
            .file_name()
            .and_then(|s| s.to_str())
            .map(|s| s.ends_with(ACACIA_TERRAIN_DIR_SUFFIX))
            .unwrap_or(false);
        if !is_terrain_dir {
            return Err(AssetError::NotFound(format!(
                "directory composite path must end with `{ACACIA_TERRAIN_DIR_SUFFIX}`, got {}",
                path.display(),
            )));
        }
        let metadata = std::fs::metadata(path)
            .map_err(|e| AssetError::NotFound(format!("cannot stat `{}`: {e}", path.display())))?;
        if !metadata.is_dir() {
            return Err(AssetError::NotFound(format!(
                "directory composite path is not a directory: {}",
                path.display(),
            )));
        }

        let toml_path = path.join(ACACIA_TERRAIN_HEADER_FILE);
        let text = std::fs::read_to_string(&toml_path).map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => AssetError::NotFound(format!(
                "missing `{ACACIA_TERRAIN_HEADER_FILE}` in {}",
                path.display(),
            )),
            _ => AssetError::Io(e),
        })?;

        let stored: StoredTerrainData =
            toml::from_str(&text).map_err(|e| AssetError::Deserialize(e.to_string()))?;

        if stored.layers.len() > TerrainData::MAX_LAYERS {
            return Err(AssetError::Deserialize(format!(
                "terrain has {} layers, exceeds MAX_LAYERS={}",
                stored.layers.len(),
                TerrainData::MAX_LAYERS,
            )));
        }
        validate_header(&stored.terrain)?;
        validate_physics(&stored.physics)?;
        for (idx, layer) in stored.layers.iter().enumerate() {
            validate_layer(layer, idx)?;
        }

        let header = stored.terrain;
        let tile_prefix_path = path
            .join(ACACIA_TERRAIN_TILES_DIR)
            .join(ACACIA_TERRAIN_TILE_STEM);
        let tile_path_prefix = tile_prefix_path.to_string_lossy().into_owned();

        let physics = stored.physics;
        let layers_dir = path.to_path_buf();
        let layers = stored
            .layers
            .into_iter()
            .map(|layer| resolve_directory_layer(layer, &layers_dir))
            .collect();

        Ok(TerrainData {
            grid_size: UVec2::new(header.grid_size[0], header.grid_size[1]),
            tile_world_size: header.tile_world_size,
            height_range: (header.height_range[0], header.height_range[1]),
            heightmap_resolution: header.heightmap_resolution,
            splatmap_resolution: header.splatmap_resolution,
            layers,
            heightmap_format: header.heightmap_format,
            collision_resolution: header.collision_resolution,
            friction: physics.friction,
            restitution: physics.restitution,
            collision_groups_membership: physics.collision_groups_membership,
            collision_groups_filter: physics.collision_groups_filter,
            tile_path_prefix,
        })
    }
}

/// Reject TOML inputs that would be parseable but produce a degenerate
/// terrain (zero / NaN / inverted dimensions). Without these the loader
/// would happily emit a [`TerrainData`] whose downstream consumers
/// divide by zero (tile-distance), allocate gigabytes (clipmap), or
/// produce an inverted R16Unorm height mapping.
fn validate_header(header: &StoredTerrainHeader) -> Result<(), AssetError> {
    fn fail(reason: impl Into<String>) -> AssetError {
        AssetError::Deserialize(reason.into())
    }

    if header.grid_size[0] == 0 || header.grid_size[1] == 0 {
        return Err(fail(format!(
            "grid_size must be non-zero, got [{}, {}]",
            header.grid_size[0], header.grid_size[1]
        )));
    }
    if header.grid_size[0] > MAX_GRID_AXIS || header.grid_size[1] > MAX_GRID_AXIS {
        return Err(fail(format!(
            "grid_size must be at most {MAX_GRID_AXIS} per axis, got [{}, {}]",
            header.grid_size[0], header.grid_size[1]
        )));
    }
    if !(header.tile_world_size.is_finite() && header.tile_world_size > 0.0) {
        return Err(fail(format!(
            "tile_world_size must be finite and positive, got {}",
            header.tile_world_size
        )));
    }
    for (label, res) in [
        ("heightmap_resolution", header.heightmap_resolution),
        ("splatmap_resolution", header.splatmap_resolution),
    ] {
        if res == 0 || res > MAX_RESOLUTION {
            return Err(fail(format!(
                "{label} must be in 1..={MAX_RESOLUTION}, got {res}",
            )));
        }
    }
    if !is_power_of_two_plus_one_resolution(header.heightmap_resolution) {
        return Err(fail(format!(
            "heightmap_resolution must be a power of two plus one, got {}",
            header.heightmap_resolution
        )));
    }
    // `collision_resolution = 0` means "auto" — the physics layer
    // resolves it at collider-build time. Any positive value must
    // stay within the same `1..=MAX_RESOLUTION` envelope as the
    // heightmap (the physics layer further clamps it down to the
    // source heightmap resolution at runtime so the collider never
    // oversamples).
    if header.collision_resolution > MAX_RESOLUTION {
        return Err(fail(format!(
            "collision_resolution must be 0 (auto) or in 1..={MAX_RESOLUTION}, got {}",
            header.collision_resolution
        )));
    }
    let (min_h, max_h) = (header.height_range[0], header.height_range[1]);
    if !(min_h.is_finite() && max_h.is_finite()) {
        return Err(fail(format!(
            "height_range must be finite, got [{min_h}, {max_h}]",
        )));
    }
    if min_h >= max_h {
        return Err(fail(format!(
            "height_range min must be < max, got [{min_h}, {max_h}]",
        )));
    }
    if min_h == HOLE_SENTINEL_HEIGHT {
        return Err(fail(format!(
            "height_range min must not equal the terrain hole sentinel ({HOLE_SENTINEL_HEIGHT})",
        )));
    }
    Ok(())
}

/// Reject `[physics]` configurations that would be parseable but
/// produce a degenerate Rapier collider material — negative or
/// non-finite friction/restitution. Bitmask fields are unconditionally
/// valid (every `u32` is a legal collision-group mask).
fn validate_physics(physics: &StoredPhysicsSection) -> Result<(), AssetError> {
    fn fail(reason: impl Into<String>) -> AssetError {
        AssetError::Deserialize(reason.into())
    }

    if !(physics.friction.is_finite() && physics.friction >= 0.0) {
        return Err(fail(format!(
            "[physics].friction must be finite and non-negative, got {}",
            physics.friction,
        )));
    }
    if !(physics.restitution.is_finite() && (0.0..=1.0).contains(&physics.restitution)) {
        return Err(fail(format!(
            "[physics].restitution must be finite in [0.0, 1.0], got {}",
            physics.restitution,
        )));
    }
    Ok(())
}

fn validate_layer(layer: &StoredTerrainLayer, idx: usize) -> Result<(), AssetError> {
    fn fail(reason: impl Into<String>) -> AssetError {
        AssetError::Deserialize(reason.into())
    }

    if !(layer.roughness.is_finite() && (0.0..=1.0).contains(&layer.roughness)) {
        return Err(fail(format!(
            "layer[{idx}].roughness must be finite in [0.0, 1.0], got {}",
            layer.roughness
        )));
    }
    if !(layer.height_scale.is_finite() && (0.0..=1.0).contains(&layer.height_scale)) {
        return Err(fail(format!(
            "layer[{idx}].height_scale must be finite in [0.0, 1.0], got {}",
            layer.height_scale
        )));
    }
    for (axis_idx, axis) in ["tiling.x", "tiling.y"].iter().enumerate() {
        let value = layer.tiling[axis_idx];
        if !(value.is_finite() && value > 0.0) {
            return Err(fail(format!(
                "layer[{idx}].{axis} must be finite and positive, got {value}",
            )));
        }
    }
    for (field, path) in [
        ("albedo", Some(layer.albedo.as_str())),
        ("normal", layer.normal.as_deref()),
        ("roughness_map", layer.roughness_map.as_deref()),
        ("height_map", layer.height_map.as_deref()),
    ] {
        let Some(path) = path else { continue };
        if path.is_empty() {
            return Err(fail(format!(
                "layer[{idx}].{field} must be a non-empty relative path",
            )));
        }
        if path.contains('\\') {
            return Err(fail(format!(
                "layer[{idx}].{field} must use forward slashes, got `{path}`",
            )));
        }
    }
    Ok(())
}

/// Translate a path-based authoring layer to the runtime
/// [`TerrainLayer`] by hashing each absolute texture path to a
/// deterministic v5 [`AssetId`].
///
/// The id-from-path scheme mirrors `acacia-asset`'s
/// `AssetKey::deterministic_id` so two loads of the same directory
/// produce the same handle — important for the eviction pool,
/// hot-reload identity, and the C# wrapper that caches handles by id.
fn resolve_directory_layer(stored: StoredTerrainLayer, dir: &Path) -> TerrainLayer {
    fn handle_for(dir: &Path, relative: &str) -> Handle<Texture> {
        let absolute = dir.join(relative);
        let name = format!("acacia-terrain://{}", absolute.to_string_lossy());
        let uuid = Uuid::new_v5(&Uuid::NAMESPACE_URL, name.as_bytes());
        Handle::<Texture>::new(AssetId::from_uuid(uuid))
    }

    TerrainLayer {
        name: stored.name,
        albedo: handle_for(dir, &stored.albedo),
        normal: stored.normal.as_deref().map(|p| handle_for(dir, p)),
        roughness: stored.roughness,
        roughness_map: stored.roughness_map.as_deref().map(|p| handle_for(dir, p)),
        tiling: Vec2::new(stored.tiling[0], stored.tiling[1]),
        height_scale: stored.height_scale,
        height_map: stored.height_map.as_deref().map(|p| handle_for(dir, p)),
    }
}
