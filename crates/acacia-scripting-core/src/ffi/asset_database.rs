//! Asset database FFI -- allows C# scripts to query and manipulate
//! project assets via a thread-local shared state.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{LazyLock, Mutex};

use crate::error_buffer::set_last_error;
use crate::status::StatusCode;

/// Shared asset database state, populated by the host tooling side.
/// Maps asset ID (UUID string) <-> canonical project-asset-relative path.
#[derive(Debug, Default)]
pub struct AssetDatabaseState {
    entries: Vec<AssetDatabaseEntry>,
    by_id: HashMap<String, usize>,
    by_path: HashMap<String, usize>,
    dependencies_by_id: HashMap<String, Vec<String>>,
    dependents_by_id: HashMap<String, Vec<String>>,
    /// Root directory for project assets (e.g. `{project}/assets/`).
    project_assets_path: Option<PathBuf>,
}

#[derive(Debug, Clone)]
struct AssetDatabaseEntry {
    id: String,
    path: String,
}

/// Flag set by [`acacia_asset_db_refresh`] to request a forced rescan from the
/// host asset watcher thread.
pub static REFRESH_REQUESTED: AtomicBool = AtomicBool::new(false);

/// Batch editing depth counter. When > 0, the import pipeline should defer
/// processing. Decremented by [`acacia_asset_db_stop_batch`]; when it hits 0
/// a refresh is automatically triggered.
pub static BATCH_DEPTH: AtomicI32 = AtomicI32::new(0);

/// Per-asset labels, keyed by project-relative path. Host tooling
/// can populate and read these; over FFI labels are marshalled as JSON arrays.
static LABELS: Mutex<Option<HashMap<String, Vec<String>>>> = Mutex::new(None);

impl AssetDatabaseState {
    pub fn set_entries(&mut self, entries: Vec<(String, String)>) {
        self.entries = entries
            .into_iter()
            .filter_map(|(id, path)| {
                normalize_asset_db_path(&path).map(|path| AssetDatabaseEntry { id, path })
            })
            .collect();
        self.rebuild_indexes();
        self.refresh_dependencies_from_project_files();
    }

    fn set_project_assets_path(&mut self, path: PathBuf) {
        self.project_assets_path = Some(path);
        self.refresh_from_project_files();
    }

    fn rebuild_indexes(&mut self) {
        self.by_id.clear();
        self.by_path.clear();
        for (idx, entry) in self.entries.iter().enumerate() {
            self.by_id.entry(entry.id.clone()).or_insert(idx);
            self.by_path.entry(entry.path.clone()).or_insert(idx);
        }
    }

    fn refresh_from_project_files(&mut self) {
        if self.entries.is_empty() {
            self.load_registry_entries_from_project_file();
            self.rebuild_indexes();
        }
        self.refresh_dependencies_from_project_files();
    }

    fn load_registry_entries_from_project_file(&mut self) {
        let Some(project_root) = self.project_root() else {
            return;
        };
        let registry_path = project_root.join("assets.registry");
        let Ok(contents) = std::fs::read_to_string(registry_path) else {
            return;
        };
        let Ok(value) = contents.parse::<toml::Value>() else {
            return;
        };
        let Some(assets) = value.get("assets").and_then(toml::Value::as_array) else {
            return;
        };

        let entries: Vec<AssetDatabaseEntry> = assets
            .iter()
            .filter_map(|asset| {
                let id = asset.get("id")?.as_str()?.to_string();
                let path = normalize_asset_db_path(asset.get("path")?.as_str()?)?;
                Some(AssetDatabaseEntry { id, path })
            })
            .collect();

        if !entries.is_empty() {
            self.entries = entries;
        }
    }

    fn refresh_dependencies_from_project_files(&mut self) {
        self.dependencies_by_id.clear();
        self.dependents_by_id.clear();

        let Some(project_root) = self.project_root() else {
            return;
        };
        let manifest_path = project_root.join(".acacia-cache/imports/import.manifest");
        let Ok(contents) = std::fs::read_to_string(manifest_path) else {
            return;
        };
        let Ok(value) = contents.parse::<toml::Value>() else {
            return;
        };
        let Some(entries) = value.get("entries").and_then(toml::Value::as_array) else {
            return;
        };

        for entry in entries {
            let Some(asset_id) = entry.get("asset_id").and_then(toml::Value::as_str) else {
                continue;
            };
            let Some(dependencies) = entry.get("dependencies").and_then(toml::Value::as_array)
            else {
                continue;
            };

            let mut dependency_ids: Vec<String> = dependencies
                .iter()
                .filter_map(toml::Value::as_str)
                .filter(|id| self.by_id.contains_key(*id))
                .map(str::to_string)
                .collect();
            normalize_strings(&mut dependency_ids);

            if dependency_ids.is_empty() {
                continue;
            }

            self.dependencies_by_id
                .insert(asset_id.to_string(), dependency_ids.clone());
            for dependency_id in dependency_ids {
                self.dependents_by_id
                    .entry(dependency_id)
                    .or_default()
                    .push(asset_id.to_string());
            }
        }

        for dependents in self.dependents_by_id.values_mut() {
            normalize_strings(dependents);
        }
    }

    fn project_root(&self) -> Option<PathBuf> {
        self.project_assets_path
            .as_ref()
            .and_then(|path| path.parent())
            .map(Path::to_path_buf)
    }

    fn entry_by_id(&self, id: &str) -> Option<&AssetDatabaseEntry> {
        self.by_id.get(id).map(|idx| &self.entries[*idx])
    }

    fn entry_by_path(&self, path: &str) -> Option<&AssetDatabaseEntry> {
        self.by_path.get(path).map(|idx| &self.entries[*idx])
    }
}

static STATE: LazyLock<Mutex<AssetDatabaseState>> =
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

// ---------------------------------------------------------------------------
// FFI functions (called from C# via P/Invoke)
// ---------------------------------------------------------------------------

/// Find assets matching a filter string (substring match on path).
/// Returns a JSON array of asset ID strings. Caller must free via `acacia_asset_db_free`.
///
/// # Safety
/// `filter_ptr` must point to a valid UTF-8 byte slice of length `filter_len`,
/// or be null. `out_len` must be a valid pointer or null.
#[no_mangle]
pub unsafe extern "C" fn acacia_asset_db_find(
    filter_ptr: *const u8,
    filter_len: i32,
    out_len: *mut i32,
) -> *mut u8 {
    let filter = match unsafe { read_optional_str(filter_ptr, filter_len, "filter") } {
        Ok(value) => value,
        Err(_) => return null_result(out_len),
    };

    let state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let matches: Vec<&str> = state
        .entries
        .iter()
        .filter(|entry| filter.is_empty() || entry.path.contains(filter))
        .map(|entry| entry.id.as_str())
        .collect();

    let json = format!(
        "[{}]",
        matches
            .iter()
            .map(|s| format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\"")))
            .collect::<Vec<_>>()
            .join(",")
    );
    alloc_result(&json, out_len)
}

