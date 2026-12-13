use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};

use acacia_asset::{AssetRegistry, ImportTarget, ProjectImportStore};
use acacia_core::AssetId;

use crate::error::BuildError as CliError;

pub(super) fn validate_ui_payload(path: &str, type_name: &str, bytes: &[u8]) -> Result<(), CliError> {
    if type_name == "acacia.uicore.compileduidocument" {
        compiled_ui_stylesheet_links("UI document", path, bytes, |error| {
            CliError::Other(format!(
                "UI document '{path}' is incompatible with this runtime: {error}. Rebuild acacia-import-worker with this engine checkout and import the project again."
            ))
        })?;
    }
    Ok(())
}

/// Decode a compiled UI document and return the stylesheets it links.
/// `decode_error` reports bytes that do not decode.
#[cfg(feature = "acacia-ui")]
fn compiled_ui_stylesheet_links(
    _kind: &str,
    _path: &str,
    bytes: &[u8],
    decode_error: impl FnOnce(String) -> CliError,
) -> Result<Vec<String>, CliError> {
    let compiled =
        acacia_ui_core::CompiledUiDocument::from_bytes(bytes).map_err(|error| decode_error(error.to_string()))?;
    Ok(compiled
        .stylesheet_links()
        .iter()
        .map(|link| compiled.string(link.href).to_owned())
        .collect())
}

/// acacia-build links acacia-ui-core only with the acacia-ui package; a build
/// without it fails on a compiled UI document. `kind` and `path` name the
/// asset in diagnostics.
#[cfg(not(feature = "acacia-ui"))]
fn compiled_ui_stylesheet_links(
    kind: &str,
    path: &str,
    _bytes: &[u8],
    _decode_error: impl FnOnce(String) -> CliError,
) -> Result<Vec<String>, CliError> {
    Err(CliError::Other(format!(
        "{kind} '{path}' needs the acacia-ui engine package, which this build does not compile"
    )))
}

/// Return every asset a player build leaves out: the assets in editor
/// folders (see [`acacia_asset::AssetKey::is_editor_only`]) and the
/// editor-only Graph node views with the stylesheets they link.
pub(super) fn editor_only_asset_ids(
    registry: &AssetRegistry,
    output_index: &ImportOutputIndex,
) -> Result<HashSet<AssetId>, CliError> {
    let mut excluded = editor_only_graph_view_asset_ids(registry, output_index)?;
    excluded.extend(
        registry
            .all_entries()
            .iter()
            .filter(|entry| entry.key().is_editor_only())
            .map(|entry| entry.id()),
    );
    Ok(excluded)
}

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
        if !entry.labels().iter().any(|label| label.starts_with("graph-view:")) {
            continue;
        }
        excluded.insert(entry.id());

        let compiled = output_index.read(entry.id())?.ok_or_else(|| {
            CliError::Other(format!(
                "Graph view '{}' has no recorded import output for target '{}'",
                entry.path(),
                output_index.target.cache_key()
            ))
        })?;
        let stylesheet_links = compiled_ui_stylesheet_links("Graph view", entry.path(), &compiled, |error| {
            CliError::Other(format!(
                "Graph view '{}' is not a compiled UI document: {error}",
                entry.path()
            ))
        })?;
        let source_path = entry
            .path()
            .split_once('#')
            .map(|(path, _)| path)
            .unwrap_or(entry.path());
        let source_dir = Path::new(source_path).parent().unwrap_or(Path::new(""));
        for href in &stylesheet_links {
            if href.contains("://") || Path::new(href).is_absolute() {
                return Err(CliError::Other(format!(
                    "Graph view '{}' links non-project stylesheet '{href}'",
                    entry.path()
                )));
            }
            let Some(linked_path) = normalize_project_path(&source_dir.join(href)) else {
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

/// Strict view of the generated import manifest for one exact target.
/// Object locations come only from the import record that produced them;
/// cache filenames and other targets are never probed.
pub(super) struct ImportOutputIndex {
    target: ImportTarget,
    store: ProjectImportStore,
}

impl ImportOutputIndex {
    pub(super) fn load(project_root: &Path, target: &ImportTarget) -> Result<Self, CliError> {
        let store = ProjectImportStore::open(project_root).map_err(super::import_lifetime::import_store_error)?;
        let manifest = store.manifest(target).ok_or_else(|| {
            CliError::Other(format!(
                "failed to load import target '{}': missing",
                target.cache_key()
            ))
        })?;
        for record in manifest.all_records() {
            let source_key = record.action.primary().source_key();
            if !store.record_outputs_are_valid(record).map_err(|error| {
                CliError::Other(format!(
                    "failed to validate import outputs for '{}' in target '{}': {error}",
                    source_key,
                    target.cache_key()
                ))
            })? {
                return Err(CliError::Other(format!(
                    "import outputs for '{}' in target '{}' failed immutable object validation",
                    source_key,
                    target.cache_key()
                )));
            }
        }
        Ok(Self {
            target: target.clone(),
            store,
        })
    }

    pub(super) fn store(&self) -> &ProjectImportStore {
        &self.store
    }

    pub(super) fn registry(&self) -> &AssetRegistry {
        self.store.registry()
    }

    pub(super) fn read(&self, asset_id: AssetId) -> Result<Option<Vec<u8>>, CliError> {
        self.store
            .read_output(&self.target, asset_id)
            .map_err(|error| CliError::Other(format!("failed to read import output: {error}")))
    }

    pub(super) fn is_build_only(&self, asset_id: AssetId) -> bool {
        self.store
            .manifest(&self.target)
            .is_some_and(|manifest| manifest.is_build_only(asset_id))
    }

    /// Assets that `asset_id` declares as its dependencies in this exact
    /// target's published import output. An id the manifest does not publish
    /// declares nothing.
    pub(super) fn dependencies(&self, asset_id: AssetId) -> Vec<AssetId> {
        self.store
            .manifest(&self.target)
            .and_then(|manifest| manifest.published_output(asset_id))
            .map(|output| output.dependencies)
            .unwrap_or_default()
    }
}
