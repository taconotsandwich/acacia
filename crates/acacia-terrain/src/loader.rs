//! [`AssetLoader`] that produces [`TerrainData`] from a `terrain.toml`
//! source file.
//!
//! Mirrors the `acacia-tilemap::TilesetLoader` pattern: deserialise the
//! TOML into the [`StoredTerrainData`] descriptor, validate header and
//! layer ranges, record each layer's texture `AssetId` via
//! [`LoadContext::add_dependency`], and wrap each id in a typed
//! [`Handle`]. The runtime [`TerrainData`] and [`TerrainLayer`] are
//! then constructed from the resolved handles.
//!
//! Two source shapes are supported:
//!
//! - **Single-file `*.terrain`** — TOML descriptor where every layer
//!   carries a pre-resolved [`AssetId`] UUID. Loaded through the
//!   standard [`AssetLoader::load`] byte interface.
//! - **Directory `*.acaciadata/`** — composite asset (spec §9)
//!   where `terrain.toml` references layer textures by relative path
//!   and `tiles/*.terrain-tile` blobs live alongside. Loaded through
//!   [`TerrainDataLoader::load_directory`] because the `AssetLoader`
//!   trait only sees raw bytes.
//!
//! Validation runs BEFORE any dependency is recorded on
//! [`LoadContext`], so a load that fails partway through a multi-layer
//! file does not leak texture dependencies into the catalog. The
//! `validation_runs_before_dependency_recording_on_layer_error` test
//! pins this invariant.

use std::path::Path;

use acacia_core::AssetId;
use acacia_image::Image;
use acacia_loader::error::AssetError;
use acacia_loader::loader::{AssetLoader, LoadContext};
use acacia_loader::Handle;
use glam::{UVec2, Vec2};
use uuid::Uuid;

use crate::data::TerrainData;
use crate::hole_mask::HOLE_SENTINEL_HEIGHT;
use crate::layer::TerrainLayer;
use crate::stored::{
    StoredDirectoryTerrainData, StoredDirectoryTerrainLayer, StoredPhysicsSection,
    StoredTerrainData, StoredTerrainHeader, StoredTerrainLayer,
};
use crate::tile_loader::MAX_RESOLUTION;
use crate::{is_power_of_two_plus_one_resolution, MAX_GRID_AXIS};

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

/// Loads `*.terrain` TOML files into [`TerrainData`].
///
/// # Examples
///
/// ```
/// use acacia_core::AssetId;
/// use acacia_loader::loader::{AssetLoader, LoadContext};
/// use acacia_terrain::TerrainDataLoader;
///
/// let albedo = AssetId::new();
/// let toml = format!(
///     r#"
/// [terrain]
/// grid_size = [4, 4]
/// tile_world_size = 256.0
/// height_range = [-50.0, 500.0]
/// heightmap_resolution = 513
/// heightmap_format = "R16Unorm"
/// splatmap_resolution = 513
///
/// [[layers]]
/// name = "Grass"
/// albedo = "{albedo}"
/// roughness = 0.8
/// tiling = [8.0, 8.0]
/// height_scale = 0.3
/// "#
/// );
/// let mut ctx = LoadContext::new(AssetId::new());
/// let data = TerrainDataLoader.load(toml.as_bytes(), &mut ctx).unwrap();
/// assert_eq!(data.layers.len(), 1);
/// assert_eq!(ctx.dependencies, vec![albedo]);
/// ```
pub struct TerrainDataLoader;

impl AssetLoader for TerrainDataLoader {
    type Asset = TerrainData;

    fn load(&self, bytes: &[u8], ctx: &mut LoadContext) -> Result<TerrainData, AssetError> {
        let text =
            std::str::from_utf8(bytes).map_err(|e| AssetError::Deserialize(e.to_string()))?;
        let stored: StoredTerrainData =
            toml::from_str(text).map_err(|e| AssetError::Deserialize(e.to_string()))?;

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
        let physics = stored.physics;
        let layers = stored
            .layers
            .into_iter()
            .map(|layer| resolve_layer(layer, ctx))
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
            tile_path_prefix: header.tile_path_prefix,
        })
    }

    fn extensions(&self) -> &[&str] {
        &["terrain"]
    }
}

