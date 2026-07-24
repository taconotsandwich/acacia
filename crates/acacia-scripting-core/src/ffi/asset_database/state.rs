//! Shared asset-database state model: the id<->path index, dependency graph,
//! registry/manifest parsing, and the process-wide statics every other
//! asset-database submodule reads through.

use std::collections::HashMap;
#[cfg(feature = "authoring")]
use std::path::Path;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI32};
use std::sync::{LazyLock, Mutex};

use super::path::normalize_asset_db_path;

/// Shared asset database state, populated by the host tooling side.
/// Maps asset ID (UUID string) <-> canonical project-asset-relative path.
#[derive(Debug, Default)]
pub struct AssetDatabaseState {
    pub(crate) entries: Vec<AssetDatabaseEntry>,
    pub(crate) by_id: HashMap<String, usize>,
    pub(crate) by_path: HashMap<String, usize>,
    pub(crate) dependencies_by_id: HashMap<String, Vec<String>>,
    pub(crate) dependents_by_id: HashMap<String, Vec<String>>,
    /// Root directory for project assets (e.g. `{project}/assets/`).
    pub(crate) project_assets_path: Option<PathBuf>,
}

#[derive(Debug, Clone)]
pub(crate) struct AssetDatabaseEntry {
    pub(crate) id: String,
    pub(crate) path: String,
}

/// Flag set by [`acacia_asset_db_refresh`](super::fs_ops::acacia_asset_db_refresh)
/// to request a forced rescan from the host asset watcher thread.
pub static REFRESH_REQUESTED: AtomicBool = AtomicBool::new(false);

/// Batch editing depth counter. When > 0, the import pipeline should defer
/// processing. Decremented by
/// [`acacia_asset_db_stop_batch`](super::labels::acacia_asset_db_stop_batch);
/// when it hits 0 a refresh is automatically triggered.
pub static BATCH_DEPTH: AtomicI32 = AtomicI32::new(0);

/// Per-asset labels, keyed by project-relative path. Host tooling
/// can populate and read these; over FFI labels are marshalled as JSON arrays.
pub(crate) static LABELS: Mutex<Option<HashMap<String, Vec<String>>>> = Mutex::new(None);

impl AssetDatabaseState {
    pub fn set_entries(&mut self, entries: Vec<(String, String)>) {
        self.entries = entries
            .into_iter()
            .filter_map(|(id, path)| {
                normalize_asset_db_path(&path).map(|path| AssetDatabaseEntry { id, path })
            })
            .collect();
        self.rebuild_indexes();
        #[cfg(feature = "authoring")]
        if let Err(error) = self.refresh_dependencies_from_project_files() {
            crate::error_buffer::set_last_error(&format!(
                "asset dependency manifest refresh failed: {error}"
            ));
        }
    }

    fn set_project_assets_path(&mut self, path: PathBuf) {
        self.project_assets_path = Some(path);
        #[cfg(feature = "authoring")]
        if let Err(error) = self.refresh_from_project_files() {
            crate::error_buffer::set_last_error(&format!(
                "asset database project refresh failed: {error}"
            ));
        }
    }

    fn rebuild_indexes(&mut self) {
        self.by_id.clear();
        self.by_path.clear();
        for (idx, entry) in self.entries.iter().enumerate() {
            self.by_id.entry(entry.id.clone()).or_insert(idx);
            self.by_path.entry(entry.path.clone()).or_insert(idx);
        }
    }

    #[cfg(feature = "authoring")]
    pub(crate) fn refresh_from_project_files(
        &mut self,
    ) -> Result<(), acacia_asset::AssetRegistryError> {
        let Some(project_root) = self.project_root() else {
            return Ok(());
        };
        let store = acacia_asset::ProjectImportStore::open(project_root)?;
        if self.entries.is_empty() {
            self.load_registry_entries_from_store(&store);
            self.rebuild_indexes();
        }
        self.refresh_dependencies_from_store(&store);
        Ok(())
    }

