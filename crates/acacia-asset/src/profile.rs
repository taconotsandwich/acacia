//! Platform profiles used during asset import.
//!
//! A profile names the target build (e.g. `"desktop"`, `"mobile"`, `"web"`) and
//! carries the texture-format override and texture-size cap. The pipeline
//! threads the active profile into every [`crate::ImportContext`] so importers
//! can apply per-platform overrides and so cached artifacts can be partitioned
//! per profile.

use crate::{error::AssetRegistryError, hash::hash_bytes};

pub fn validate_profile_cache_key(profile_name: &str) -> Result<(), AssetRegistryError> {
    let mut bytes = profile_name.bytes();
    let starts_canonically = bytes
        .next()
        .is_some_and(|byte| byte.is_ascii_alphanumeric());
    if !starts_canonically
        || !bytes.all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
    {
        return Err(AssetRegistryError::Import(format!(
            "platform profile name '{profile_name}' is not a canonical cache key"
        )));
    }
    Ok(())
}

/// Platform-specific import settings for assets.
///
/// The `name` field doubles as the cache-directory key — every artifact is
/// stored under `{cache_dir}/{profile.name}/...`, so two profiles with the
/// same name will overwrite each other's outputs.
#[derive(Debug, Clone)]
pub struct PlatformProfile {
    pub name: String,
    pub texture_format: TextureFormatOverride,
    pub max_texture_size: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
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

impl TextureFormatOverride {
    fn tag(self) -> &'static str {
        match self {
            Self::Original => "original",
            Self::Bc => "bc",
            Self::Astc => "astc",
            Self::Etc2 => "etc2",
        }
    }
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

impl PlatformProfile {
    /// Stable, version-independent hash of the profile's import-relevant
    /// fields. Used by the pipeline's composite input fingerprint so the
    /// same source produces distinct artifacts (and reimports) under
    /// different profiles. Built from the existing `hash_bytes` helper so
    /// the value is reproducible across processes and Rust toolchains.
    pub fn fingerprint(&self) -> String {
        let key = format!(
            "{}|{}|{}",
            self.name,
            self.texture_format.tag(),
            self.max_texture_size
        );
        hash_bytes(key.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_profile_is_desktop() {
        let profile = PlatformProfile::default();
        assert_eq!(profile.name, "desktop");
        assert_eq!(profile.max_texture_size, 4096);
        assert_eq!(profile.texture_format, TextureFormatOverride::Original);
    }

    #[test]
    fn fingerprint_changes_when_name_changes() {
        let desktop = PlatformProfile::default();
        let mobile = PlatformProfile {
            name: "mobile".to_string(),
            ..PlatformProfile::default()
        };
        assert_ne!(desktop.fingerprint(), mobile.fingerprint());
    }

    #[test]
    fn fingerprint_changes_when_max_size_changes() {
        let a = PlatformProfile::default();
        let b = PlatformProfile {
            max_texture_size: 2048,
            ..PlatformProfile::default()
        };
        assert_ne!(a.fingerprint(), b.fingerprint());
    }

    #[test]
    fn fingerprint_changes_when_format_changes() {
        let a = PlatformProfile::default();
        let b = PlatformProfile {
            texture_format: TextureFormatOverride::Bc,
            ..PlatformProfile::default()
        };
        assert_ne!(a.fingerprint(), b.fingerprint());
    }

    #[test]
    fn fingerprint_stable_for_same_profile() {
        let a = PlatformProfile::default();
        assert_eq!(a.fingerprint(), a.fingerprint());
    }

    #[test]
    fn profile_cache_keys_are_single_canonical_components() {
        for valid in ["desktop", "mobile-high", "web_2", "linux.bc"] {
            validate_profile_cache_key(valid).expect("valid profile name");
        }
        for invalid in [
            "",
            ".import-staging",
            "../mobile",
            "mobile/web",
            "mobile\\web",
        ] {
            assert!(validate_profile_cache_key(invalid).is_err(), "{invalid}");
        }
    }
}
