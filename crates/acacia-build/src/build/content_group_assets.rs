use std::path::{Path, PathBuf};

use acacia_core::AssetId;

use crate::error::BuildError as CliError;

/// Derive a simple type name from the file extension of the asset's source path.
pub(super) fn type_name_from_path(path: &str) -> &str {
    let path = path.split_once('#').map(|(path, _)| path).unwrap_or(path);
    let ext = path.rsplit('.').next().unwrap_or("");
    if let Some(kind) = acacia_asset::asset_kind_for_extension(ext) {
        return kind;
    }
    match ext {
        "png" | "jpg" | "jpeg" | "tga" | "bmp" | "hdr" | "exr" | "webp" | "gif" | "tif"
        | "tiff" => "Texture",
        "wav" | "ogg" | "mp3" | "flac" => "AudioClip",
        "acmorph" | "morph" => "MorphTargetData",
        "acacia" => "Node",
        "txt" | "json" | "toml" | "yaml" => "TextAsset",
        _ => "BinaryAsset",
    }
}

pub(super) fn type_name_for_registry_entry(
    path: &str,
    explicit: Option<&str>,
    cache_file: &Path,
) -> Result<String, CliError> {
    if let Some(type_name) = explicit {
        if type_name.trim().is_empty() {
            return Err(CliError::Other(format!(
                "asset '{path}' has an empty registry type_name"
            )));
        }
        return Ok(type_name.to_string());
    }
    if path
        .split_once('#')
        .map(|(path, _)| path)
        .unwrap_or(path)
        .ends_with(".acaciadata")
    {
        // A registry entry may predate type_name capture (e.g. scaffold-written
        // path-only entries). The authoritative type is the `.acaciadata`
        // `type = "..."` header, which the copy importer also reads; the cache
        // file is a verbatim copy, so derive the type from it rather than failing.
        if let Some(type_name) = acacia_asset::read_acaciadata_type_header(cache_file) {
            if !type_name.trim().is_empty() {
                return Ok(type_name);
            }
        }
        return Err(CliError::Other(format!(
            "asset '{path}' is .acaciadata but has no registry type_name and no `type` header"
        )));
    }
    Ok(type_name_from_path(path).to_string())
}

/// Index of cache files by [`AssetId`]. Built with one `read_dir` per
/// profile root so content-group packing does `O(1)` per-asset lookup
/// instead of repeatedly scanning large cache directories.
pub(super) struct CacheFileIndex {
    by_id: std::collections::HashMap<AssetId, PathBuf>,
}

impl CacheFileIndex {
    pub(super) fn build(cache_dir: &Path, primary_profile: &str) -> Result<Self, CliError> {
        let mut roots: Vec<PathBuf> = Vec::new();
        roots.push(cache_dir.join(primary_profile));
        if cache_dir.exists() {
            for entry in std::fs::read_dir(cache_dir)? {
                let entry = entry?;
                if entry.path().is_dir() && entry.file_name() != primary_profile {
                    roots.push(entry.path());
                }
            }
        }
        roots.push(cache_dir.to_path_buf());

        // Profile-precedence: later roots only fill in misses, so the target
        // profile wins. Within a single root, prefer `.bin` over sibling
        // outputs to preserve the legacy extension choice.
        let mut by_id: std::collections::HashMap<AssetId, PathBuf> =
            std::collections::HashMap::new();
        for root in roots {
            if !root.exists() {
                continue;
            }
            let read = match std::fs::read_dir(&root) {
                Ok(r) => r,
                Err(_) => continue,
            };
            let mut root_entries: std::collections::HashMap<AssetId, PathBuf> =
                std::collections::HashMap::new();
            for entry in read {
                let Ok(entry) = entry else { continue };
                let path = entry.path();
                if !path.is_file() {
                    continue;
                }
                let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                    continue;
                };
                let Some((id_str, _ext)) = name.split_once('.') else {
                    continue;
                };
                let Ok(id) = id_str.parse::<AssetId>() else {
                    continue;
                };
                if by_id.contains_key(&id) {
                    continue;
                }
                let prefer = name.ends_with(".bin");
                match root_entries.get(&id) {
                    Some(existing) if !prefer => {
                        let _ = existing;
                        continue;
                    }
                    _ => {
                        root_entries.insert(id, path);
                    }
                }
            }
            for (id, path) in root_entries {
                by_id.entry(id).or_insert(path);
            }
        }
        Ok(CacheFileIndex { by_id })
    }

    pub(super) fn lookup(&self, asset_id: AssetId) -> Option<PathBuf> {
        self.by_id.get(&asset_id).cloned()
    }
}