    #[cfg(feature = "authoring")]
    fn load_registry_entries_from_store(&mut self, store: &acacia_asset::ProjectImportStore) {
        let entries = store
            .registry()
            .all_entries()
            .iter()
            .filter_map(|asset| {
                normalize_asset_db_path(asset.path()).map(|path| AssetDatabaseEntry {
                    id: asset.id().to_string(),
                    path,
                })
            })
            .collect::<Vec<_>>();

        if !entries.is_empty() {
            self.entries = entries;
        }
    }

    #[cfg(feature = "authoring")]
    fn refresh_dependencies_from_project_files(
        &mut self,
    ) -> Result<(), acacia_asset::AssetRegistryError> {
        let Some(project_root) = self.project_root() else {
            return Ok(());
        };
        let store = acacia_asset::ProjectImportStore::open(project_root)?;
        self.refresh_dependencies_from_store(&store);
        Ok(())
    }

    #[cfg(feature = "authoring")]
    fn refresh_dependencies_from_store(&mut self, store: &acacia_asset::ProjectImportStore) {
        self.dependencies_by_id.clear();
        self.dependents_by_id.clear();
        let target = acacia_asset::ImportTarget::default();
        let Some(manifest) = store.manifest(&target) else {
            return;
        };
        for record in manifest.all_records() {
            for output in &record.outputs {
                let asset_id = output.asset_id.to_string();
                let mut dependency_ids: Vec<String> = output
                    .dependencies
                    .iter()
                    .map(ToString::to_string)
                    .filter(|id| self.by_id.contains_key(id))
                    .collect();
                normalize_strings(&mut dependency_ids);

                if dependency_ids.is_empty() {
                    continue;
                }

                self.dependencies_by_id
                    .insert(asset_id.clone(), dependency_ids.clone());
                for dependency_id in dependency_ids {
                    self.dependents_by_id
                        .entry(dependency_id)
                        .or_default()
                        .push(asset_id.clone());
                }
            }
        }

        for dependents in self.dependents_by_id.values_mut() {
            normalize_strings(dependents);
        }
    }

    #[cfg(feature = "authoring")]
    fn project_root(&self) -> Option<PathBuf> {
        self.project_assets_path
            .as_ref()
            .and_then(|path| path.parent())
            .map(Path::to_path_buf)
    }

    pub(crate) fn entry_by_id(&self, id: &str) -> Option<&AssetDatabaseEntry> {
        self.by_id.get(id).map(|idx| &self.entries[*idx])
    }

    pub(crate) fn entry_by_path(&self, path: &str) -> Option<&AssetDatabaseEntry> {
        self.by_path.get(path).map(|idx| &self.entries[*idx])
    }
}

pub(crate) static STATE: LazyLock<Mutex<AssetDatabaseState>> =
    LazyLock::new(|| Mutex::new(AssetDatabaseState::default()));

/// Update the asset database from host tooling.
pub fn update_asset_database(entries: Vec<(String, String)>) {
    if let Ok(mut guard) = STATE.lock() {
        guard.set_entries(entries);
    }
}

/// Get the current project assets path, if set.
pub fn get_project_assets_path() -> Option<PathBuf> {
    let guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
    guard.project_assets_path.clone()
}

/// Resolve an asset id string to the canonical project-asset-relative path.
pub fn path_for_asset_id(id: &str) -> Option<String> {
    let state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    state.entry_by_id(id).map(|entry| entry.path.clone())
}

/// Set the root directory for project assets (used for path resolution in
/// delete/rename/move/import operations).
pub fn set_project_assets_path(path: PathBuf) {
    if let Ok(mut guard) = STATE.lock() {
        guard.set_project_assets_path(path);
    }
}

#[doc(hidden)]
pub fn clear_project_assets_path() {
    if let Ok(mut guard) = STATE.lock() {
        guard.project_assets_path = None;
        guard.dependencies_by_id.clear();
        guard.dependents_by_id.clear();
    }
}

pub(crate) fn normalize_strings(values: &mut Vec<String>) {
    values.sort();
    values.dedup();
}