/// Get the relative path for an asset ID. Returns null if not found.
/// Caller must free via `acacia_asset_db_free`.
///
/// # Safety
/// `id_ptr` must point to valid UTF-8 of length `id_len`. `out_len` must be valid or null.
#[no_mangle]
pub unsafe extern "C" fn acacia_asset_db_id_to_path(
    id_ptr: *const u8,
    id_len: i32,
    out_len: *mut i32,
) -> *mut u8 {
    let id = match unsafe { read_required_str(id_ptr, id_len, "asset id") } {
        Ok(value) => value,
        Err(_) => return null_result(out_len),
    };
    let state = STATE.lock().unwrap_or_else(|e| e.into_inner());

    match state.entry_by_id(id) {
        Some(entry) => alloc_result(&entry.path, out_len),
        None => {
            if !out_len.is_null() {
                *out_len = 0;
            }
            std::ptr::null_mut()
        }
    }
}

/// Get the asset ID for a relative path. Returns null if not found.
/// Caller must free via `acacia_asset_db_free`.
///
/// # Safety
/// `path_ptr` must point to valid UTF-8 of length `path_len`. `out_len` must be valid or null.
#[no_mangle]
pub unsafe extern "C" fn acacia_asset_db_path_to_id(
    path_ptr: *const u8,
    path_len: i32,
    out_len: *mut i32,
) -> *mut u8 {
    let path = match unsafe { read_optional_str(path_ptr, path_len, "asset path") } {
        Ok(value) => value,
        Err(_) => return null_result(out_len),
    };
    let state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let Some(path) = normalize_asset_db_path(path) else {
        if !out_len.is_null() {
            *out_len = 0;
        }
        return std::ptr::null_mut();
    };

    match state.entry_by_path(&path) {
        Some(entry) => alloc_result(&entry.id, out_len),
        None => {
            if !out_len.is_null() {
                *out_len = 0;
            }
            std::ptr::null_mut()
        }
    }
}

/// Free a string allocated by one of the asset database FFI functions.
///
/// # Safety
/// `ptr` must have been allocated by this module, with capacity `len`.
#[no_mangle]
pub unsafe extern "C" fn acacia_asset_db_free(ptr: *mut u8, len: i32) {
    if ptr.is_null() || len <= 0 {
        return;
    }
    drop(Vec::from_raw_parts(ptr, len as usize, len as usize));
}

/// Delete the asset at the given project-relative path.
///
/// # Safety
/// `path_ptr` must point to valid UTF-8 of length `path_len`.
#[no_mangle]
pub unsafe extern "C" fn acacia_asset_db_delete(path_ptr: *const u8, path_len: i32) -> StatusCode {
    let path = match unsafe { read_optional_str(path_ptr, path_len, "asset path") } {
        Ok(value) => value,
        Err(status) => return status,
    };
    match resolve_asset_path(path) {
        Some(full_path) => {
            let result = if full_path.is_dir() {
                std::fs::remove_dir_all(&full_path)
            } else {
                std::fs::remove_file(&full_path)
            };
            match result {
                Ok(()) => StatusCode::Ok,
                Err(e) => {
                    set_last_error(&format!("delete failed: {e}"));
                    StatusCode::InternalError
                }
            }
        }
        None => {
            set_last_error("invalid asset path");
            StatusCode::InvalidArgument
        }
    }
}

/// Rename the asset at old_path to new_name (same directory).
///
/// # Safety
/// Pointers must be valid UTF-8 of given lengths.
#[no_mangle]
pub unsafe extern "C" fn acacia_asset_db_rename(
    old_path_ptr: *const u8,
    old_path_len: i32,
    new_name_ptr: *const u8,
    new_name_len: i32,
) -> StatusCode {
    let old_path = match unsafe { read_required_str(old_path_ptr, old_path_len, "old asset path") }
    {
        Ok(value) => value,
        Err(status) => return status,
    };
    let new_name = match unsafe { read_required_str(new_name_ptr, new_name_len, "new asset name") }
    {
        Ok(value) => value,
        Err(status) => return status,
    };

    match resolve_asset_path(old_path) {
        Some(full_old) => {
            if let Some(parent) = full_old.parent() {
                let Some(new_name) = normalize_asset_file_name(new_name) else {
                    set_last_error("invalid new asset name");
                    return StatusCode::InvalidArgument;
                };
                let full_new = parent.join(new_name);
                // Verify new path is still under assets
                let state = STATE.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(base) = &state.project_assets_path {
                    if !full_new.starts_with(base) {
                        set_last_error("new name escapes asset directory");
                        return StatusCode::InvalidArgument;
                    }
                }
                drop(state);
                match std::fs::rename(&full_old, &full_new) {
                    Ok(()) => StatusCode::Ok,
                    Err(e) => {
                        set_last_error(&format!("rename failed: {e}"));
                        StatusCode::InternalError
                    }
                }
            } else {
                set_last_error("invalid path: no parent directory");
                StatusCode::InvalidArgument
            }
        }
        None => {
            set_last_error("invalid asset path");
            StatusCode::InvalidArgument
        }
    }
}

/// Move an asset from old_path to new_path.
///
/// # Safety
/// Pointers must be valid UTF-8 of given lengths.
#[no_mangle]
pub unsafe extern "C" fn acacia_asset_db_move(
    old_path_ptr: *const u8,
    old_path_len: i32,
    new_path_ptr: *const u8,
    new_path_len: i32,
) -> StatusCode {
    let old_path = match unsafe { read_required_str(old_path_ptr, old_path_len, "old asset path") }
    {
        Ok(value) => value,
        Err(status) => return status,
    };
    let new_path = match unsafe { read_required_str(new_path_ptr, new_path_len, "new asset path") }
    {
        Ok(value) => value,
        Err(status) => return status,
    };

    let full_old = match resolve_asset_path(old_path) {
        Some(p) => p,
        None => {
            set_last_error("invalid source path");
            return StatusCode::InvalidArgument;
        }
    };
    let full_new = match resolve_asset_path(new_path) {
        Some(p) => p,
        None => {
            set_last_error("invalid destination path");
            return StatusCode::InvalidArgument;
        }
    };

    if let Some(parent) = full_new.parent() {
        let _ = std::fs::create_dir_all(parent);
    }

    match std::fs::rename(&full_old, &full_new) {
        Ok(()) => StatusCode::Ok,
        Err(e) => {
            set_last_error(&format!("move failed: {e}"));
            StatusCode::InternalError
        }
    }
}

