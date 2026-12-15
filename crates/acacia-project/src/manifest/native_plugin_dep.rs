use std::collections::{BTreeMap, HashMap};
use std::ffi::OsStr;
use std::path::Path;

use acacia_dylib::prebuilt_library::prebuilt_library_file_name;
use serde::Deserialize;

use super::{ManifestError, validate_bundle_path};
use crate::native_plugin_features::NativePluginFeatures;

/// One `[native_plugins]` entry: a crate the engine builds, or a library the
/// project ships already built for each target.
#[derive(Debug, Clone, Deserialize)]
#[serde(try_from = "RawNativePluginDep")]
pub struct NativePluginDep {
    pub source: NativePluginSource,
    pub importers: bool,
    /// Load this plugin in the editor process too. Off by default, since a
    /// plugin that crashes takes the editor down with it.
    pub editor: bool,
}

#[derive(Debug, Clone)]
pub enum NativePluginSource {
    /// A Cargo crate directory, built with these features.
    Crate {
        path: String,
        features: NativePluginFeatures,
    },
    /// A built library per Rust target triple, each a project-relative path.
    Library(BTreeMap<String, String>),
}

impl NativePluginDep {
    /// The crate directory of a plugin the engine builds; `None` for one the
    /// project ships built.
    pub fn crate_path(&self) -> Option<&str> {
        match &self.source {
            NativePluginSource::Crate { path, .. } => Some(path),
            NativePluginSource::Library(_) => None,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawNativePluginDep {
    path: Option<String>,
    library: Option<BTreeMap<String, String>>,
    importers: bool,
    #[serde(default)]
    editor: bool,
    #[serde(rename = "default-features")]
    default_features: Option<bool>,
    features: Option<Vec<String>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
enum NativePluginDepParseError {
    #[error("a native plugin `library` is already built, so it takes no `features` or `default-features`")]
    LibraryWithFeatures,
    #[error(
        "a native plugin sets exactly one of `path`, its crate directory, or `library`, its built library per target"
    )]
    InvalidSourceCombination,
}

impl TryFrom<RawNativePluginDep> for NativePluginDep {
    type Error = NativePluginDepParseError;

    fn try_from(raw: RawNativePluginDep) -> Result<Self, Self::Error> {
        let source = match (raw.path, raw.library) {
            (Some(path), None) => NativePluginSource::Crate {
                path,
                features: NativePluginFeatures {
                    default_features: raw.default_features.unwrap_or(true),
                    features: raw.features.unwrap_or_default(),
                },
            },
            (None, Some(library)) if raw.default_features.is_none() && raw.features.is_none() => {
                NativePluginSource::Library(library)
            }
            (None, Some(_)) => return Err(NativePluginDepParseError::LibraryWithFeatures),
            _ => return Err(NativePluginDepParseError::InvalidSourceCombination),
        };
        Ok(Self {
            source,
            importers: raw.importers,
            editor: raw.editor,
        })
    }
}

/// The checks a built library's entry needs before any file is read: each
/// listed path stays in the project and is named as the loader will find it.
pub(super) fn validate_native_plugin_libraries(
    plugins: &HashMap<String, NativePluginDep>,
) -> Result<(), ManifestError> {
    for (key, plugin) in plugins {
        let NativePluginSource::Library(libraries) = &plugin.source else {
            continue;
        };
        let invalid = |reason: String| ManifestError::InvalidNativePluginLibrary {
            plugin: key.clone(),
            reason,
        };
        if libraries.is_empty() {
            return Err(invalid("`library` lists no target".to_owned()));
        }
        if key.contains('.') {
            return Err(invalid(
                "the key names a built library's file and entry, so it cannot contain '.'".to_owned(),
            ));
        }
        for (target, path) in libraries {
            validate_bundle_path(format!("native_plugins.{key}.library.{target}"), path)?;
            let expected = prebuilt_library_file_name(key, target)
                .ok_or_else(|| invalid(format!("target {target} cannot load native plugin libraries")))?;
            if Path::new(&path.replace('\\', "/")).file_name() != Some(OsStr::new(&expected)) {
                return Err(invalid(format!(
                    "the library for {target} must be named '{expected}', the name its entry is found by"
                )));
            }
        }
    }
    Ok(())
}
