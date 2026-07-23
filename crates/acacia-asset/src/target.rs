use serde::{Deserialize, Serialize};

use crate::{hash_bytes, AssetRegistryError};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImportRole {
    Editor,
    Client,
    Server,
}

impl ImportRole {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Editor => "editor",
            Self::Client => "client",
            Self::Server => "server",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextureFormatOverride {
    Original,
    Bc,
    Astc,
    Etc2,
}

impl TextureFormatOverride {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Original => "original",
            Self::Bc => "bc",
            Self::Astc => "astc",
            Self::Etc2 => "etc2",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "ImportTargetFields")]
pub struct ImportTarget {
    platform: String,
    architecture: String,
    role: ImportRole,
    texture_format: TextureFormatOverride,
    max_texture_size: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ImportTargetFields {
    platform: String,
    architecture: String,
    role: ImportRole,
    texture_format: TextureFormatOverride,
    max_texture_size: u32,
}

impl TryFrom<ImportTargetFields> for ImportTarget {
    type Error = AssetRegistryError;

    fn try_from(fields: ImportTargetFields) -> Result<Self, Self::Error> {
        Self::new(
            fields.platform,
            fields.architecture,
            fields.role,
            fields.texture_format,
            fields.max_texture_size,
        )
    }
}

impl ImportTarget {
    pub fn new(
        platform: impl Into<String>,
        architecture: impl Into<String>,
        role: ImportRole,
        texture_format: TextureFormatOverride,
        max_texture_size: u32,
    ) -> Result<Self, AssetRegistryError> {
        let platform = platform.into();
        let architecture = architecture.into();
        validate_target_token("platform", &platform)?;
        validate_target_token("architecture", &architecture)?;
        if max_texture_size == 0 {
            return Err(AssetRegistryError::Import(
                "import target max_texture_size must be greater than zero".to_string(),
            ));
        }
        Ok(Self {
            platform,
            architecture,
            role,
            texture_format,
            max_texture_size,
        })
    }

    pub fn standard(platform: &str, role: ImportRole) -> Result<Self, AssetRegistryError> {
        let (architecture, texture_format, max_texture_size) = match platform {
            "windows" | "linux" | "steamos" | "fedora" | "ubuntu" => {
                ("x86_64", TextureFormatOverride::Bc, 4_096)
            }
            "macos" => ("aarch64", TextureFormatOverride::Bc, 4_096),
            "android" => ("aarch64", TextureFormatOverride::Astc, 2_048),
            "ios" | "ios-sim" => ("aarch64", TextureFormatOverride::Astc, 4_096),
            "web" => ("wasm32", TextureFormatOverride::Original, 4_096),
            value => {
                return Err(AssetRegistryError::Import(format!(
                    "unknown import target platform '{value}'"
                )))
            }
        };
        Self::new(
            platform,
            architecture,
            role,
            texture_format,
            max_texture_size,
        )
    }

    pub fn editor() -> Self {
        let platform = if cfg!(target_arch = "wasm32") {
            "web"
        } else {
            match std::env::consts::OS {
                "windows" => "windows",
                "macos" => "macos",
                "linux" => "linux",
                "android" => "android",
                "ios" if cfg!(target_abi = "sim") => "ios-sim",
                "ios" => "ios",
                unsupported => panic!("unsupported editor import host '{unsupported}'"),
            }
        };
        Self::new(
            platform,
            std::env::consts::ARCH,
            ImportRole::Editor,
            TextureFormatOverride::Original,
            4_096,
        )
        .expect("host import target must be canonical")
    }

    pub fn platform(&self) -> &str {
        &self.platform
    }

    pub fn architecture(&self) -> &str {
        &self.architecture
    }

    pub const fn role(&self) -> ImportRole {
        self.role
    }

    pub const fn texture_format(&self) -> TextureFormatOverride {
        self.texture_format
    }

    pub const fn max_texture_size(&self) -> u32 {
        self.max_texture_size
    }

