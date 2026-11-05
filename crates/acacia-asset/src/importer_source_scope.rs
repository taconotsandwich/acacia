use std::path::Path;

use crate::AssetKey;

use super::{ImporterCatalogEntry, ImporterCatalogError, normalize_importer_extension};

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

    pub fn owns_source(&self, path: &Path) -> bool {
        let Some(extension) = path
            .extension()
            .and_then(|extension| extension.to_str())
            .and_then(normalize_importer_extension)
        else {
            return false;
        };
        self.metadata().extensions.contains(&extension)
            && (!self.editor_only_extensions.contains(&extension)
                || path.to_str().is_some_and(|path| {
                    AssetKey::parse(path)
                        .or_else(|_| AssetKey::project(path))
                        .is_ok_and(|key| key.is_editor_only())
                }))
    }
}