/// Force re-import of the asset at the given path by touching its modification
/// time.
///
/// # Safety
/// `path_ptr` must point to valid UTF-8 of length `path_len`.
#[no_mangle]
pub unsafe extern "C" fn acacia_asset_db_import(path_ptr: *const u8, path_len: i32) -> StatusCode {
    let path = match unsafe { read_optional_str(path_ptr, path_len, "asset path") } {
        Ok(value) => value,
        Err(status) => return status,
    };
    match resolve_asset_path(path) {
        Some(full_path) => match std::fs::File::options().write(true).open(&full_path) {
            Ok(f) => {
                let now = std::time::SystemTime::now();
                match f.set_modified(now) {
                    Ok(()) => StatusCode::Ok,
                    Err(e) => {
                        set_last_error(&format!("import touch failed: {e}"));
                        StatusCode::InternalError
                    }
                }
            }
            Err(e) => {
                set_last_error(&format!("import open failed: {e}"));
                StatusCode::InternalError
            }
        },
        None => {
            set_last_error("invalid asset path");
            StatusCode::InvalidArgument
        }
    }
}

/// Force a full asset database refresh.
#[no_mangle]
pub extern "C" fn acacia_asset_db_refresh() -> StatusCode {
    REFRESH_REQUESTED.store(true, Ordering::Release);
    StatusCode::Ok
}

/// Check if the given project-relative path points to a directory.
///
/// # Safety
/// `path_ptr` must point to valid UTF-8 of length `path_len`.
#[no_mangle]
pub unsafe extern "C" fn acacia_asset_db_is_folder(path_ptr: *const u8, path_len: i32) -> u8 {
    let path = match unsafe { read_optional_str(path_ptr, path_len, "asset path") } {
        Ok(value) => value,
        Err(_) => return 0,
    };
    match resolve_asset_path(path) {
        Some(full_path) if full_path.is_dir() => 1,
        Some(_) | None => 0,
    }
}

/// Create a folder (and all parent directories) at the given project-relative
/// path.
///
/// # Safety
/// `path_ptr` must point to valid UTF-8 of length `path_len`.
#[no_mangle]
pub unsafe extern "C" fn acacia_asset_db_create_folder(
    path_ptr: *const u8,
    path_len: i32,
) -> StatusCode {
    let path = match unsafe { read_required_str(path_ptr, path_len, "asset path") } {
        Ok(value) => value,
        Err(status) => return status,
    };
    match resolve_asset_path(path) {
        Some(full_path) => match std::fs::create_dir_all(&full_path) {
            Ok(()) => StatusCode::Ok,
            Err(e) => {
                set_last_error(&format!("create_folder failed: {e}"));
                StatusCode::InternalError
            }
        },
        None => {
            set_last_error("invalid asset path");
            StatusCode::InvalidArgument
        }
    }
}

/// Move the asset at the given path to the trash. For v1 this simply deletes
/// the file or directory (same as `acacia_asset_db_delete`).
///
/// # Safety
/// `path_ptr` must point to valid UTF-8 of length `path_len`.
#[no_mangle]
pub unsafe extern "C" fn acacia_asset_db_trash(path_ptr: *const u8, path_len: i32) -> StatusCode {
    let path = match unsafe { read_required_str(path_ptr, path_len, "asset path") } {
        Ok(value) => value,
        Err(status) => return status,
    };
    match resolve_asset_path(path) {
        Some(full_path) => {
            let result = if full_path.is_dir() {
                std::fs::remove_dir_all(&full_path)
            } else {
                std::fs::remove_file(&full_path)
            };
            match result {
                Ok(()) => StatusCode::Ok,
                Err(e) => {
                    set_last_error(&format!("trash failed: {e}"));
                    StatusCode::InternalError
                }
            }
        }
        None => {
            set_last_error("invalid asset path");
            StatusCode::InvalidArgument
        }
    }
}

/// Copy a file from `src_path` to `dst_path` (both project-relative).
///
/// # Safety
/// Pointers must be valid UTF-8 of given lengths.
#[no_mangle]
pub unsafe extern "C" fn acacia_asset_db_copy(
    src_ptr: *const u8,
    src_len: i32,
    dst_ptr: *const u8,
    dst_len: i32,
) -> StatusCode {
    let src_path = match unsafe { read_required_str(src_ptr, src_len, "source asset path") } {
        Ok(value) => value,
        Err(status) => return status,
    };
    let dst_path = match unsafe { read_required_str(dst_ptr, dst_len, "destination asset path") } {
        Ok(value) => value,
        Err(status) => return status,
    };

    let full_src = match resolve_asset_path(src_path) {
        Some(p) => p,
        None => {
            set_last_error("invalid source path");
            return StatusCode::InvalidArgument;
        }
    };
    let full_dst = match resolve_asset_path(dst_path) {
        Some(p) => p,
        None => {
            set_last_error("invalid destination path");
            return StatusCode::InvalidArgument;
        }
    };

    if let Some(parent) = full_dst.parent() {
        let _ = std::fs::create_dir_all(parent);
    }

    match std::fs::copy(&full_src, &full_dst) {
        Ok(_) => StatusCode::Ok,
        Err(e) => {
            set_last_error(&format!("copy failed: {e}"));
            StatusCode::InternalError
        }
    }
}

/// Get the asset type string for a file based on its extension.
/// Returns "Texture", "Model", "Script", "Node", "Material", "Audio",
/// or "Unknown". Caller must free via `acacia_asset_db_free`.
///
/// # Safety
/// `path_ptr` must point to valid UTF-8 of length `path_len`.
/// `out_len` must be a valid pointer or null.
#[no_mangle]
pub unsafe extern "C" fn acacia_asset_db_get_type(
    path_ptr: *const u8,
    path_len: i32,
    out_len: *mut i32,
) -> *mut u8 {
    let path = match unsafe { read_required_str(path_ptr, path_len, "asset path") } {
        Ok(value) => value,
        Err(_) => return null_result(out_len),
    };
    let ext = std::path::Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();

    let asset_type = match ext.as_str() {
        "png" | "jpg" | "jpeg" | "tga" | "bmp" | "hdr" | "exr" => "Texture",
        "glb" | "gltf" | "fbx" | "obj" => "Model",
        "cs" => "Script",
        "acacia" => "Node",
        "wav" | "mp3" | "ogg" | "flac" => "Audio",
        _ => "Unknown",
    };

    alloc_result(asset_type, out_len)
}

