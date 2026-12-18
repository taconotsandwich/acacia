use serde::{Deserialize, Serialize};

use crate::{AssetRegistryError, Sha256Digest, hash_bytes};

/// The role an import target serves. Editor imports keep editor-only data.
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

    /// The runtime that loads this role's imports: the editor runs the
    /// client runtime.
    pub const fn runtime_role(self) -> RuntimeRole {
        match self {
            Self::Editor | Self::Client => RuntimeRole::Client,
            Self::Server => RuntimeRole::Server,
        }
    }
}

/// The runtime a player product, a native plugin build or a host process
/// is built for: the client, or the dedicated server.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuntimeRole {
    #[default]
    Client,
    Server,
}

impl RuntimeRole {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Client => "client",
            Self::Server => "server",
        }
    }

    pub const fn is_server(self) -> bool {
        matches!(self, Self::Server)
    }
}

impl From<RuntimeRole> for ImportRole {
    fn from(role: RuntimeRole) -> Self {
        match role {
            RuntimeRole::Client => Self::Client,
            RuntimeRole::Server => Self::Server,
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
            "windows" | "linux" | "steamos" | "fedora" | "ubuntu" => ("x86_64", TextureFormatOverride::Bc, 4_096),
            "macos" => ("aarch64", TextureFormatOverride::Bc, 4_096),
            "android" => ("aarch64", TextureFormatOverride::Astc, 2_048),
            "ios" | "ios-sim" => ("aarch64", TextureFormatOverride::Astc, 4_096),
            "web" => ("wasm32", TextureFormatOverride::Original, 4_096),
            value => {
                return Err(AssetRegistryError::Import(format!(
                    "unknown import target platform '{value}'"
                )));
            }
        };
        Self::new(platform, architecture, role, texture_format, max_texture_size)
    }

    pub fn for_role(platform: &str, role: ImportRole) -> Result<Self, AssetRegistryError> {
        let mut target = Self::standard(platform, role)?;
        if role == ImportRole::Editor {
            target.texture_format = TextureFormatOverride::Original;
        }
        Ok(target)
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

    pub fn sha256(&self) -> Sha256Digest {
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

fn validate_target_token(name: &str, value: &str) -> Result<(), AssetRegistryError> {
    let mut bytes = value.bytes();
    let starts_canonically = bytes
        .next()
        .is_some_and(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit());
    if !starts_canonically
        || !bytes.all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_' | b'.'))
    {
        return Err(AssetRegistryError::Import(format!(
            "import target {name} '{value}' is not canonical"
        )));
    }
    Ok(())
}

#[cfg(test)]
// Mirrors the module name everywhere but the directory itself. A tracked source
// directory called `target` is matched by the `**/target/` build-output ignore,
// so any tool that filters by those rules -- the remote sync among them -- drops
// the file, and `git add` refuses to re-add it without `--force`.
#[path = "tests/import_target/mod.rs"]
mod tests;
