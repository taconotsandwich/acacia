use std::collections::HashSet;
use std::path::{Path, PathBuf};

use acacia_asset::AssetRegistryError;

use super::ImportPipeline;

impl ImportPipeline {
    pub(super) fn discover_importable_files(&self) -> Result<Vec<PathBuf>, AssetRegistryError> {
        let files = collect_files(&self.asset_dir)?;
        let mut importable_files = files
            .into_iter()
            .filter(|file_path| self.has_importer_for_path(file_path))
            .collect::<Vec<_>>();

        // Filter out files claimed as inputs by another importer. When a
        // descriptor file (e.g. `.tilesetimport`, `.spriteatlas`) declares a
        // sibling source (typically a PNG) via `input_files_for`, that sibling
        // is logically owned by the descriptor. Importing it again as a
        // standalone asset would duplicate work and can bypass per-format
        // descriptor settings.
        let claimed_inputs = self.claimed_importer_inputs(&importable_files);
        importable_files.retain(|path| !claimed_inputs.contains(path));

        // Stable ordering by extension priority: importers that produce
        // subassets run before importers that resolve references to them.
        importable_files.sort_by(|a, b| {
            let priority_a = extension_import_priority(a);
            let priority_b = extension_import_priority(b);
            priority_a
                .cmp(&priority_b)
                .then_with(|| a.to_string_lossy().cmp(&b.to_string_lossy()))
        });

        Ok(importable_files)
    }

    fn claimed_importer_inputs(&self, importable_files: &[PathBuf]) -> HashSet<PathBuf> {
        let mut claimed = HashSet::new();
        for file_path in importable_files {
            let ext = file_path.extension().and_then(|e| e.to_str()).unwrap_or("");
            for importer in &self.importers {
                if importer.extensions().contains(&ext) {
                    for input in importer.input_files_for(file_path, &self.asset_dir) {
                        if &input != file_path {
                            claimed.insert(input);
                        }
                    }
                }
            }
        }
        claimed
    }

    fn has_importer_for_path(&self, path: &Path) -> bool {
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        self.importers
            .iter()
            .any(|importer| importer.extensions().contains(&ext))
    }
}

/// Recursively collect all files under a directory, skipping hidden
/// (dot-prefixed) files and directories. Tool caches living inside the asset
/// tree, most notably the script build's `assets/scripts/.acacia-cache/`
/// `obj/` artifacts, must never be indexed as project assets.
fn collect_files(dir: &Path) -> Result<Vec<PathBuf>, AssetRegistryError> {
    let mut files = Vec::new();
    collect_files_inner(dir, &mut files)?;
    files.sort_by_key(|path| path.to_string_lossy().to_string());
    Ok(files)
}

/// Lower numbers import earlier. Source-producing extensions (`png`,
/// `spriteatlas`) sort before reference-resolving typed data assets. Everything
/// else falls into the middle bucket and keeps its alphabetical order.
fn extension_import_priority(path: &Path) -> u8 {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "png" | "jpg" | "jpeg" | "tga" | "bmp" | "hdr" | "exr" | "webp" | "gif" | "tif"
        | "tiff" | "spriteatlas" => 0,
        _ => 1,
    }
}

fn collect_files_inner(dir: &Path, files: &mut Vec<PathBuf>) -> Result<(), AssetRegistryError> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if is_hidden(&path) {
            continue;
        }
        if path.is_dir() {
            collect_files_inner(&path, files)?;
        } else {
            files.push(path);
        }
    }
    Ok(())
}

/// True for dot-prefixed file or directory names (`.acacia-cache`,
/// `.gitignore`, ...).
fn is_hidden(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.starts_with('.'))
}
