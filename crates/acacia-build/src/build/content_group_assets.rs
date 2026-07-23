use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};

use acacia_asset::{
    import_record_outputs_are_valid, read_target_import_manifest, target_cache_dir, AssetRegistry,
    ImportManifest, ImportTarget, ManifestOutput,
};
use acacia_core::AssetId;

use crate::error::BuildError as CliError;

/// Return every editor-only Graph node-view asset and the project-local CSS
/// files linked by those views. These IDs are source-side editor presentation,
/// never runtime UI, so content-group packing must omit them even when a broad
/// project label explicitly includes them.
pub(super) fn editor_only_graph_view_asset_ids(
    registry: &AssetRegistry,
    output_index: &ImportOutputIndex,
) -> Result<HashSet<AssetId>, CliError> {
    let mut excluded = HashSet::new();
    for entry in registry.all_entries() {
        if !entry
            .labels()
            .iter()
            .any(|label| label.starts_with("graph-view:"))
        {
            continue;
        }
        excluded.insert(entry.id());

        let cache_file = output_index.lookup(entry.id())?.ok_or_else(|| {
            CliError::Other(format!(
                "Graph view '{}' has no recorded import output for target '{}'",
                entry.path(),
                output_index.target.cache_key()
            ))
        })?;
        let markup = std::fs::read_to_string(cache_file)?;
        let source_path = entry
            .path()
            .split_once('#')
            .map(|(path, _)| path)
            .unwrap_or(entry.path());
        let source_dir = Path::new(source_path).parent().unwrap_or(Path::new(""));
        for href in linked_stylesheet_hrefs(&markup) {
            if href.contains("://") || Path::new(&href).is_absolute() {
                return Err(CliError::Other(format!(
                    "Graph view '{}' links non-project stylesheet '{href}'",
                    entry.path()
                )));
            }
            let Some(linked_path) = normalize_project_path(&source_dir.join(&href)) else {
                return Err(CliError::Other(format!(
                    "Graph view '{}' links stylesheet outside the project: '{href}'",
                    entry.path()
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
                    entry.path()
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
                excluded.insert(linked.id());
            }
        }
    }
    Ok(excluded)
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

/// Strict view of the generated import manifest for one exact target.
/// Artifact locations come only from the import record that produced them;
/// cache filenames and other targets are never probed.
pub(super) struct ImportOutputIndex {
    target_cache_dir: PathBuf,
    cache_root: PathBuf,
    target: ImportTarget,
    manifest: ImportManifest,
}

impl ImportOutputIndex {
    pub(super) fn load(cache_dir: &Path, target: &ImportTarget) -> Result<Self, CliError> {
        let manifest = read_target_import_manifest(cache_dir, target)
            .map_err(|error| CliError::Other(format!("failed to load import manifest: {error}")))?
            .ok_or_else(|| {
                CliError::Other("failed to read import manifest: missing".to_string())
            })?;
        let cache_root = std::fs::canonicalize(cache_dir).map_err(|error| {
            CliError::Other(format!(
                "failed to resolve import cache root '{}': {error}",
                cache_dir.display()
            ))
        })?;
        let target_cache_dir = target_cache_dir(&cache_root, target);
        let index = Self {
            target_cache_dir,
            cache_root,
            target: target.clone(),
            manifest,
        };
        for record in index.manifest.all_records() {
            for output in &record.outputs {
                index.resolve_output(output)?;
            }
            if !import_record_outputs_are_valid(cache_dir, target, record).map_err(|error| {
                CliError::Other(format!(
                    "failed to validate import outputs for '{}' in target '{}': {error}",
                    record.source_path,
                    target.cache_key()
                ))
            })? {
                return Err(CliError::Other(format!(
                    "import outputs for '{}' in target '{}' failed exact cache validation",
                    record.source_path,
                    target.cache_key()
                )));
            }
        }
        Ok(index)
    }

    pub(super) fn lookup(&self, asset_id: AssetId) -> Result<Option<PathBuf>, CliError> {
        self.manifest
            .output(asset_id)
            .map(|output| self.resolve_output(output))
            .transpose()
    }

    fn resolve_output(&self, output: &ManifestOutput) -> Result<PathBuf, CliError> {
        let recorded = PathBuf::from(&output.output_path);
        let resolved = std::fs::canonicalize(&recorded).map_err(|error| {
            CliError::Other(format!(
                "import manifest output {} for target '{}' is missing at '{}': {error}",
                output.asset_id,
                self.target.cache_key(),
                recorded.display()
            ))
        })?;
        if !resolved.is_file() {
            return Err(CliError::Other(format!(
                "import manifest output {} for target '{}' is not a file: '{}'",
                output.asset_id,
                self.target.cache_key(),
                resolved.display()
            )));
        }
        if !resolved.starts_with(&self.cache_root) {
            return Err(CliError::Other(format!(
                "import manifest output {} for target '{}' escapes cache root '{}': '{}'",
                output.asset_id,
                self.target.cache_key(),
                self.cache_root.display(),
                resolved.display()
            )));
        }
        let relative = resolved
            .strip_prefix(&self.target_cache_dir)
            .map_err(|_| {
                CliError::Other(format!(
                    "import manifest output {} for target '{}' is outside active target directory '{}': '{}'",
                    output.asset_id,
                    self.target.cache_key(),
                    self.target_cache_dir.display(),
                    recorded.display()
                ))
            })?;
        if relative.as_os_str().is_empty()
            || relative
                .components()
                .any(|component| !matches!(component, Component::Normal(_)))
        {
            return Err(CliError::Other(format!(
                "import manifest output {} for target '{}' is not an artifact path under '{}': '{}'",
                output.asset_id,
                self.target.cache_key(),
                self.target_cache_dir.display(),
                recorded.display()
            )));
        }
        Ok(resolved)
    }
}