/// Find assets in a folder matching a filter pattern. For v1, lists files in
/// the folder and filters by extension if the filter is non-empty. Returns a
/// JSON array of relative paths. Caller must free via `acacia_asset_db_free`.
///
/// # Safety
/// Pointers must be valid UTF-8 of given lengths. `out_len_ptr` must be valid
/// or null.
#[no_mangle]
pub unsafe extern "C" fn acacia_asset_db_find_in_folders(
    folder_ptr: *const u8,
    folder_len: i32,
    filter_ptr: *const u8,
    filter_len: i32,
    out_len_ptr: *mut i32,
) -> *mut u8 {
    let folder = match unsafe { read_optional_str(folder_ptr, folder_len, "asset folder") } {
        Ok(value) => value,
        Err(_) => return null_result(out_len_ptr),
    };
    let filter = match unsafe { read_optional_str(filter_ptr, filter_len, "asset filter") } {
        Ok(value) => value,
        Err(_) => return null_result(out_len_ptr),
    };

    let full_folder = match resolve_asset_path(folder) {
        Some(p) => p,
        None => {
            if !out_len_ptr.is_null() {
                *out_len_ptr = 0;
            }
            return alloc_result("[]", out_len_ptr);
        }
    };

    let base = {
        let state = STATE.lock().unwrap_or_else(|e| e.into_inner());
        match &state.project_assets_path {
            Some(b) => b.clone(),
            None => {
                return alloc_result("[]", out_len_ptr);
            }
        }
    };

    let mut results: Vec<String> = Vec::new();

    if let Ok(entries) = std::fs::read_dir(&full_folder) {
        for entry in entries.flatten() {
            let entry_path = entry.path();
            if entry_path.is_file() {
                let ext = entry_path
                    .extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or("")
                    .to_lowercase();

                if filter.is_empty() || ext == filter.to_lowercase() {
                    if let Ok(rel) = entry_path.strip_prefix(&base) {
                        if let Some(path) = normalize_asset_db_path(&rel.to_string_lossy()) {
                            results.push(path);
                        }
                    }
                }
            }
        }
    }
    normalize_strings(&mut results);

    let json = format!(
        "[{}]",
        results
            .iter()
            .map(|s| format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\"")))
            .collect::<Vec<_>>()
            .join(",")
    );
    alloc_result(&json, out_len_ptr)
}

/// Find assets matching a filter string, restricted to entries whose path
/// starts with one of the given folder prefixes. `folders_ptr` is a JSON array
/// of folder prefix strings. Returns a JSON array of asset ID strings. Caller
/// must free via `acacia_asset_db_free`.
///
/// # Safety
/// Pointers must be valid UTF-8 of given lengths. `out_len` must be valid or null.
#[no_mangle]
pub unsafe extern "C" fn acacia_asset_db_find_filtered(
    filter_ptr: *const u8,
    filter_len: i32,
    folders_ptr: *const u8,
    folders_len: i32,
    out_len: *mut i32,
) -> *mut u8 {
    let filter = match unsafe { read_optional_str(filter_ptr, filter_len, "asset filter") } {
        Ok(value) => value,
        Err(_) => return null_result(out_len),
    };
    let folders_json = match unsafe { read_required_str(folders_ptr, folders_len, "asset folders") }
    {
        Ok(value) => value,
        Err(_) => return null_result(out_len),
    };

    // Parse folder prefixes from JSON array
    let folders: Vec<String> = match serde_json::from_str::<Vec<String>>(folders_json) {
        Ok(value) => value,
        Err(error) => {
            set_last_error(&format!("invalid folders JSON: {error}"));
            return null_result(out_len);
        }
    }
    .into_iter()
    .filter_map(|folder| normalize_asset_db_path(&folder))
    .map(|folder| {
        if folder.is_empty() || folder.ends_with('/') {
            folder
        } else {
            format!("{folder}/")
        }
    })
    .collect();

    let state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let matches: Vec<&str> = state
        .entries
        .iter()
        .filter(|entry| {
            let filter_ok = filter.is_empty() || entry.path.contains(filter);
            let folder_ok =
                folders.is_empty() || folders.iter().any(|f| entry.path.starts_with(f.as_str()));
            filter_ok && folder_ok
        })
        .map(|entry| entry.id.as_str())
        .collect();

    let json = json_string_array(&matches);
    alloc_result(&json, out_len)
}

/// Get dependency paths for the asset at the given path. Returns a JSON array
/// of relative path strings. Caller must free via `acacia_asset_db_free`.
///
/// # Safety
/// `path_ptr` must point to valid UTF-8 of length `path_len`. `out_len` must
/// be valid or null.
#[no_mangle]
pub unsafe extern "C" fn acacia_asset_db_get_dependencies(
    path_ptr: *const u8,
    path_len: i32,
    out_len: *mut i32,
) -> *mut u8 {
    let path = match unsafe { read_required_str(path_ptr, path_len, "asset path") } {
        Ok(value) => value,
        Err(_) => return null_result(out_len),
    };
    let json = dependency_paths_for(path, false);
    alloc_result(&json, out_len)
}

/// Get dependent paths (reverse dependencies) for the asset at the given path.
/// Returns a JSON array of relative path strings. Caller must free via
/// `acacia_asset_db_free`.
///
/// # Safety
/// `path_ptr` must point to valid UTF-8 of length `path_len`. `out_len` must
/// be valid or null.
#[no_mangle]
pub unsafe extern "C" fn acacia_asset_db_get_dependents(
    path_ptr: *const u8,
    path_len: i32,
    out_len: *mut i32,
) -> *mut u8 {
    let path = match unsafe { read_required_str(path_ptr, path_len, "asset path") } {
        Ok(value) => value,
        Err(_) => return null_result(out_len),
    };
    let json = dependency_paths_for(path, true);
    alloc_result(&json, out_len)
}

/// Get labels for the asset at the given path. Returns a JSON array of label
/// strings. Caller must free via `acacia_asset_db_free`.
///
/// # Safety
/// `path_ptr` must point to valid UTF-8 of length `path_len`. `out_len` must
/// be valid or null.
#[no_mangle]
pub unsafe extern "C" fn acacia_asset_db_get_labels(
    path_ptr: *const u8,
    path_len: i32,
    out_len: *mut i32,
) -> *mut u8 {
    let path = match unsafe { read_required_str(path_ptr, path_len, "asset path") } {
        Ok(value) => value,
        Err(_) => return null_result(out_len),
    };
    let path = normalize_asset_db_path(path).unwrap_or_default();
    let guard = LABELS.lock().unwrap_or_else(|e| e.into_inner());
    let labels = guard
        .as_ref()
        .and_then(|map| map.get(&path))
        .cloned()
        .unwrap_or_default();
    let refs: Vec<&str> = labels.iter().map(|s| s.as_str()).collect();
    let json = json_string_array(&refs);
    alloc_result(&json, out_len)
}

/// Set labels for the asset at the given path. `labels_ptr` is a JSON array
/// of label strings.
///
/// # Safety
/// Pointers must be valid UTF-8 of given lengths.
#[no_mangle]
pub unsafe extern "C" fn acacia_asset_db_set_labels(
    path_ptr: *const u8,
    path_len: i32,
    labels_ptr: *const u8,
    labels_len: i32,
) -> StatusCode {
    let path = match unsafe { read_required_str(path_ptr, path_len, "asset path") } {
        Ok(value) => value,
        Err(status) => return status,
    };
    let labels_json = match unsafe { read_required_str(labels_ptr, labels_len, "asset labels") } {
        Ok(value) => value,
        Err(status) => return status,
    };
    let Some(path) = normalize_asset_db_path(path) else {
        set_last_error("invalid asset path");
        return StatusCode::InvalidArgument;
    };

    let mut labels: Vec<String> = match serde_json::from_str(labels_json) {
        Ok(v) => v,
        Err(e) => {
            set_last_error(&format!("invalid labels JSON: {e}"));
            return StatusCode::InternalError;
        }
    };
    if labels.iter().any(|label| label.trim().is_empty()) {
        set_last_error("labels cannot contain empty entries");
        return StatusCode::InvalidArgument;
    }
    normalize_strings(&mut labels);

    let mut guard = LABELS.lock().unwrap_or_else(|e| e.into_inner());
    let map = guard.get_or_insert_with(HashMap::new);
    if labels.is_empty() {
        map.remove(&path);
    } else {
        map.insert(path, labels);
    }
    StatusCode::Ok
}

