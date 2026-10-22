//! Harvested schemas for editable `.acaciadata` data assets.
//!
//! Project data schemas come from two sibling build artifacts in the editor's
//! scripts-native output. `data_manifest.json` contains C# `AcaciaData`
//! subclasses harvested by `Acacia.Weaver --metadata`, while
//! `native_data_manifest.json` contains Rust `#[data]` types published by the
//! editor runtime. [`DataAssetManifest::load`] reads and merges both so the
//! inspector and the "New Data Asset" picker share one language-neutral lookup.
//!
//! C# files identify their type with the bare class name. Rust files instead use
//! the crate-qualified catalog id published by the plugin (for example,
//! `mygame.weaponstats`). [`DataTypeSchema::catalog_id`] is therefore present
//! only for Rust schemas; lookup never invents a Rust-style id for C# types.
//!
//! The manifests list every field their runtimes can populate. Asset-reference
//! fields retain the descriptor metadata used by the inspector's filtered
//! reference picker, while a reference without a declared asset type remains
//! unfiltered.

use std::path::Path;

use acacia_api_desc::FieldType;

mod builtins;
mod json;
mod merge;

#[cfg(test)]
#[path = "../tests/data_fields/mod.rs"]
mod tests;

pub use crate::project::DATA_MANIFEST_FILE;
pub use builtins::builtin_engine_data_schema;

/// One editable field on a data-asset type: the TOML key it reads and writes,
/// and the value type that drives inspector widgets and validation.
#[derive(Clone, Debug, PartialEq)]
pub struct DataFieldDescriptor {
    /// The TOML key in the `.acaciadata` document. This is the C# `tomlKey` or
    /// the verbatim Rust `#[field]` name.
    pub key: String,
    /// The field's value type (widget kind and parsing contract).
    pub ty: FieldType,
    /// The value a new asset of the type starts with, when the schema states
    /// one. A new asset otherwise starts at the zero of [`Self::ty`].
    pub default: Option<toml::Value>,
}

/// The editable schema for one concrete C# or Rust data-asset type.
#[derive(Clone, Debug, PartialEq)]
pub struct DataTypeSchema {
    /// The language-native qualified name, such as
    /// `Game.Scripts.WeaponStatsData` or `mygame::WeaponStats`.
    pub full_name: String,
    /// The short class or type name used for display. It is also the C# file
    /// header, but Rust files use [`Self::catalog_id`] instead.
    pub name: String,
    /// The registration identity carried by the source manifest.
    pub type_id: u64,
    /// The crate-qualified `.acaciadata` header for a Rust type. C# types have
    /// no catalog id and store `None`.
    pub catalog_id: Option<String>,
    /// Ordered editable fields.
    pub fields: Vec<DataFieldDescriptor>,
}

impl DataTypeSchema {
    fn matches_header(&self, type_header: &str) -> bool {
        self.lookup_keys().any(|key| key == type_header)
    }

    fn authored_header(&self) -> &str {
        self.catalog_id.as_deref().unwrap_or(&self.name)
    }

    pub(super) fn lookup_keys(&self) -> impl Iterator<Item = &str> {
        [
            Some(self.name.as_str()),
            Some(self.full_name.as_str()),
            self.catalog_id.as_deref(),
        ]
        .into_iter()
        .flatten()
    }
}

/// Parsed and merged project data schemas. Empty when neither toolchain has
/// produced a data manifest yet.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DataAssetManifest {
    types: Vec<DataTypeSchema>,
}

impl DataAssetManifest {
    /// Find the schema whose real authored header, short name, or qualified
    /// language name matches `type_header`.
    pub fn lookup(&self, type_header: &str) -> Option<&DataTypeSchema> {
        self.types
            .iter()
            .find(|schema| schema.matches_header(type_header))
    }

    /// Whether neither source manifest contributed a data type.
    pub fn is_empty(&self) -> bool {
        self.types.is_empty()
    }

    /// The headers written by the "New Data Asset" picker. C# entries
    /// contribute their bare class name; Rust entries contribute their catalog
    /// id, so every returned string resolves through [`Self::lookup`].
    pub fn type_names(&self) -> Vec<String> {
        self.types
            .iter()
            .map(|schema| schema.authored_header().to_owned())
            .collect()
    }

    /// Parse the managed C# `data_manifest.json` body.
    pub fn from_json(text: &str) -> Result<Self, DataManifestError> {
        json::decode_managed(text)
    }

    /// Load and merge `data_manifest.json` and `native_data_manifest.json` from
    /// `scripts_native_dir`. Either file may be absent; only a present invalid
    /// manifest or a cross-language lookup collision is an error.
    pub fn load(scripts_native_dir: &Path) -> Result<Self, DataManifestError> {
        merge::load(scripts_native_dir)
    }
}

/// Why project data manifests could not be turned into one schema space. The
/// inspector treats every variant as "no editable schema available" and falls
/// back to its graceful-degradation hint.
#[derive(Debug, thiserror::Error)]
pub enum DataManifestError {
    #[error("failed to read data manifest {path}: {message}")]
    Io { path: String, message: String },

    #[error("data manifest `{manifest}` is invalid: {message}")]
    Parse {
        manifest: &'static str,
        message: String,
    },

    #[error(
        "unsupported data manifest schema version {found} in `{manifest}`; expected v{expected}"
    )]
    UnsupportedVersion {
        manifest: &'static str,
        found: u32,
        expected: u32,
    },

    #[error(
        "data type lookup key `{key}` is claimed by C# type `{managed_type}` from \
         `{managed_manifest}` and Rust type `{native_type}` from `{native_manifest}`"
    )]
    CrossLanguageCollision {
        key: String,
        managed_type: String,
        managed_manifest: &'static str,
        native_type: String,
        native_manifest: &'static str,
    },
}
