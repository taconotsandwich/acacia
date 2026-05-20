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
use serde::Deserialize;

/// Sampler filter mode (mirrors `acacia_sprite::SpriteFilter`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SidecarFilter {
    Nearest,
    Linear,
}

/// Sampler wrap mode (mirrors `acacia_sprite::SpriteWrap`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SidecarWrap {
    Clamp,
    Repeat,
    Mirror,
}

/// Texture compression knob exposed via the sidecar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SidecarCompression {
    None,
    Auto,
    Bc7,
    Astc4x4,
    Etc2,
}

/// Stored colour-space classification (mirrors `acacia_sprite::ColorSpace`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SidecarColorSpace {
    Srgb,
    Linear,
}

/// Slicing strategy. `single` is the implicit default when no slicing data is
/// supplied.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpriteMode {
    #[default]
    Single,
    Grid,
    Manual,
    Polygon,
    Automatic,
}

#[derive(Debug, Default, Clone, Deserialize)]
pub struct TextureSettings {
    #[serde(default)]
    pub filter: Option<SidecarFilter>,
    #[serde(default)]
    pub wrap: Option<SidecarWrap>,
    #[serde(default)]
    pub generate_mips: Option<bool>,
    #[serde(default)]
    pub max_size: Option<u32>,
    #[serde(default)]
    pub compression: Option<SidecarCompression>,
    #[serde(default)]
    pub color_space: Option<SidecarColorSpace>,
    #[serde(default)]
    pub premultiply: Option<bool>,
    #[serde(default)]
    pub normal_map: Option<bool>,
    #[serde(default)]
    pub sibling_normal: Option<String>,
}

impl TextureSettings {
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

#[derive(Debug, Default, Clone, Deserialize)]
pub struct GridSlicing {
    #[serde(default)]
    pub cell_size: Option<[u32; 2]>,
    #[serde(default)]
    pub padding: Option<u32>,
    #[serde(default)]
    pub offset: Option<[u32; 2]>,
    #[serde(default)]
    pub name_prefix: Option<String>,
}

#[derive(Debug, Default, Clone, Deserialize)]
pub struct PolygonSlicing {
    #[serde(default)]
    pub sides: Option<u32>,
    #[serde(default)]
    pub outline: Option<Vec<Vec<[f32; 2]>>>,
    #[serde(default)]
    pub extrude: Option<f32>,
}

#[derive(Debug, Default, Clone, Deserialize)]
pub struct AutomaticSlicing {
    #[serde(default)]
    pub min_alpha: Option<u8>,
    #[serde(default)]
    pub trim: Option<bool>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct FrameEntry {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    /// `[x, y, w, h]` in atlas-pixel coordinates.
    pub rect: [u32; 4],
    #[serde(default)]
    pub pivot: Option<[f32; 2]>,
    #[serde(default)]
    pub border: Option<[f32; 4]>,
    #[serde(default)]
    pub outline: Option<Vec<Vec<[f32; 2]>>>,
    #[serde(default)]
    pub physics: Option<Vec<Vec<[f32; 2]>>>,
}

#[derive(Debug, Default, Clone, Deserialize)]
pub struct SpriteSettings {
    #[serde(default)]
    pub pixels_per_unit: Option<f32>,
    #[serde(default)]
    pub pivot: Option<[f32; 2]>,
    #[serde(default)]
    pub border: Option<[f32; 4]>,
    #[serde(default)]
    pub mode: Option<SpriteMode>,
    #[serde(default)]
    pub grid: Option<GridSlicing>,
    #[serde(default)]
    pub polygon: Option<PolygonSlicing>,
    #[serde(default)]
    pub automatic: Option<AutomaticSlicing>,
    #[serde(default)]
    pub frames: Vec<FrameEntry>,
}

impl SpriteSettings {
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
#[derive(Debug, Default, Clone, Deserialize)]
pub struct PlatformOverride {
    #[serde(default)]
    pub texture: TextureSettings,
    #[serde(default)]
    pub sprite: SpriteSettings,
}

/// Top-level sidecar schema. Each field is `Option<T>` or has a serde default
/// so partial sidecars work — the importer always merges against the
/// `SpriteImportSettings::default()` baseline.
#[derive(Debug, Default, Clone, Deserialize)]
pub struct SpriteImportSettings {
    #[serde(default)]
    pub texture: TextureSettings,
    #[serde(default)]
    pub sprite: SpriteSettings,
    /// `[platform.<name>]` overrides, keyed by platform name.
    #[serde(default)]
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