/// Begin batch editing mode -- suppress the import pipeline until
/// [`acacia_asset_db_stop_batch`] brings the depth back to 0. Calls may be
/// nested.
#[no_mangle]
pub extern "C" fn acacia_asset_db_start_batch() -> StatusCode {
    BATCH_DEPTH.fetch_add(1, Ordering::AcqRel);
    StatusCode::Ok
}

/// End one level of batch editing. When the depth reaches 0 a refresh is
/// automatically triggered.
#[no_mangle]
pub extern "C" fn acacia_asset_db_stop_batch() -> StatusCode {
    let mut current = BATCH_DEPTH.load(Ordering::Acquire);
    loop {
        if current <= 0 {
            set_last_error("asset database batch depth is already zero");
            return StatusCode::InvalidArgument;
        }
        match BATCH_DEPTH.compare_exchange(
            current,
            current - 1,
            Ordering::AcqRel,
            Ordering::Acquire,
        ) {
            Ok(_) => {
                if current == 1 {
                    REFRESH_REQUESTED.store(true, Ordering::Release);
                }
                return StatusCode::Ok;
            }
            Err(next) => current = next,
        }
    }
}

/// Get subdirectory paths under the given project-relative folder. Returns a
/// JSON array of relative path strings. Caller must free via
/// `acacia_asset_db_free`.
///
/// # Safety
/// `path_ptr` must point to valid UTF-8 of length `path_len`. `out_len` must
/// be valid or null.
#[no_mangle]
pub unsafe extern "C" fn acacia_asset_db_get_sub_folders(
    path_ptr: *const u8,
    path_len: i32,
    out_len: *mut i32,
) -> *mut u8 {
    let path = match unsafe { read_optional_str(path_ptr, path_len, "asset path") } {
        Ok(value) => value,
        Err(_) => return null_result(out_len),
    };
    let (full_path, base) = match resolve_asset_path_with_base(path) {
        Some(v) => v,
        None => return alloc_result("[]", out_len),
    };

    let mut results: Vec<String> = Vec::new();
    if let Ok(entries) = std::fs::read_dir(&full_path) {
        for entry in entries.flatten() {
            let entry_path = entry.path();
            if entry_path.is_dir() {
                if let Ok(rel) = entry_path.strip_prefix(&base) {
                    if let Some(path) = normalize_asset_db_path(&rel.to_string_lossy()) {
                        results.push(path);
                    }
                }
            }
        }
    }
    normalize_strings(&mut results);

    let refs: Vec<&str> = results.iter().map(|s| s.as_str()).collect();
    let json = json_string_array(&refs);
    alloc_result(&json, out_len)
}

/// List all entries (files and directories) under the given project-relative
/// folder. Returns a JSON array of relative path strings. Caller must free via
/// `acacia_asset_db_free`.
///
/// # Safety
/// `path_ptr` must point to valid UTF-8 of length `path_len`. `out_len` must
/// be valid or null.
#[no_mangle]
pub unsafe extern "C" fn acacia_asset_db_list_directory(
    path_ptr: *const u8,
    path_len: i32,
    out_len: *mut i32,
) -> *mut u8 {
    let path = match unsafe { read_optional_str(path_ptr, path_len, "asset path") } {
        Ok(value) => value,
        Err(_) => return null_result(out_len),
    };
    let (full_path, base) = match resolve_asset_path_with_base(path) {
        Some(v) => v,
        None => return alloc_result("[]", out_len),
    };

    let mut results: Vec<String> = Vec::new();
    if let Ok(entries) = std::fs::read_dir(&full_path) {
        for entry in entries.flatten() {
            let entry_path = entry.path();
            if let Ok(rel) = entry_path.strip_prefix(&base) {
                if let Some(path) = normalize_asset_db_path(&rel.to_string_lossy()) {
                    results.push(path);
                }
            }
        }
    }
    normalize_strings(&mut results);

    let refs: Vec<&str> = results.iter().map(|s| s.as_str()).collect();
    let json = json_string_array(&refs);
    alloc_result(&json, out_len)
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

unsafe fn read_optional_str<'a>(
    ptr: *const u8,
    len: i32,
    field: &str,
) -> Result<&'a str, StatusCode> {
    if len < 0 || (ptr.is_null() && len > 0) {
        set_last_error(&format!("invalid {field} pointer or length"));
        return Err(StatusCode::InvalidArgument);
    }
    if ptr.is_null() || len == 0 {
        return Ok("");
    }
    std::str::from_utf8(std::slice::from_raw_parts(ptr, len as usize)).map_err(|_| {
        set_last_error(&format!("{field} is not valid UTF-8"));
        StatusCode::InvalidArgument
    })
}

unsafe fn read_required_str<'a>(
    ptr: *const u8,
    len: i32,
    field: &str,
) -> Result<&'a str, StatusCode> {
    let value = unsafe { read_optional_str(ptr, len, field) }?;
    if value.trim().is_empty() {
        set_last_error(&format!("{field} cannot be empty"));
        return Err(StatusCode::InvalidArgument);
    }
    Ok(value)
}

fn null_result(out_len: *mut i32) -> *mut u8 {
    if !out_len.is_null() {
        unsafe {
            *out_len = 0;
        }
    }
    std::ptr::null_mut()
}

unsafe fn alloc_result(s: &str, out_len: *mut i32) -> *mut u8 {
    let bytes = s.as_bytes().to_vec();
    let len = bytes.len();
    if !out_len.is_null() {
        *out_len = len as i32;
    }
    let ptr = bytes.as_ptr() as *mut u8;
    std::mem::forget(bytes);
    ptr
}

/// Resolve a project-relative asset path to an absolute path, validating that
/// the result stays within the project's assets directory (prevents directory
/// traversal attacks).
fn resolve_asset_path(relative: &str) -> Option<PathBuf> {
    let state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let base = state.project_assets_path.as_ref()?;
    let relative = normalize_asset_db_path(relative)?;
    Some(base.join(relative))
}

/// Like [`resolve_asset_path`] but also returns the base (project assets) path.
fn resolve_asset_path_with_base(relative: &str) -> Option<(PathBuf, PathBuf)> {
    let state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let base = state.project_assets_path.as_ref()?.clone();
    let relative = normalize_asset_db_path(relative)?;
    Some((base.join(relative), base))
}

