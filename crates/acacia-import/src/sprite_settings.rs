//! Sidecar TOML schema and merging for the `.spriteimport` file format.
//!
//! Each layer (file-level defaults, per-platform overrides) shares the same
//! struct shape: every field is `Option<T>`, and `merge_from(other)` fills any
//! `None` field on `self` with the value from `other`. Effective settings are
//! produced by stacking layers — defaults first, then top-level, then the
//! `[platform.<active>]` table on top.
//!
//! `SpriteImportSettings::resolve_for_profile` returns the fully-merged view a
//! caller can branch on without worrying about layer hierarchy.

use std::collections::HashMap;
use std::path::Path;

use acacia_asset::AssetRegistryError;
use serde::{Deserialize, Serialize};

/// Sampler filter mode (mirrors `acacia_render2d::SpriteFilter`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SidecarFilter {
    Nearest,
    Linear,
}

/// Sampler wrap mode (mirrors `acacia_render2d::SpriteWrap`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SidecarWrap {
    Clamp,
    Repeat,
    Mirror,
}

/// Texture compression knob exposed via the sidecar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SidecarCompression {
    None,
    Auto,
    Bc7,
    Astc4x4,
    Etc2,
}

/// Stored colour-space classification (mirrors `acacia_render2d::ColorSpace`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SidecarColorSpace {
    Srgb,
    Linear,
}

/// Slicing strategy. `single` is the implicit default when no slicing data is
/// supplied.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SpriteMode {
    #[default]
    Single,
    Grid,
    Manual,
    Polygon,
    Automatic,
}

#[derive(Debug, Default, Clone, Deserialize, Serialize)]
pub struct TextureSettings {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filter: Option<SidecarFilter>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wrap: Option<SidecarWrap>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generate_mips: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_size: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compression: Option<SidecarCompression>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color_space: Option<SidecarColorSpace>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub premultiply: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub normal_map: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sibling_normal: Option<String>,
}

impl TextureSettings {
    /// Whether every field is `None` (no explicit override). Used by
    /// serialization to skip emitting an empty `[texture]` table.
    pub fn is_empty(&self) -> bool {
        self.filter.is_none()
            && self.wrap.is_none()
            && self.generate_mips.is_none()
            && self.max_size.is_none()
            && self.compression.is_none()
            && self.color_space.is_none()
            && self.premultiply.is_none()
            && self.normal_map.is_none()
            && self.sibling_normal.is_none()
    }

    /// In-place merge: anything currently `None` on `self` is overridden by
    /// `other`. Fields already set on `self` are preserved.
    pub fn merge_from(&mut self, other: TextureSettings) {
        self.filter = self.filter.or(other.filter);
        self.wrap = self.wrap.or(other.wrap);
        self.generate_mips = self.generate_mips.or(other.generate_mips);
        self.max_size = self.max_size.or(other.max_size);
        self.compression = self.compression.or(other.compression);
        self.color_space = self.color_space.or(other.color_space);
        self.premultiply = self.premultiply.or(other.premultiply);
        self.normal_map = self.normal_map.or(other.normal_map);
        self.sibling_normal = self.sibling_normal.take().or(other.sibling_normal);
    }
}

