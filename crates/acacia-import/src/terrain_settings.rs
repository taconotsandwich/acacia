//! Sidecar TOML schema for routing source terrain images through
//! `acacia-terrain-import`'s encode functions instead of the ordinary
//! sprite/texture pipeline.
//!
//! Mirrors `sprite_settings.rs`'s `load_for_source` / `sidecar_path` shape:
//! a `<source>.terrainimport` file sitting next to the image (`height.png` ->
//! `height.png.terrainimport`). Unlike sprite settings, there is no
//! layered/per-platform merge here — terrain sources are authoring data, not
//! platform-tuned textures, so the schema is a flat, single-layer struct.
//!
//! Only `role = "heightmap"` currently drives a conversion (see
//! `terrain_data_importer.rs`). `splatmap` / `holes` / `detail_density` are
//! accepted values so the schema does not need to change shape when a
//! standalone-companion workflow lands; today those companion images are
//! referenced by relative path from a heightmap sidecar's `splatmaps` /
//! `holes` / `detail_density` fields instead of being imported on their own
//! (mirroring how the `acacia-terrain-import` CLI takes them as plain
//! `--splatmap` / `--holes` / `--detail` path arguments, not as separately
//! importable assets).

use std::path::{Path, PathBuf};

use acacia_asset::AssetRegistryError;
use serde::{Deserialize, Serialize};

/// What a source image is for. Mirrors the `acacia-terrain-import` CLI's
/// `--heightmap` / `--splatmap` / `--holes` / `--detail` role split.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TerrainImportRole {
    Heightmap,
    Splatmap,
    Holes,
    DetailDensity,
}

/// Mirrors `acacia_terrain::HeightmapFormat`. Kept as a sidecar-facing enum
/// (rather than deriving `Deserialize`/`Serialize` on the engine type
/// directly) so the TOML schema stays decoupled from the engine's internal
/// representation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TerrainHeightmapFormat {
    R16Unorm,
    R32Float,
}

impl Default for TerrainHeightmapFormat {
    fn default() -> Self {
        Self::R16Unorm
    }
}

impl From<TerrainHeightmapFormat> for acacia_terrain::HeightmapFormat {
    fn from(value: TerrainHeightmapFormat) -> Self {
        match value {
            TerrainHeightmapFormat::R16Unorm => acacia_terrain::HeightmapFormat::R16Unorm,
            TerrainHeightmapFormat::R32Float => acacia_terrain::HeightmapFormat::R32Float,
        }
    }
}

/// Sidecar schema for a `<source>.terrainimport` file.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TerrainImportSettings {
    /// What this source image is for. Only `heightmap` currently drives a
    /// conversion; see the module docs.
    pub role: TerrainImportRole,
    /// Vertices per tile edge. Required — every companion image (splatmap,
    /// hole mask, detail density) must match it exactly, mirroring the
    /// CLI's `--resolution`.
    pub resolution: u32,
    /// Parent terrain tile edge length used for world-space normal baking.
    pub tile_world_size: f32,
    /// Parent terrain `[min, max]` height range used for R16 normal baking.
    pub height_range: [f32; 2],
    /// Heightmap GPU format. Defaults to `r16unorm` (the spec default),
    /// matching the CLI. Ignored for non-heightmap roles.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<TerrainHeightmapFormat>,
    /// Paired with `r32_max_height`; the mapped range is only applied when
    /// `format = "r32_float"`, but the pairing itself is enforced
    /// regardless of `format` — setting exactly one of the two fields is a
    /// hard import error, mirroring the CLI's `--r32-min-height` /
    /// `--r32-max-height` validation. See
    /// `acacia_terrain_import::resolve_r32_height_range` and
    /// `acacia_terrain_import::ImportError::InvalidR32HeightRange`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub r32_min_height: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub r32_max_height: Option<f32>,
    /// Tile coordinate in the parent terrain grid. Defaults to `(0, 0)`.
    /// Ignored when `split` is set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tile_x: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tile_y: Option<u32>,
    /// Companion splatmap image paths, relative to this sidecar's source
    /// image directory. Only consulted when `role = "heightmap"`. Up to 4
    /// (one per splat chunk), mirroring the CLI's repeatable `--splatmap`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub splatmaps: Vec<String>,
    /// Companion hole-mask image path, relative to the source image
    /// directory. Only consulted when `role = "heightmap"`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub holes: Option<String>,
    /// Threshold for the hole mask. Defaults to `127`, matching the CLI.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hole_threshold: Option<u8>,
    /// Companion detail-density image path, relative to the source image
    /// directory. Only consulted when `role = "heightmap"`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail_density: Option<String>,
    /// Divide the source heightmap into `split x split` tiles sharing edge
    /// vertices, mirroring the CLI's `--split`. `tile_x` / `tile_y` are
    /// ignored when set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub split: Option<u32>,
}