fn dependency_paths_for(path: &str, reverse: bool) -> String {
    let Some(path) = normalize_asset_db_path(path) else {
        return "[]".to_string();
    };

    let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    state.refresh_from_project_files();
    let Some(entry) = state.entry_by_path(&path) else {
        return "[]".to_string();
    };
    let related = if reverse {
        state.dependents_by_id.get(&entry.id)
    } else {
        state.dependencies_by_id.get(&entry.id)
    };

    let mut paths: Vec<String> = related
        .into_iter()
        .flatten()
        .filter_map(|id| state.entry_by_id(id).map(|entry| entry.path.clone()))
        .collect();
    normalize_strings(&mut paths);

    let refs: Vec<&str> = paths.iter().map(String::as_str).collect();
    json_string_array(&refs)
}

fn normalize_asset_db_path(path: &str) -> Option<String> {
    let mut path = path.replace('\\', "/");
    if let Some(rest) = path.strip_prefix("project://assets/") {
        path = rest.to_string();
    } else if let Some(rest) = path.strip_prefix("assets://") {
        path = rest.to_string();
    }

    let path = path
        .split_once('#')
        .map(|(path, _)| path)
        .unwrap_or(path.as_str());
    let path = path.trim_start_matches('/');
    let path = path
        .strip_prefix("assets/")
        .unwrap_or(path)
        .trim_end_matches('/');

    if path == "." || path == "assets" {
        return Some(String::new());
    }

    let mut parts = Vec::new();
    for component in Path::new(path).components() {
        match component {
            std::path::Component::Normal(part) => {
                let part = part.to_string_lossy();
                if !part.is_empty() && part != "." {
                    parts.push(part.to_string());
                }
            }
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir
            | std::path::Component::RootDir
            | std::path::Component::Prefix(_) => return None,
        }
    }

    Some(parts.join("/"))
}

fn normalize_asset_file_name(name: &str) -> Option<String> {
    let normalized = normalize_asset_db_path(name)?;
    if normalized.is_empty() || normalized.contains('/') {
        return None;
    }
    Some(normalized)
}

fn normalize_strings(values: &mut Vec<String>) {
    values.sort();
    values.dedup();
}