impl TerrainDataLoader {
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

        let stored: StoredDirectoryTerrainData =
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
            validate_directory_layer(layer, idx)?;
        }

        let mut header = stored.terrain;
        // The on-disk `tile_path_prefix` is ignored for directory
        // composites — the convention is hard-wired to
        // `<dir>/tiles/tile` so the streaming-system asset key
        // builder lands on `<dir>/tiles/tile-x{X}-y{Y}.terrain-tile`.
        let tile_prefix_path = path
            .join(ACACIA_TERRAIN_TILES_DIR)
            .join(ACACIA_TERRAIN_TILE_STEM);
        header.tile_path_prefix = tile_prefix_path.to_string_lossy().into_owned();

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
            tile_path_prefix: header.tile_path_prefix,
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
    Ok(())
}

/// Same validators as [`validate_layer`] but against the path-based
/// [`StoredDirectoryTerrainLayer`]. The numeric fields are identical;
/// the only extra check is that the relative paths use forward
/// slashes (TOML is platform-neutral, so authoring a Windows-style
/// `layers\grass\albedo.png` would silently work on Windows but
/// break the round-trip on every other host).
fn validate_directory_layer(
    layer: &StoredDirectoryTerrainLayer,
    idx: usize,
) -> Result<(), AssetError> {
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
fn resolve_directory_layer(stored: StoredDirectoryTerrainLayer, dir: &Path) -> TerrainLayer {
    fn handle_for(dir: &Path, relative: &str) -> Handle<Image> {
        let absolute = dir.join(relative);
        let name = format!("acacia-terrain://{}", absolute.to_string_lossy());
        let uuid = Uuid::new_v5(&Uuid::NAMESPACE_URL, name.as_bytes());
        Handle::<Image>::new(AssetId::from_uuid(uuid))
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

fn resolve_layer(stored: StoredTerrainLayer, ctx: &mut LoadContext) -> TerrainLayer {
    ctx.add_dependency(stored.albedo);
    let albedo = Handle::<Image>::new(stored.albedo);

    let normal = stored.normal.map(|id| {
        ctx.add_dependency(id);
        Handle::<Image>::new(id)
    });
    let roughness_map = stored.roughness_map.map(|id| {
        ctx.add_dependency(id);
        Handle::<Image>::new(id)
    });
    let height_map = stored.height_map.map(|id| {
        ctx.add_dependency(id);
        Handle::<Image>::new(id)
    });

    TerrainLayer {
        name: stored.name,
        albedo,
        normal,
        roughness: stored.roughness,
        roughness_map,
        tiling: Vec2::new(stored.tiling[0], stored.tiling[1]),
        height_scale: stored.height_scale,
        height_map,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_core::AssetId;

    use crate::data::HeightmapFormat;
    use crate::stored::StoredTerrainHeader;

    fn header_fixture() -> StoredTerrainHeader {
        StoredTerrainHeader {
            grid_size: [4, 4],
            tile_world_size: 256.0,
            height_range: [-50.0, 500.0],
            heightmap_resolution: 513,
            heightmap_format: HeightmapFormat::R16Unorm,
            splatmap_resolution: 513,
            collision_resolution: 0,
            tile_path_prefix: String::new(),
        }
    }

    fn physics_fixture() -> crate::stored::StoredPhysicsSection {
        crate::stored::StoredPhysicsSection::default()
    }

    fn layer_fixture(albedo: AssetId, normal: Option<AssetId>) -> StoredTerrainLayer {
        StoredTerrainLayer {
            name: "Grass".to_string(),
            albedo,
            normal,
            roughness: 0.8,
            roughness_map: None,
            tiling: [8.0, 8.0],
            height_scale: 0.3,
            height_map: None,
        }
    }

    fn serialise(stored: &StoredTerrainData) -> Vec<u8> {
        toml::to_string(stored).expect("serialize").into_bytes()
    }

    #[test]
    fn loader_resolves_layer_handles_and_records_dependencies() {
        let albedo_id = AssetId::new();
        let normal_id = AssetId::new();
        let stored = StoredTerrainData {
            terrain: header_fixture(),
            layers: vec![layer_fixture(albedo_id, Some(normal_id))],
            physics: physics_fixture(),
        };
        let bytes = serialise(&stored);

        let mut ctx = LoadContext::new(AssetId::new());
        let data = TerrainDataLoader
            .load(&bytes, &mut ctx)
            .expect("load terrain");

        assert_eq!(data.grid_size, UVec2::new(4, 4));
        assert_eq!(data.tile_world_size, 256.0);
        assert_eq!(data.heightmap_format, HeightmapFormat::R16Unorm);
        assert_eq!(data.layers.len(), 1);
        assert_eq!(data.layers[0].albedo.id(), albedo_id);
        assert_eq!(data.layers[0].normal.as_ref().unwrap().id(), normal_id);
        // Both texture ids must be recorded as dependencies so the loader
        // catalog walks them in turn.
        assert!(ctx.dependencies.contains(&albedo_id));
        assert!(ctx.dependencies.contains(&normal_id));
        assert_eq!(ctx.dependencies.len(), 2);
    }

    #[test]
    fn loader_handles_zero_layers() {
        let stored = StoredTerrainData {
            terrain: header_fixture(),
            layers: Vec::new(),
            physics: physics_fixture(),
        };
        let bytes = serialise(&stored);
        let mut ctx = LoadContext::new(AssetId::new());
        let data = TerrainDataLoader.load(&bytes, &mut ctx).expect("load");
        assert!(data.layers.is_empty());
        assert!(ctx.dependencies.is_empty());
    }

    #[test]
    fn loader_records_dependency_for_each_optional_texture() {
        let albedo = AssetId::new();
        let normal = AssetId::new();
        let rough = AssetId::new();
        let height = AssetId::new();
        let mut layer = layer_fixture(albedo, Some(normal));
        layer.roughness_map = Some(rough);
        layer.height_map = Some(height);

        let stored = StoredTerrainData {
            terrain: header_fixture(),
            layers: vec![layer],
            physics: physics_fixture(),
        };
        let bytes = serialise(&stored);

        let mut ctx = LoadContext::new(AssetId::new());
        let data = TerrainDataLoader.load(&bytes, &mut ctx).expect("load");
        assert_eq!(data.layers[0].roughness_map.as_ref().unwrap().id(), rough);
        assert_eq!(data.layers[0].height_map.as_ref().unwrap().id(), height);
        // Four optional textures = four dependencies.
        assert_eq!(ctx.dependencies.len(), 4);
    }

    #[test]
    fn loader_rejects_layer_count_above_max() {
        let mut layers = Vec::new();
        for _ in 0..(TerrainData::MAX_LAYERS + 1) {
            layers.push(layer_fixture(AssetId::new(), None));
        }
        let stored = StoredTerrainData {
            terrain: header_fixture(),
            layers,
            physics: physics_fixture(),
        };
        let bytes = serialise(&stored);
        let mut ctx = LoadContext::new(AssetId::new());
        let err = TerrainDataLoader
            .load(&bytes, &mut ctx)
            .expect_err("over-MAX layers must fail");
        assert!(matches!(err, AssetError::Deserialize(_)));
    }

    #[test]
    fn loader_rejects_non_utf8_bytes() {
        let mut ctx = LoadContext::new(AssetId::new());
        let err = TerrainDataLoader
            .load(&[0xff, 0xfe, 0xfd], &mut ctx)
            .expect_err("non-utf8 must fail");
        assert!(matches!(err, AssetError::Deserialize(_)));
    }

    #[test]
    fn loader_rejects_malformed_toml() {
        let mut ctx = LoadContext::new(AssetId::new());
        let err = TerrainDataLoader
            .load(b"this = is = not = valid", &mut ctx)
            .expect_err("malformed toml must fail");
        assert!(matches!(err, AssetError::Deserialize(_)));
    }

    #[test]
    fn loader_rejects_valid_toml_missing_required_fields() {
        // Parses as TOML but is missing the entire `[terrain]` block.
        let mut ctx = LoadContext::new(AssetId::new());
        let err = TerrainDataLoader
            .load(b"layers = []\n", &mut ctx)
            .expect_err("missing required fields must fail");
        assert!(matches!(err, AssetError::Deserialize(_)));
    }

    #[test]
    fn loader_advertises_terrain_extension() {
        assert_eq!(TerrainDataLoader.extensions(), &["terrain"]);
    }

    // -----------------------------------------------------------------
    // Adversarial coverage: gaps surfaced by the slice-2 post-audit.
    // Every validation branch in `validate_header` / `validate_layer`
    // gets its own failing fixture so a future refactor of the
    // validator cannot silently regress these.
    // -----------------------------------------------------------------

    fn load(stored: &StoredTerrainData) -> Result<TerrainData, AssetError> {
        let bytes = serialise(stored);
        let mut ctx = LoadContext::new(AssetId::new());
        TerrainDataLoader.load(&bytes, &mut ctx)
    }

    #[test]
    fn loader_rejects_zero_grid_size() {
        let mut header = header_fixture();
        header.grid_size = [0, 4];
        let err = load(&StoredTerrainData {
            terrain: header,
            layers: Vec::new(),
            physics: physics_fixture(),
        })
        .expect_err("zero grid_size must fail");
        assert!(matches!(err, AssetError::Deserialize(_)));
    }

    #[test]
    fn loader_rejects_oversized_grid_axis() {
        // Without this cap, spawn_tiles_for_terrain would allocate
        // billions of entities (Adversarial Finding #1).
        let mut header = header_fixture();
        header.grid_size = [crate::MAX_GRID_AXIS + 1, 4];
        let err = load(&StoredTerrainData {
            terrain: header,
            layers: Vec::new(),
            physics: physics_fixture(),
        })
        .expect_err("over-MAX grid_size must fail");
        assert!(matches!(err, AssetError::Deserialize(_)));

        let mut header = header_fixture();
        header.grid_size = [4, crate::MAX_GRID_AXIS + 1];
        let err = load(&StoredTerrainData {
            terrain: header,
            layers: Vec::new(),
            physics: physics_fixture(),
        })
        .expect_err("over-MAX grid_size must fail");
        assert!(matches!(err, AssetError::Deserialize(_)));
    }

    #[test]
    fn loader_accepts_grid_size_at_exact_cap() {
        let mut header = header_fixture();
        header.grid_size = [crate::MAX_GRID_AXIS, crate::MAX_GRID_AXIS];
        let result = load(&StoredTerrainData {
            terrain: header,
            layers: Vec::new(),
            physics: physics_fixture(),
        });
        assert!(result.is_ok(), "grid_size at cap must accept: {result:?}");
    }

    #[test]
    fn loader_rejects_non_positive_tile_world_size() {
        for bad in [0.0_f32, -1.0, f32::NAN, f32::INFINITY] {
            let mut header = header_fixture();
            header.tile_world_size = bad;
            let result = load(&StoredTerrainData {
                terrain: header,
                layers: Vec::new(),
                physics: physics_fixture(),
            });
            assert!(
                matches!(result, Err(AssetError::Deserialize(_))),
                "loader accepted tile_world_size={bad}: {result:?}",
            );
        }
    }

    #[test]
    fn loader_rejects_zero_or_oversized_heightmap_resolution() {
        for bad in [0u32, crate::tile_loader::MAX_RESOLUTION + 1] {
            let mut header = header_fixture();
            header.heightmap_resolution = bad;
            let err = load(&StoredTerrainData {
                terrain: header,
                layers: Vec::new(),
                physics: physics_fixture(),
            })
            .expect_err("invalid heightmap resolution must fail");
            assert!(matches!(err, AssetError::Deserialize(_)));
        }
    }

    #[test]
    fn loader_rejects_heightmap_resolution_not_power_of_two_plus_one() {
        let mut header = header_fixture();
        header.heightmap_resolution = 512;
        let err = load(&StoredTerrainData {
            terrain: header,
            layers: Vec::new(),
            physics: physics_fixture(),
        })
        .expect_err("non power-of-two-plus-one heightmap resolution must fail");
        assert!(matches!(err, AssetError::Deserialize(_)));
    }

    #[test]
    fn loader_rejects_zero_or_oversized_splatmap_resolution() {
        for bad in [0u32, crate::tile_loader::MAX_RESOLUTION + 1] {
            let mut header = header_fixture();
            header.splatmap_resolution = bad;
            let err = load(&StoredTerrainData {
                terrain: header,
                layers: Vec::new(),
                physics: physics_fixture(),
            })
            .expect_err("invalid splatmap resolution must fail");
            assert!(matches!(err, AssetError::Deserialize(_)));
        }
    }

    #[test]
    fn loader_rejects_inverted_height_range() {
        let mut header = header_fixture();
        header.height_range = [500.0, -50.0];
        let err = load(&StoredTerrainData {
            terrain: header,
            layers: Vec::new(),
            physics: physics_fixture(),
        })
        .expect_err("inverted height_range must fail");
        assert!(matches!(err, AssetError::Deserialize(_)));
    }

    #[test]
    fn loader_rejects_equal_or_sentinel_height_range() {
        for bad_range in [[10.0_f32, 10.0_f32], [HOLE_SENTINEL_HEIGHT, 1.0_f32]] {
            let mut header = header_fixture();
            header.height_range = bad_range;
            let result = load(&StoredTerrainData {
                terrain: header,
                layers: Vec::new(),
                physics: physics_fixture(),
            });
            assert!(
                matches!(result, Err(AssetError::Deserialize(_))),
                "loader accepted height_range={bad_range:?}: {result:?}",
            );
        }
    }

    #[test]
    fn loader_rejects_non_finite_height_range() {
        let mut header = header_fixture();
        header.height_range = [f32::NAN, 1.0];
        let err = load(&StoredTerrainData {
            terrain: header,
            layers: Vec::new(),
            physics: physics_fixture(),
        })
        .expect_err("nan in height_range must fail");
        assert!(matches!(err, AssetError::Deserialize(_)));
    }

    #[test]
    fn loader_rejects_layer_roughness_out_of_range() {
        for bad in [-0.1_f32, 1.1, f32::NAN] {
            let mut layer = layer_fixture(AssetId::new(), None);
            layer.roughness = bad;
            let err = load(&StoredTerrainData {
                terrain: header_fixture(),
                layers: vec![layer],
                physics: physics_fixture(),
            })
            .expect_err("roughness out of range must fail");
            assert!(matches!(err, AssetError::Deserialize(_)));
        }
    }

    #[test]
    fn loader_rejects_layer_height_scale_out_of_range() {
        let mut layer = layer_fixture(AssetId::new(), None);
        layer.height_scale = 1.5;
        let err = load(&StoredTerrainData {
            terrain: header_fixture(),
            layers: vec![layer],
            physics: physics_fixture(),
        })
        .expect_err("height_scale out of range must fail");
        assert!(matches!(err, AssetError::Deserialize(_)));
    }

    #[test]
    fn loader_rejects_layer_non_positive_tiling() {
        for tiling in [[0.0_f32, 4.0], [4.0, -1.0], [f32::INFINITY, 1.0]] {
            let mut layer = layer_fixture(AssetId::new(), None);
            layer.tiling = tiling;
            let err = load(&StoredTerrainData {
                terrain: header_fixture(),
                layers: vec![layer],
                physics: physics_fixture(),
            })
            .expect_err("invalid tiling must fail");
            assert!(matches!(err, AssetError::Deserialize(_)));
        }
    }

    #[test]
    fn validation_runs_before_dependency_recording_on_layer_error() {
        // If layer[1] is invalid, layer[0]'s textures must not have been
        // registered as dependencies — that would pollute the context
        // for a downstream caller that recovers from the error.
        let good_layer = layer_fixture(AssetId::new(), Some(AssetId::new()));
        let mut bad_layer = layer_fixture(AssetId::new(), None);
        bad_layer.height_scale = 2.0;
        let stored = StoredTerrainData {
            terrain: header_fixture(),
            layers: vec![good_layer, bad_layer],
            physics: physics_fixture(),
        };
        let bytes = serialise(&stored);
        let mut ctx = LoadContext::new(AssetId::new());
        let err = TerrainDataLoader
            .load(&bytes, &mut ctx)
            .expect_err("bad layer must fail");
        assert!(matches!(err, AssetError::Deserialize(_)));
        assert!(
            ctx.dependencies.is_empty(),
            "validation must run before dependency recording, got {:?}",
            ctx.dependencies
        );
    }

    #[test]
    fn loader_rejects_unknown_field_in_terrain_table() {
        // Authoring typo: `tile_world_sizs` instead of `tile_world_size`.
        // Without deny_unknown_fields this would silently leave the
        // real field at its serde default (and fail at validate_header
        // for a different reason, masking the typo). With it, the
        // error names the unknown field.
        let toml = r#"
[terrain]
grid_size = [4, 4]
tile_world_size = 256.0
tile_world_sizs = 1.0
height_range = [-50.0, 500.0]
heightmap_resolution = 513
heightmap_format = "R16Unorm"
splatmap_resolution = 513
"#;
        let mut ctx = LoadContext::new(AssetId::new());
        let err = TerrainDataLoader
            .load(toml.as_bytes(), &mut ctx)
            .expect_err("unknown field must fail");
        assert!(matches!(err, AssetError::Deserialize(_)));
        if let AssetError::Deserialize(msg) = &err {
            assert!(
                msg.contains("tile_world_sizs") || msg.contains("unknown field"),
                "expected typo-naming error, got {msg}",
            );
        }
    }

    #[test]
    fn loader_rejects_unknown_field_in_layer() {
        let toml = r#"
[terrain]
grid_size = [4, 4]
tile_world_size = 256.0
height_range = [-50.0, 500.0]
heightmap_resolution = 513
heightmap_format = "R16Unorm"
splatmap_resolution = 513

[[layers]]
name = "Grass"
albedo = "00000000-0000-0000-0000-000000000001"
roughness = 0.5
albeo = "00000000-0000-0000-0000-000000000002"
tiling = [8.0, 8.0]
height_scale = 0.3
"#;
        let mut ctx = LoadContext::new(AssetId::new());
        let err = TerrainDataLoader
            .load(toml.as_bytes(), &mut ctx)
            .expect_err("unknown layer field must fail");
        assert!(matches!(err, AssetError::Deserialize(_)));
    }

    #[test]
    fn loader_round_trips_a_handwritten_terrain_toml() {
        // End-to-end sanity: a TOML document authored against the spec
        // shape parses, validates, and yields the expected fields. Catches
        // any field-rename drift between the spec text and the loader.
        let albedo = AssetId::new();
        let toml = format!(
            r#"
[terrain]
grid_size = [4, 4]
tile_world_size = 256.0
height_range = [-50.0, 500.0]
heightmap_resolution = 513
heightmap_format = "R16Unorm"
splatmap_resolution = 513

[[layers]]
name = "Grass"
albedo = "{albedo}"
roughness = 0.8
tiling = [8.0, 8.0]
height_scale = 0.3
"#
        );
        let mut ctx = LoadContext::new(AssetId::new());
        let data = TerrainDataLoader
            .load(toml.as_bytes(), &mut ctx)
            .expect("load");
        assert_eq!(data.grid_size, UVec2::new(4, 4));
        assert_eq!(data.layers.len(), 1);
        assert_eq!(data.layers[0].name, "Grass");
        assert_eq!(data.layers[0].albedo.id(), albedo);
        assert_eq!(ctx.dependencies, vec![albedo]);
    }

    // -----------------------------------------------------------------
    // [physics] section (spec §7) round-trip + validation coverage
    // -----------------------------------------------------------------

    /// Default `TerrainData::friction` / `restitution` /
    /// `collision_groups_*` when `[physics]` is omitted from the
    /// TOML — older `terrain.toml` files predate the section and must
    /// continue to load.
    #[test]
    fn loader_uses_default_physics_when_section_omitted() {
        let toml = r#"
[terrain]
grid_size = [4, 4]
tile_world_size = 256.0
height_range = [-50.0, 500.0]
heightmap_resolution = 513
heightmap_format = "R16Unorm"
splatmap_resolution = 513
"#;
        let mut ctx = LoadContext::new(AssetId::new());
        let data = TerrainDataLoader
            .load(toml.as_bytes(), &mut ctx)
            .expect("load");
        assert!((data.friction - 1.0).abs() < f32::EPSILON);
        assert!(data.restitution.abs() < f32::EPSILON);
        assert_eq!(data.collision_groups_membership, u32::MAX);
        assert_eq!(data.collision_groups_filter, u32::MAX);
    }

    /// Explicit `[physics]` values propagate from the TOML through
    /// `StoredPhysicsSection` to `TerrainData`. The membership/filter
    /// bitmask test uses TOML's `0b...` binary literal so the
    /// authoring story (per the spec's `[physics.matrix]` example) is
    /// covered end-to-end.
    #[test]
    fn loader_round_trips_physics_section() {
        let toml = r#"
[terrain]
grid_size = [4, 4]
tile_world_size = 256.0
height_range = [-50.0, 500.0]
heightmap_resolution = 513
heightmap_format = "R16Unorm"
splatmap_resolution = 513

[physics]
friction = 0.3
restitution = 0.5
collision_groups_membership = 0b1010
collision_groups_filter = 0b1111
"#;
        let mut ctx = LoadContext::new(AssetId::new());
        let data = TerrainDataLoader
            .load(toml.as_bytes(), &mut ctx)
            .expect("load");
        assert!((data.friction - 0.3).abs() < 1e-6);
        assert!((data.restitution - 0.5).abs() < 1e-6);
        assert_eq!(data.collision_groups_membership, 0b1010);
        assert_eq!(data.collision_groups_filter, 0b1111);
    }

    #[test]
    fn loader_rejects_negative_friction() {
        let toml = r#"
[terrain]
grid_size = [4, 4]
tile_world_size = 256.0
height_range = [-50.0, 500.0]
heightmap_resolution = 513
heightmap_format = "R16Unorm"
splatmap_resolution = 513

[physics]
friction = -0.1
"#;
        let mut ctx = LoadContext::new(AssetId::new());
        let err = TerrainDataLoader
            .load(toml.as_bytes(), &mut ctx)
            .expect_err("negative friction must fail");
        assert!(matches!(err, AssetError::Deserialize(_)));
    }

    #[test]
    fn loader_rejects_restitution_above_one() {
        let toml = r#"
[terrain]
grid_size = [4, 4]
tile_world_size = 256.0
height_range = [-50.0, 500.0]
heightmap_resolution = 513
heightmap_format = "R16Unorm"
splatmap_resolution = 513

[physics]
restitution = 1.5
"#;
        let mut ctx = LoadContext::new(AssetId::new());
        let err = TerrainDataLoader
            .load(toml.as_bytes(), &mut ctx)
            .expect_err("restitution > 1.0 must fail");
        assert!(matches!(err, AssetError::Deserialize(_)));
    }

    #[test]
    fn loader_rejects_unknown_field_in_physics_section() {
        let toml = r#"
[terrain]
grid_size = [4, 4]
tile_world_size = 256.0
height_range = [-50.0, 500.0]
heightmap_resolution = 513
heightmap_format = "R16Unorm"
splatmap_resolution = 513

[physics]
frictionz = 0.5
"#;
        let mut ctx = LoadContext::new(AssetId::new());
        let err = TerrainDataLoader
            .load(toml.as_bytes(), &mut ctx)
            .expect_err("unknown physics field must fail");
        assert!(matches!(err, AssetError::Deserialize(_)));
    }
}