impl TerrainImportSettings {
    /// Read the sidecar next to `source`, if it exists. Returns `Ok(None)`
    /// when no sidecar is present.
    pub fn load_for_source(source: &Path) -> Result<Option<Self>, AssetRegistryError> {
        let Some(sidecar) = sidecar_path(source) else {
            return Ok(None);
        };
        if !sidecar.exists() {
            return Ok(None);
        }
        let text = std::fs::read_to_string(&sidecar)?;
        let parsed: TerrainImportSettings = toml::from_str(&text).map_err(|err| {
            AssetRegistryError::Import(format!(
                "failed to parse terrain import settings '{}': {err}",
                sidecar.display()
            ))
        })?;
        Ok(Some(parsed))
    }
}

/// Compute the sidecar path for a given source file: `height.png` ->
/// `height.png.terrainimport`. Mirrors `sprite_settings::sidecar_path`.
pub fn sidecar_path(source: &Path) -> Option<PathBuf> {
    let file_name = source.file_name().and_then(|n| n.to_str())?;
    Some(source.with_file_name(format!("{file_name}.terrainimport")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sidecar_path_appends_terrainimport_extension() {
        let source = Path::new("/assets/terrain/height.png");
        let sidecar = sidecar_path(source).expect("sidecar path");
        assert_eq!(
            sidecar,
            Path::new("/assets/terrain/height.png.terrainimport")
        );
    }

    #[test]
    fn load_for_source_returns_none_when_sidecar_missing() {
        let dir = std::env::temp_dir().join(format!(
            "acacia-terrain-settings-test-{}",
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::create_dir_all(&dir).expect("mkdir");
        let source = dir.join("height.png");
        std::fs::write(&source, b"not really a png").expect("write source");

        let loaded = TerrainImportSettings::load_for_source(&source).expect("load");
        assert!(loaded.is_none());

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn minimal_heightmap_sidecar_parses_with_defaults() {
        let toml_str = r#"
role = "heightmap"
resolution = 513
tile_world_size = 256.0
height_range = [-50.0, 500.0]
"#;
        let parsed: TerrainImportSettings = toml::from_str(toml_str).expect("parse");
        assert_eq!(parsed.role, TerrainImportRole::Heightmap);
        assert_eq!(parsed.resolution, 513);
        assert_eq!(parsed.tile_world_size, 256.0);
        assert_eq!(parsed.height_range, [-50.0, 500.0]);
        assert_eq!(parsed.format, None);
        assert!(parsed.splatmaps.is_empty());
        assert_eq!(parsed.holes, None);
        assert_eq!(parsed.split, None);
    }

    #[test]
    fn full_heightmap_sidecar_round_trips() {
        let toml_str = r#"
role = "heightmap"
resolution = 513
tile_world_size = 256.0
height_range = [-10.0, 90.0]
format = "r32_float"
r32_min_height = -10.0
r32_max_height = 90.0
tile_x = 2
tile_y = 3
splatmaps = ["splat0.png", "splat1.png"]
holes = "holes.png"
hole_threshold = 200
detail_density = "detail.png"
split = 4
"#;
        let parsed: TerrainImportSettings = toml::from_str(toml_str).expect("parse");
        let serialized = toml::to_string(&parsed).expect("serialize");
        let reparsed: TerrainImportSettings = toml::from_str(&serialized).expect("reparse");
        assert_eq!(parsed, reparsed);
        assert_eq!(parsed.format, Some(TerrainHeightmapFormat::R32Float));
        assert_eq!(parsed.splatmaps, vec!["splat0.png", "splat1.png"]);
        assert_eq!(parsed.hole_threshold, Some(200));
        assert_eq!(parsed.split, Some(4));
    }

    #[test]
    fn splatmap_role_parses() {
        let toml_str = r#"
role = "splatmap"
resolution = 513
tile_world_size = 256.0
height_range = [0.0, 100.0]
"#;
        let parsed: TerrainImportSettings = toml::from_str(toml_str).expect("parse");
        assert_eq!(parsed.role, TerrainImportRole::Splatmap);
    }

    #[test]
    fn default_heightmap_format_is_r16unorm() {
        assert_eq!(
            TerrainHeightmapFormat::default(),
            TerrainHeightmapFormat::R16Unorm
        );
    }
}