/// Build a JSON array of strings, properly escaping special characters.
fn json_string_array(items: &[&str]) -> String {
    format!(
        "[{}]",
        items
            .iter()
            .map(|s| format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\"")))
            .collect::<Vec<_>>()
            .join(",")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    // All tests share the global STATE, so serialize them to prevent races.
    static TEST_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn find_with_empty_filter_returns_all() {
        let _guard = TEST_LOCK.lock().unwrap();
        update_asset_database(vec![
            ("id1".into(), "textures/ground.png".into()),
            ("id2".into(), "models/cube.glb".into()),
        ]);

        let mut len: i32 = 0;
        let ptr = unsafe { acacia_asset_db_find(std::ptr::null(), 0, &mut len) };
        assert!(len > 0);
        let json = unsafe { String::from_raw_parts(ptr, len as usize, len as usize) };
        assert!(json.contains("\"id1\""));
        assert!(json.contains("\"id2\""));

        update_asset_database(vec![]);
    }

    #[test]
    fn find_with_filter_matches_substring() {
        let _guard = TEST_LOCK.lock().unwrap();
        update_asset_database(vec![
            ("id1".into(), "textures/ground.png".into()),
            ("id2".into(), "models/cube.glb".into()),
        ]);

        let filter = "textures";
        let mut len: i32 = 0;
        let ptr = unsafe { acacia_asset_db_find(filter.as_ptr(), filter.len() as i32, &mut len) };
        assert!(len > 0);
        let json = unsafe { String::from_raw_parts(ptr, len as usize, len as usize) };
        assert!(json.contains("\"id1\""));
        assert!(!json.contains("\"id2\""));

        update_asset_database(vec![]);
    }

    #[test]
    fn id_to_path_found() {
        let _guard = TEST_LOCK.lock().unwrap();
        update_asset_database(vec![("abc-123".into(), "scenes/main.acacia".into())]);

        let id = "abc-123";
        let mut len: i32 = 0;
        let ptr = unsafe { acacia_asset_db_id_to_path(id.as_ptr(), id.len() as i32, &mut len) };
        assert!(!ptr.is_null());
        let path = unsafe { String::from_raw_parts(ptr, len as usize, len as usize) };
        assert_eq!(path, "scenes/main.acacia");

        update_asset_database(vec![]);
    }

    #[test]
    fn id_to_path_not_found() {
        let _guard = TEST_LOCK.lock().unwrap();
        update_asset_database(vec![]);
        let id = "nonexistent";
        let mut len: i32 = 0;
        let ptr = unsafe { acacia_asset_db_id_to_path(id.as_ptr(), id.len() as i32, &mut len) };
        assert!(ptr.is_null());
        assert_eq!(len, 0);
    }

    #[test]
    fn path_to_id_found() {
        let _guard = TEST_LOCK.lock().unwrap();
        update_asset_database(vec![("xyz-789".into(), "scripts/Player.cs".into())]);

        let path = "scripts/Player.cs";
        let mut len: i32 = 0;
        let ptr = unsafe { acacia_asset_db_path_to_id(path.as_ptr(), path.len() as i32, &mut len) };
        assert!(!ptr.is_null());
        let id = unsafe { String::from_raw_parts(ptr, len as usize, len as usize) };
        assert_eq!(id, "xyz-789");

        update_asset_database(vec![]);
    }

    #[test]
    fn path_to_id_accepts_canonical_uri_path() {
        let _guard = TEST_LOCK.lock().unwrap();
        update_asset_database(vec![("xyz-789".into(), "textures\\ground.png".into())]);

        let path = "project://assets/textures/ground.png";
        let mut len: i32 = 0;
        let ptr = unsafe { acacia_asset_db_path_to_id(path.as_ptr(), path.len() as i32, &mut len) };
        assert!(!ptr.is_null());
        let id = unsafe { String::from_raw_parts(ptr, len as usize, len as usize) };
        assert_eq!(id, "xyz-789");

        update_asset_database(vec![]);
    }

    #[test]
    fn delete_removes_file() {
        let _guard = TEST_LOCK.lock().unwrap();
        let dir = std::env::temp_dir().join("acacia_test_delete");
        let _ = std::fs::create_dir_all(&dir);
        let file = dir.join("test.txt");
        std::fs::write(&file, "hello").unwrap();

        set_project_assets_path(dir.clone());

        let path = "test.txt";
        let status = unsafe { acacia_asset_db_delete(path.as_ptr(), path.len() as i32) };
        assert_eq!(status, StatusCode::Ok);
        assert!(!file.exists());

        let _ = std::fs::remove_dir_all(&dir);
        update_asset_database(vec![]);
    }

    #[test]
    fn rename_changes_filename() {
        let _guard = TEST_LOCK.lock().unwrap();
        let dir = std::env::temp_dir().join("acacia_test_rename");
        let _ = std::fs::create_dir_all(&dir);
        let old_file = dir.join("old.txt");
        std::fs::write(&old_file, "content").unwrap();

        set_project_assets_path(dir.clone());

        let old = "old.txt";
        let new_name = "new.txt";
        let status = unsafe {
            acacia_asset_db_rename(
                old.as_ptr(),
                old.len() as i32,
                new_name.as_ptr(),
                new_name.len() as i32,
            )
        };
        assert_eq!(status, StatusCode::Ok);
        assert!(!old_file.exists());
        assert!(dir.join("new.txt").exists());

        let _ = std::fs::remove_dir_all(&dir);
        update_asset_database(vec![]);
    }

    #[test]
    fn move_relocates_file() {
        let _guard = TEST_LOCK.lock().unwrap();
        let dir = std::env::temp_dir().join("acacia_test_move");
        let _ = std::fs::create_dir_all(dir.join("sub"));
        let file = dir.join("file.txt");
        std::fs::write(&file, "data").unwrap();

        set_project_assets_path(dir.clone());

        let old = "file.txt";
        let new_path = "sub/file.txt";
        let status = unsafe {
            acacia_asset_db_move(
                old.as_ptr(),
                old.len() as i32,
                new_path.as_ptr(),
                new_path.len() as i32,
            )
        };
        assert_eq!(status, StatusCode::Ok);
        assert!(!file.exists());
        assert!(dir.join("sub/file.txt").exists());

        let _ = std::fs::remove_dir_all(&dir);
        update_asset_database(vec![]);
    }

    #[test]
    fn refresh_sets_flag() {
        let _guard = TEST_LOCK.lock().unwrap();
        REFRESH_REQUESTED.store(false, Ordering::SeqCst);
        let status = acacia_asset_db_refresh();
        assert_eq!(status, StatusCode::Ok);
        assert!(REFRESH_REQUESTED.load(Ordering::SeqCst));
        REFRESH_REQUESTED.store(false, Ordering::SeqCst);
    }

    #[test]
    fn delete_traversal_attack_blocked() {
        let _guard = TEST_LOCK.lock().unwrap();
        let dir = std::env::temp_dir().join("acacia_test_traversal");
        let _ = std::fs::create_dir_all(&dir);
        set_project_assets_path(dir.clone());

        let path = "../../../etc/passwd";
        let status = unsafe { acacia_asset_db_delete(path.as_ptr(), path.len() as i32) };
        assert_eq!(status, StatusCode::InvalidArgument);

        let _ = std::fs::remove_dir_all(&dir);
        update_asset_database(vec![]);
    }

    #[test]
    fn invalid_utf8_asset_database_inputs_are_rejected() {
        let _guard = TEST_LOCK.lock().unwrap();
        let invalid = [0xffu8];
        let mut len: i32 = 123;

        let ptr = unsafe { acacia_asset_db_find(invalid.as_ptr(), invalid.len() as i32, &mut len) };
        assert!(ptr.is_null());
        assert_eq!(len, 0);

        let status = unsafe { acacia_asset_db_delete(invalid.as_ptr(), invalid.len() as i32) };
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn find_filtered_restricts_to_folders() {
        let _guard = TEST_LOCK.lock().unwrap();
        update_asset_database(vec![
            ("id1".into(), "textures/ground.png".into()),
            ("id2".into(), "models/cube.glb".into()),
            ("id3".into(), "textures/sky.png".into()),
        ]);

        let filter = "";
        let folders = r#"["textures/"]"#;
        let mut len: i32 = 0;
        let ptr = unsafe {
            acacia_asset_db_find_filtered(
                filter.as_ptr(),
                filter.len() as i32,
                folders.as_ptr(),
                folders.len() as i32,
                &mut len,
            )
        };
        assert!(len > 0);
        let json = unsafe { String::from_raw_parts(ptr, len as usize, len as usize) };
        assert!(json.contains("\"id1\""));
        assert!(json.contains("\"id3\""));
        assert!(!json.contains("\"id2\""));

        update_asset_database(vec![]);
    }

    #[test]
    fn find_filtered_with_filter_and_folders() {
        let _guard = TEST_LOCK.lock().unwrap();
        update_asset_database(vec![
            ("id1".into(), "textures/ground.png".into()),
            ("id2".into(), "textures/sky.hdr".into()),
            ("id3".into(), "models/cube.glb".into()),
        ]);

        let filter = ".png";
        let folders = r#"["textures/"]"#;
        let mut len: i32 = 0;
        let ptr = unsafe {
            acacia_asset_db_find_filtered(
                filter.as_ptr(),
                filter.len() as i32,
                folders.as_ptr(),
                folders.len() as i32,
                &mut len,
            )
        };
        assert!(len > 0);
        let json = unsafe { String::from_raw_parts(ptr, len as usize, len as usize) };
        assert!(json.contains("\"id1\""));
        assert!(!json.contains("\"id2\""));
        assert!(!json.contains("\"id3\""));

        update_asset_database(vec![]);
    }

    #[test]
    fn find_filtered_invalid_folders_json_returns_null() {
        let _guard = TEST_LOCK.lock().unwrap();
        update_asset_database(vec![("id1".into(), "textures/ground.png".into())]);

        let filter = "";
        let folders = "not json";
        let mut len: i32 = 123;
        let ptr = unsafe {
            acacia_asset_db_find_filtered(
                filter.as_ptr(),
                filter.len() as i32,
                folders.as_ptr(),
                folders.len() as i32,
                &mut len,
            )
        };

        assert!(ptr.is_null());
        assert_eq!(len, 0);
        update_asset_database(vec![]);
    }

    #[test]
    fn get_dependencies_returns_empty() {
        let _guard = TEST_LOCK.lock().unwrap();
        let path = "textures/ground.png";
        let mut len: i32 = 0;
        let ptr =
            unsafe { acacia_asset_db_get_dependencies(path.as_ptr(), path.len() as i32, &mut len) };
        assert!(len > 0);
        let json = unsafe { String::from_raw_parts(ptr, len as usize, len as usize) };
        assert_eq!(json, "[]");
    }

    #[test]
    fn get_dependents_returns_empty() {
        let _guard = TEST_LOCK.lock().unwrap();
        let path = "textures/ground.png";
        let mut len: i32 = 0;
        let ptr =
            unsafe { acacia_asset_db_get_dependents(path.as_ptr(), path.len() as i32, &mut len) };
        assert!(len > 0);
        let json = unsafe { String::from_raw_parts(ptr, len as usize, len as usize) };
        assert_eq!(json, "[]");
    }

    #[test]
    fn dependency_queries_use_manifest_and_registry_files() {
        let _guard = TEST_LOCK.lock().unwrap();
        update_asset_database(vec![]);

        let project_dir = std::env::temp_dir().join("acacia_test_asset_db_deps");
        let assets_dir = project_dir.join("assets");
        let cache_dir = project_dir.join(".acacia-cache/imports");
        let _ = std::fs::remove_dir_all(&project_dir);
        std::fs::create_dir_all(&assets_dir).unwrap();
        std::fs::create_dir_all(&cache_dir).unwrap();

        let material_id = "550e8400-e29b-41d4-a716-446655440001";
        let texture_id = "550e8400-e29b-41d4-a716-446655440002";
        std::fs::write(
            project_dir.join("assets.registry"),
            format!(
                r#"
[[assets]]
id = "{material_id}"
path = "materials/hero.mat"

[[assets]]
id = "{texture_id}"
path = "textures/hero.png"
"#
            ),
        )
        .unwrap();
        std::fs::write(
            cache_dir.join("import.manifest"),
            format!(
                r#"
[[entries]]
asset_id = "{material_id}"
profile_name = "desktop"
input_fingerprint = "material"
output_hash = "material-out"
dependencies = ["{texture_id}"]

[[entries]]
asset_id = "{texture_id}"
profile_name = "desktop"
input_fingerprint = "texture"
output_hash = "texture-out"
dependencies = []
"#
            ),
        )
        .unwrap();

        set_project_assets_path(assets_dir);

        let path = "materials/hero.mat";
        let mut len: i32 = 0;
        let ptr =
            unsafe { acacia_asset_db_get_dependencies(path.as_ptr(), path.len() as i32, &mut len) };
        let json = unsafe { String::from_raw_parts(ptr, len as usize, len as usize) };
        assert_eq!(json, "[\"textures/hero.png\"]");

        let path = "textures/hero.png";
        let mut len: i32 = 0;
        let ptr =
            unsafe { acacia_asset_db_get_dependents(path.as_ptr(), path.len() as i32, &mut len) };
        let json = unsafe { String::from_raw_parts(ptr, len as usize, len as usize) };
        assert_eq!(json, "[\"materials/hero.mat\"]");

        let _ = std::fs::remove_dir_all(&project_dir);
        update_asset_database(vec![]);
    }

    #[test]
    fn labels_round_trip() {
        let _guard = TEST_LOCK.lock().unwrap();
        let path = "textures/ground.png";
        let labels = r#"["environment","terrain"]"#;

        let status = unsafe {
            acacia_asset_db_set_labels(
                path.as_ptr(),
                path.len() as i32,
                labels.as_ptr(),
                labels.len() as i32,
            )
        };
        assert_eq!(status, StatusCode::Ok);

        let mut len: i32 = 0;
        let ptr = unsafe { acacia_asset_db_get_labels(path.as_ptr(), path.len() as i32, &mut len) };
        assert!(len > 0);
        let json = unsafe { String::from_raw_parts(ptr, len as usize, len as usize) };
        assert!(json.contains("\"environment\""));
        assert!(json.contains("\"terrain\""));

        // Clear labels
        let empty = "[]";
        let status = unsafe {
            acacia_asset_db_set_labels(
                path.as_ptr(),
                path.len() as i32,
                empty.as_ptr(),
                empty.len() as i32,
            )
        };
        assert_eq!(status, StatusCode::Ok);

        let mut len2: i32 = 0;
        let ptr2 =
            unsafe { acacia_asset_db_get_labels(path.as_ptr(), path.len() as i32, &mut len2) };
        let json2 = unsafe { String::from_raw_parts(ptr2, len2 as usize, len2 as usize) };
        assert_eq!(json2, "[]");
    }

    #[test]
    fn set_labels_rejects_empty_label_entries() {
        let _guard = TEST_LOCK.lock().unwrap();
        let path = "textures/ground.png";
        let labels = r#"["environment"," "]"#;

        let status = unsafe {
            acacia_asset_db_set_labels(
                path.as_ptr(),
                path.len() as i32,
                labels.as_ptr(),
                labels.len() as i32,
            )
        };

        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn batch_editing_depth() {
        let _guard = TEST_LOCK.lock().unwrap();
        BATCH_DEPTH.store(0, Ordering::SeqCst);
        REFRESH_REQUESTED.store(false, Ordering::SeqCst);

        let status = acacia_asset_db_start_batch();
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(BATCH_DEPTH.load(Ordering::SeqCst), 1);

        let status = acacia_asset_db_start_batch();
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(BATCH_DEPTH.load(Ordering::SeqCst), 2);

        let status = acacia_asset_db_stop_batch();
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(BATCH_DEPTH.load(Ordering::SeqCst), 1);
        assert!(!REFRESH_REQUESTED.load(Ordering::SeqCst));

        let status = acacia_asset_db_stop_batch();
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(BATCH_DEPTH.load(Ordering::SeqCst), 0);
        assert!(REFRESH_REQUESTED.load(Ordering::SeqCst));

        let status = acacia_asset_db_stop_batch();
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(BATCH_DEPTH.load(Ordering::SeqCst), 0);

        BATCH_DEPTH.store(0, Ordering::SeqCst);
        REFRESH_REQUESTED.store(false, Ordering::SeqCst);
    }

    #[test]
    fn get_sub_folders_lists_directories() {
        let _guard = TEST_LOCK.lock().unwrap();
        let dir = std::env::temp_dir().join("acacia_test_subfolders");
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::create_dir_all(dir.join("sub1"));
        let _ = std::fs::create_dir_all(dir.join("sub2"));
        std::fs::write(dir.join("file.txt"), "data").unwrap();

        set_project_assets_path(dir.clone());

        let path = "";
        let mut len: i32 = 0;
        let ptr =
            unsafe { acacia_asset_db_get_sub_folders(path.as_ptr(), path.len() as i32, &mut len) };
        assert!(len > 0);
        let json = unsafe { String::from_raw_parts(ptr, len as usize, len as usize) };
        assert!(json.contains("sub1"));
        assert!(json.contains("sub2"));
        assert!(!json.contains("file.txt"));

        let _ = std::fs::remove_dir_all(&dir);
        update_asset_database(vec![]);
    }

    #[test]
    fn list_directory_lists_all_entries() {
        let _guard = TEST_LOCK.lock().unwrap();
        let dir = std::env::temp_dir().join("acacia_test_listdir");
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::create_dir_all(dir.join("subdir"));
        std::fs::write(dir.join("file.txt"), "data").unwrap();

        set_project_assets_path(dir.clone());

        let path = "";
        let mut len: i32 = 0;
        let ptr =
            unsafe { acacia_asset_db_list_directory(path.as_ptr(), path.len() as i32, &mut len) };
        assert!(len > 0);
        let json = unsafe { String::from_raw_parts(ptr, len as usize, len as usize) };
        assert!(json.contains("subdir"));
        assert!(json.contains("file.txt"));

        let _ = std::fs::remove_dir_all(&dir);
        update_asset_database(vec![]);
    }
}
