use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};

use acacia_asset::AssetRegistry;
use acacia_core::AssetId;

use crate::error::BuildError as CliError;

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
        // profile wins. A profile must contain exactly one output per asset.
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
                if let Some(existing) = root_entries.insert(id, path.clone()) {
                    return Err(CliError::Other(format!(
                        "asset {id} has multiple cache outputs in '{}': '{}' and '{}'",
                        root.display(),
                        existing.display(),
                        path.display()
                    )));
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
