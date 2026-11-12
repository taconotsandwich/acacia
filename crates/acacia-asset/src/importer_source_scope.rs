use std::path::Path;

use crate::AssetKey;

use super::{
    ImporterCatalog, ImporterCatalogEntry, ImporterCatalogError, normalize_importer_extension,
};

const CARGO_MANIFEST: &str = "Cargo.toml";

impl ImporterCatalogEntry {
    pub fn with_editor_only_extensions(
        mut self,
        extensions: Vec<String>,
    ) -> Result<Self, ImporterCatalogError> {
        let mut restricted = Vec::new();
        for extension in extensions {
            let normalized = normalize_importer_extension(&extension)
                .filter(|extension| self.metadata().extensions.contains(extension));
            let Some(normalized) = normalized else {
                return Err(ImporterCatalogError::InvalidEditorOnlyExtension {
                    id: self.metadata().id.clone(),
                    extension,
                });
            };
            if restricted.contains(&normalized) {
                return Err(ImporterCatalogError::DuplicateDeclaredExtension {
                    id: self.metadata().id.clone(),
                    extension: normalized,
                });
            }
            restricted.push(normalized);
        }
        restricted.sort();
        self.editor_only_extensions = restricted;
        Ok(self)
    }

    pub fn editor_only_extensions(&self) -> &[String] {
        &self.editor_only_extensions
    }

    /// Whether this importer claims `path` as one of its sources.
    ///
    /// A Cargo manifest is never a source, whatever its extension: it belongs
    /// to the script crate the build compiles, not to the project's assets.
    pub fn owns_source(&self, path: &Path) -> bool {
        if path.file_name().is_some_and(|name| name == CARGO_MANIFEST) {
            return false;
        }
        let Some(extension) = path
            .extension()
            .and_then(|extension| extension.to_str())
            .and_then(normalize_importer_extension)
        else {
            return false;
        };
        self.metadata().extensions.contains(&extension)
            && (!self.editor_only_extensions.contains(&extension)
                || source_key(path).is_some_and(|key| key.is_editor_only()))
    }
}

impl ImporterCatalog {
    /// Keeps every file inside the given script crate directories out of
    /// import, whatever its extension. Like its Cargo manifest, what a script
    /// crate holds, its build output included, belongs to the crate the build
    /// compiles, and code that needs one of those files embeds it.
    pub fn with_script_crates(
        mut self,
        mut script_crates: Vec<AssetKey>,
    ) -> Result<Self, ImporterCatalogError> {
        if let Some(key) = script_crates.iter().find(|key| !is_asset_directory(key)) {
            return Err(ImporterCatalogError::InvalidScriptCrate {
                key: key.to_string(),
            });
        }
        script_crates.sort();
        script_crates.dedup();
        self.script_crates = script_crates;
        Ok(self)
    }

    /// The script crate directories below the project's assets, sorted.
    pub fn script_crates(&self) -> &[AssetKey] {
        &self.script_crates
    }

    /// Whether `entry` imports `path` in this catalog: it owns the file's
    /// extension and folder scope, and the file lies in no script crate.
    pub fn claims_source(&self, entry: &ImporterCatalogEntry, path: &Path) -> bool {
        entry.owns_source(path) && !self.in_script_crate(path)
    }

    fn in_script_crate(&self, path: &Path) -> bool {
        !self.script_crates.is_empty()
            && source_key(path).is_some_and(|key| {
                key.scheme() == "project"
                    && self.script_crates.iter().any(|directory| {
                        key.path_without_scheme()
                            .strip_prefix(directory.path_without_scheme())
                            .is_some_and(|rest| rest.starts_with('/'))
                    })
            })
    }
}

/// The asset key `path` names, given as a key or as a project path.
fn source_key(path: &Path) -> Option<AssetKey> {
    let path = path.to_str()?;
    AssetKey::parse(path)
        .or_else(|_| AssetKey::project(path))
        .ok()
}

/// Whether `key` names a directory below the project's `assets` folder.
fn is_asset_directory(key: &AssetKey) -> bool {
    key.scheme() == "project"
        && key.fragment().is_none()
        && key
            .path_without_scheme()
            .strip_prefix("assets/")
            .is_some_and(|rest| !rest.is_empty())
}