#[derive(Debug, Default, Clone, Deserialize, Serialize)]
pub struct GridSlicing {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cell_size: Option<[u32; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub padding: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset: Option<[u32; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name_prefix: Option<String>,
}

#[derive(Debug, Default, Clone, Deserialize, Serialize)]
pub struct PolygonSlicing {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sides: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outline: Option<Vec<Vec<[f32; 2]>>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extrude: Option<f32>,
}

#[derive(Debug, Default, Clone, Deserialize, Serialize)]
pub struct AutomaticSlicing {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_alpha: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trim: Option<bool>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct FrameEntry {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// `[x, y, w, h]` in atlas-pixel coordinates.
    pub rect: [u32; 4],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pivot: Option<[f32; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border: Option<[f32; 4]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outline: Option<Vec<Vec<[f32; 2]>>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub physics: Option<Vec<Vec<[f32; 2]>>>,
}

#[derive(Debug, Default, Clone, Deserialize, Serialize)]
pub struct SpriteSettings {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pixels_per_unit: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pivot: Option<[f32; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border: Option<[f32; 4]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<SpriteMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grid: Option<GridSlicing>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub polygon: Option<PolygonSlicing>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub automatic: Option<AutomaticSlicing>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub frames: Vec<FrameEntry>,
}

impl SpriteSettings {
    /// Whether every field is unset (no explicit override and no frames). Used
    /// by serialization to skip emitting an empty `[sprite]` table.
    pub fn is_empty(&self) -> bool {
        self.pixels_per_unit.is_none()
            && self.pivot.is_none()
            && self.border.is_none()
            && self.mode.is_none()
            && self.grid.is_none()
            && self.polygon.is_none()
            && self.automatic.is_none()
            && self.frames.is_empty()
    }

    /// Layer-merge: any unset field on `self` takes the value from `other`.
    /// `frames` is **not** merged: the most-specific layer's `frames` wins
    /// outright. (Manual-mode frames are an authoritative list, not a
    /// collection of overrides.)
    pub fn merge_from(&mut self, other: SpriteSettings) {
        self.pixels_per_unit = self.pixels_per_unit.or(other.pixels_per_unit);
        self.pivot = self.pivot.or(other.pivot);
        self.border = self.border.or(other.border);
        self.mode = self.mode.or(other.mode);
        if self.grid.is_none() {
            self.grid = other.grid;
        }
        if self.polygon.is_none() {
            self.polygon = other.polygon;
        }
        if self.automatic.is_none() {
            self.automatic = other.automatic;
        }
        if self.frames.is_empty() {
            self.frames = other.frames;
        }
    }
}

/// Per-platform override layer. `texture` and `sprite` are full sub-structs so
/// the schema is symmetric with the top level. Each field stays `Option<T>` so
/// partial overrides work.
#[derive(Debug, Default, Clone, Deserialize, Serialize)]
pub struct PlatformOverride {
    #[serde(default, skip_serializing_if = "TextureSettings::is_empty")]
    pub texture: TextureSettings,
    #[serde(default, skip_serializing_if = "SpriteSettings::is_empty")]
    pub sprite: SpriteSettings,
}

/// Top-level sidecar schema. Each field is `Option<T>` or has a serde default
/// so partial sidecars work — the importer always merges against the
/// `SpriteImportSettings::default()` baseline.
#[derive(Debug, Default, Clone, Deserialize, Serialize)]
pub struct SpriteImportSettings {
    #[serde(default, skip_serializing_if = "TextureSettings::is_empty")]
    pub texture: TextureSettings,
    #[serde(default, skip_serializing_if = "SpriteSettings::is_empty")]
    pub sprite: SpriteSettings,
    /// `[platform.<name>]` overrides, keyed by platform name.
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub platform: HashMap<String, PlatformOverride>,
}

/// Effective settings after merging defaults, top-level, and per-platform
/// layers. Returned by [`SpriteImportSettings::resolve_for_profile`].
#[derive(Debug, Clone)]
pub struct ResolvedSpriteSettings {
    pub texture: TextureSettings,
    pub sprite: SpriteSettings,
}

impl SpriteImportSettings {
    /// Read the sidecar next to `source`, if it exists. Returns
    /// `Ok(None)` when no sidecar is present.
    pub fn load_for_source(source: &Path) -> Result<Option<Self>, AssetRegistryError> {
        let Some(sidecar) = sidecar_path(source) else {
            return Ok(None);
        };
        if !sidecar.exists() {
            return Ok(None);
        }
        let text = std::fs::read_to_string(&sidecar)?;
        let parsed: SpriteImportSettings = toml::from_str(&text).map_err(|err| {
            AssetRegistryError::Import(format!(
                "failed to parse sprite import settings '{}': {err}",
                sidecar.display()
            ))
        })?;
        Ok(Some(parsed))
    }

    /// Merge order: defaults -> top-level -> `[platform.<active>]`.
    pub fn resolve_for_profile(&self, profile_name: &str) -> ResolvedSpriteSettings {
        let mut texture = TextureSettings::default();
        let mut sprite = SpriteSettings::default();

        // Profile override wins on each non-None field.
        if let Some(over) = self.platform.get(profile_name) {
            texture.merge_from(over.texture.clone());
            sprite.merge_from(over.sprite.clone());
        }
        // Top-level fields fill in anything the profile didn't set.
        texture.merge_from(self.texture.clone());
        sprite.merge_from(self.sprite.clone());

        ResolvedSpriteSettings { texture, sprite }
    }
}

/// Compute the sidecar path for a given source file. The sidecar mirrors the
/// extension so artists can drop it next to the image: `hero.png` →
/// `hero.png.spriteimport`.
pub fn sidecar_path(source: &Path) -> Option<std::path::PathBuf> {
    let file_name = source.file_name().and_then(|n| n.to_str())?;
    Some(source.with_file_name(format!("{file_name}.spriteimport")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merge_layers_defaults_then_top_then_platform() {
        let toml_str = r#"
[texture]
max_size = 4096
compression = "auto"

[sprite]
mode = "single"
pivot = [0.5, 0.5]

[platform.mobile]
texture.max_size = 2048
texture.compression = "astc4x4"
"#;
        let parsed: SpriteImportSettings = toml::from_str(toml_str).expect("parse");
        let desktop = parsed.resolve_for_profile("desktop");
        let mobile = parsed.resolve_for_profile("mobile");
        assert_eq!(desktop.texture.max_size, Some(4096));
        assert_eq!(desktop.texture.compression, Some(SidecarCompression::Auto));
        assert_eq!(mobile.texture.max_size, Some(2048));
        assert_eq!(
            mobile.texture.compression,
            Some(SidecarCompression::Astc4x4)
        );
        // sprite section is the same across both profiles for this sidecar.
        assert_eq!(desktop.sprite.mode, Some(SpriteMode::Single));
        assert_eq!(mobile.sprite.mode, Some(SpriteMode::Single));
    }

    #[test]
    fn partial_sidecar_with_only_sprite_mode_parses() {
        let toml_str = r#"
[sprite]
mode = "grid"

[sprite.grid]
cell_size = [16, 16]
"#;
        let parsed: SpriteImportSettings = toml::from_str(toml_str).expect("parse");
        let resolved = parsed.resolve_for_profile("desktop");
        assert_eq!(resolved.sprite.mode, Some(SpriteMode::Grid));
        let grid = resolved.sprite.grid.expect("grid section");
        assert_eq!(grid.cell_size, Some([16, 16]));
    }

    #[test]
    fn manual_frames_round_trip() {
        let toml_str = r#"
[sprite]
mode = "manual"

[[sprite.frames]]
id = "hero_idle_0"
name = "idle_0"
rect = [0, 0, 16, 24]
pivot = [0.5, 0.0]

[[sprite.frames]]
name = "idle_1"
rect = [16, 0, 16, 24]
"#;
        let parsed: SpriteImportSettings = toml::from_str(toml_str).expect("parse");
        let resolved = parsed.resolve_for_profile("desktop");
        assert_eq!(resolved.sprite.frames.len(), 2);
        assert_eq!(resolved.sprite.frames[0].id.as_deref(), Some("hero_idle_0"));
        assert_eq!(resolved.sprite.frames[0].rect, [0, 0, 16, 24]);
        assert_eq!(resolved.sprite.frames[1].id, None);
    }

    #[test]
    fn empty_sidecar_is_all_defaults() {
        let parsed: SpriteImportSettings = toml::from_str("").expect("parse empty");
        let resolved = parsed.resolve_for_profile("desktop");
        assert_eq!(resolved.texture.max_size, None);
        assert_eq!(resolved.sprite.mode, None);
        assert!(resolved.sprite.frames.is_empty());
    }

    #[test]
    fn serialize_round_trips_and_skips_unset_fields() {
        let toml_str = r#"
[texture]
max_size = 4096
compression = "auto"
filter = "nearest"

[sprite]
mode = "grid"
pixels_per_unit = 32.0

[sprite.grid]
cell_size = [16, 16]

[platform.mobile]
texture.max_size = 2048
texture.compression = "astc4x4"
"#;
        let parsed: SpriteImportSettings = toml::from_str(toml_str).expect("parse");
        // Serialize -> deserialize equals the original parse (effective values).
        let serialized = toml::to_string(&parsed).expect("serialize");
        let reparsed: SpriteImportSettings = toml::from_str(&serialized).expect("reparse");
        let original = parsed.resolve_for_profile("desktop");
        let round = reparsed.resolve_for_profile("desktop");
        assert_eq!(round.texture.max_size, original.texture.max_size);
        assert_eq!(round.texture.compression, original.texture.compression);
        assert_eq!(round.texture.filter, original.texture.filter);
        assert_eq!(round.sprite.mode, original.sprite.mode);
        assert_eq!(
            round.sprite.pixels_per_unit,
            original.sprite.pixels_per_unit
        );
        assert_eq!(
            round.sprite.grid.as_ref().and_then(|g| g.cell_size),
            original.sprite.grid.as_ref().and_then(|g| g.cell_size),
        );
        let mobile = reparsed.resolve_for_profile("mobile");
        assert_eq!(mobile.texture.max_size, Some(2048));
        assert_eq!(
            mobile.texture.compression,
            Some(SidecarCompression::Astc4x4)
        );

        // Unset fields are skipped: a sidecar with one explicit field serializes
        // to exactly that key, not a fully-pinned document.
        let mut sparse = SpriteImportSettings::default();
        sparse.texture.max_size = Some(1024);
        let serialized = toml::to_string(&sparse).expect("serialize sparse");
        assert!(serialized.contains("max_size = 1024"));
        assert!(!serialized.contains("filter"));
        assert!(!serialized.contains("[sprite]"));
        assert!(!serialized.contains("platform"));
    }

    #[test]
    fn empty_settings_serialize_to_empty_document() {
        let serialized =
            toml::to_string(&SpriteImportSettings::default()).expect("serialize default");
        assert!(serialized.trim().is_empty(), "got: {serialized:?}");
    }

    #[test]
    fn platform_override_does_not_leak_into_other_profile() {
        let toml_str = r#"
[texture]
max_size = 4096

[platform.mobile]
texture.max_size = 1024
"#;
        let parsed: SpriteImportSettings = toml::from_str(toml_str).expect("parse");
        assert_eq!(
            parsed.resolve_for_profile("desktop").texture.max_size,
            Some(4096)
        );
        assert_eq!(
            parsed.resolve_for_profile("mobile").texture.max_size,
            Some(1024)
        );
    }
}
