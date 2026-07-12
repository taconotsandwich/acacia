use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};

use acacia_asset::AssetRegistry;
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
    let source_path = path.split_once('#').map(|(path, _)| path).unwrap_or(path);
    let cached_acaciadata_type = source_path
        .ends_with(".acaciadata")
        .then(|| acacia_asset::read_acaciadata_type_header(cache_file))
        .flatten();
    if let Some(type_name) = explicit {
        if type_name.trim().is_empty() {
            return Err(CliError::Other(format!(
                "asset '{path}' has an empty registry type_name"
            )));
        }
        if type_name == "Graph" || cached_acaciadata_type.as_deref() == Some("Graph") {
            return Err(raw_graph_product_error(path));
        }
        return Ok(type_name.to_string());
    }
    if source_path.ends_with(".acaciadata") {
        // A registry entry may predate type_name capture (e.g. scaffold-written
        // path-only entries). The authoritative type is the `.acaciadata`
        // `type = "..."` header, which the copy importer also reads; the cache
        // file is a verbatim copy, so derive the type from it rather than failing.
        if let Some(type_name) = cached_acaciadata_type {
            if !type_name.trim().is_empty() {
                if type_name == "Graph" {
                    return Err(raw_graph_product_error(path));
                }
                return Ok(type_name);
            }
        }
        return Err(CliError::Other(format!(
            "asset '{path}' is .acaciadata but has no registry type_name and no `type` header"
        )));
    }
    Ok(type_name_from_path(path).to_string())
}

/// Return every editor-only Graph node-view asset and the project-local CSS
/// files linked by those views. These IDs are source-side editor presentation,
/// never runtime UI, so content-group packing must omit them even when a broad
/// project label explicitly includes them.
pub(super) fn editor_only_graph_view_asset_ids(
    project_dir: &Path,
    registry: &AssetRegistry,
    cache_index: &CacheFileIndex,
) -> Result<HashSet<AssetId>, CliError> {
    let mut excluded = HashSet::new();
    for entry in registry.all_entries() {
        if !entry
            .labels
            .iter()
            .any(|label| label.starts_with("graph-view:"))
        {
            continue;
        }
        excluded.insert(entry.id);

        let markup = if let Some(source_file) = registry_source_file(project_dir, &entry.path) {
            std::fs::read_to_string(source_file)?
        } else if let Some(cache_file) = cache_index.lookup(entry.id) {
            // UIDocument import is copy-through, so a stale cache still lets us
            // discover and exclude its linked editor stylesheet closure.
            std::fs::read_to_string(cache_file)?
        } else {
            // The root itself remains excluded. With neither source nor cache,
            // there is no markup from which a linked runtime candidate could be
            // discovered and no template product that can enter the build.
            continue;
        };
        let source_path = entry
            .path
            .split_once('#')
            .map(|(path, _)| path)
            .unwrap_or(&entry.path);
        let source_dir = Path::new(source_path).parent().unwrap_or(Path::new(""));
        for href in linked_stylesheet_hrefs(&markup) {
            if href.contains("://") || Path::new(&href).is_absolute() {
                return Err(CliError::Other(format!(
                    "Graph view '{}' links non-project stylesheet '{href}'",
                    entry.path
                )));
            }
            let Some(linked_path) = normalize_project_path(&source_dir.join(&href)) else {
                return Err(CliError::Other(format!(
                    "Graph view '{}' links stylesheet outside the project: '{href}'",
                    entry.path
                )));
            };
            let linked_path = linked_path.to_string_lossy().replace('\\', "/");
            if Path::new(&linked_path)
                .extension()
                .and_then(|extension| extension.to_str())
                != Some("css")
            {
                return Err(CliError::Other(format!(
                    "Graph view '{}' stylesheet '{href}' must resolve to .css",
                    entry.path
                )));
            }
            if let Some(linked) = registry
                .lookup_by_path(&linked_path)
                .or_else(|| {
                    linked_path
                        .strip_prefix("assets/")
                        .and_then(|path| registry.lookup_by_path(path))
                })
                .or_else(|| registry.lookup_by_path(&format!("assets/{linked_path}")))
            {
                excluded.insert(linked.id);
            }
        }
    }
    Ok(excluded)
}

fn registry_source_file(project_dir: &Path, source: &str) -> Option<PathBuf> {
    let source = source
        .split_once('#')
        .map(|(source, _)| source)
        .unwrap_or(source);
    [
        project_dir.join(source),
        project_dir.join("assets").join(source),
    ]
    .into_iter()
    .find(|candidate| candidate.is_file())
}

fn normalize_project_path(path: &Path) -> Option<PathBuf> {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::Normal(part) => normalized.push(part),
            Component::ParentDir => {
                if !normalized.pop() {
                    return None;
                }
            }
            Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    Some(normalized)
}

fn linked_stylesheet_hrefs(markup: &str) -> Vec<String> {
    acacia_ui_core::parse_html(markup)
        .nodes
        .into_iter()
        .filter(|node| node.tag.eq_ignore_ascii_case("link"))
        .filter(|node| {
            node.attribute("rel")
                .is_some_and(|value| value.eq_ignore_ascii_case("stylesheet"))
        })
        .filter_map(|node| node.attribute("href").map(str::trim).map(str::to_string))
        .filter(|href| !href.is_empty())
        .collect()
}

fn raw_graph_product_error(path: &str) -> CliError {
    CliError::Other(format!(
        "asset '{path}' still has runtime type 'Graph'; Graph .acaciadata is editor source and must be compiled to a domain runtime artifact before packing"
    ))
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