    pub fn cache_key(&self) -> String {
        format!(
            "p{}_{}-a{}_{}-r{}-f{}-m{}",
            self.platform.len(),
            self.platform,
            self.architecture.len(),
            self.architecture,
            self.role.as_str(),
            self.texture_format.as_str(),
            self.max_texture_size
        )
    }

    pub fn fingerprint(&self) -> String {
        hash_bytes(
            format!(
                "platform={}|architecture={}|role={}|texture_format={}|max_texture_size={}",
                self.platform,
                self.architecture,
                self.role.as_str(),
                self.texture_format.as_str(),
                self.max_texture_size
            )
            .as_bytes(),
        )
    }
}

impl Default for ImportTarget {
    fn default() -> Self {
        Self::editor()
    }
}

pub fn validate_target_cache_key(cache_key: &str) -> Result<(), AssetRegistryError> {
    validate_target_token("cache key", cache_key)
}

fn validate_target_token(name: &str, value: &str) -> Result<(), AssetRegistryError> {
    let mut bytes = value.bytes();
    let starts_canonically = bytes
        .next()
        .is_some_and(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit());
    if !starts_canonically
        || !bytes.all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_' | b'.')
        })
    {
        return Err(AssetRegistryError::Import(format!(
            "import target {name} '{value}' is not canonical"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn target_cache_identity_includes_platform_architecture_and_role() {
        let client = ImportTarget::standard("macos", ImportRole::Client).unwrap();
        let server = ImportTarget::standard("macos", ImportRole::Server).unwrap();
        let linux = ImportTarget::standard("linux", ImportRole::Client).unwrap();
        assert_eq!(client.cache_key(), "p5_macos-a7_aarch64-rclient-fbc-m4096");
        assert_ne!(client.cache_key(), server.cache_key());
        assert_ne!(client.cache_key(), linux.cache_key());
    }

    #[test]
    fn target_fingerprint_includes_import_relevant_configuration() {
        let original = ImportTarget::new(
            "macos",
            "aarch64",
            ImportRole::Client,
            TextureFormatOverride::Original,
            4_096,
        )
        .unwrap();
        let compressed = ImportTarget::standard("macos", ImportRole::Client).unwrap();
        assert_ne!(original.fingerprint(), compressed.fingerprint());
        assert_ne!(original.cache_key(), compressed.cache_key());
    }

    #[test]
    fn unknown_or_malformed_targets_are_rejected() {
        assert!(ImportTarget::standard("desktop", ImportRole::Client).is_err());
        assert!(ImportTarget::new(
            "../macos",
            "aarch64",
            ImportRole::Client,
            TextureFormatOverride::Bc,
            4_096,
        )
        .is_err());
        assert!(ImportTarget::new(
            "MacOS",
            "aarch64",
            ImportRole::Client,
            TextureFormatOverride::Bc,
            4_096,
        )
        .is_err());
    }

    #[test]
    fn deserialization_applies_target_validation() {
        let malformed = r#"
platform = "../macos"
architecture = "aarch64"
role = "client"
texture_format = "bc"
max_texture_size = 4096
"#;
        assert!(toml::from_str::<ImportTarget>(malformed).is_err());

        let zero_size = r#"
platform = "macos"
architecture = "aarch64"
role = "client"
texture_format = "bc"
max_texture_size = 0
"#;
        assert!(toml::from_str::<ImportTarget>(zero_size).is_err());
    }

    #[test]
    fn cache_identity_is_length_delimited() {
        let first = ImportTarget::new(
            "a-b",
            "c",
            ImportRole::Client,
            TextureFormatOverride::Original,
            1,
        )
        .unwrap();
        let second = ImportTarget::new(
            "a",
            "b-c",
            ImportRole::Client,
            TextureFormatOverride::Original,
            1,
        )
        .unwrap();
        assert_ne!(first.cache_key(), second.cache_key());
    }
}
