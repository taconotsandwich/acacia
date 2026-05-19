/// Platform-specific import settings for assets.
/// Controls how assets are transformed during the import pipeline
/// for different target platforms.
#[derive(Debug, Clone)]
pub struct PlatformProfile {
    pub name: String,
    pub texture_format: TextureFormatOverride,
    pub max_texture_size: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextureFormatOverride {
    /// Keep the original format from the source asset.
    Original,
    /// Force BC compression (desktop).
    Bc,
    /// Force ASTC compression (mobile).
    Astc,
    /// Force ETC2 compression (mobile fallback).
    Etc2,
}

impl Default for PlatformProfile {
    fn default() -> Self {
        Self {
            name: "desktop".to_string(),
            texture_format: TextureFormatOverride::Original,
            max_texture_size: 4096,
        }
    }
}
