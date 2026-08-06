//! Read-only query FFI: id/path lookups, folder scans, dependency-graph
//! queries, and asset-type classification. Every function marshals its result
//! as a JSON string or path allocated for the caller to free.

use crate::error_buffer::set_last_error;

use super::path::{
    alloc_result, json_string_array, normalize_asset_db_path, null_result, read_optional_str,
    read_required_str, resolve_asset_path, resolve_asset_path_with_base,
};
use super::state::{normalize_strings, STATE};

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

    let asset_type = acacia_asset::asset_kind_for_extension(&ext).unwrap_or(match ext.as_str() {
        "png" | "jpg" | "jpeg" | "tga" | "bmp" | "hdr" | "exr" => "Texture",
        "cs" => "Script",
        "acacia" => "Node",
        "wav" | "mp3" | "ogg" | "flac" => "Audio",
        _ => "Unknown",
    });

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
    match dependency_paths_for(path, false) {
        Ok(json) => alloc_result(&json, out_len),
        Err(error) => {
            set_last_error(&format!(
                "asset dependency manifest refresh failed: {error}"
            ));
            null_result(out_len)
        }
    }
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
    match dependency_paths_for(path, true) {
        Ok(json) => alloc_result(&json, out_len),
        Err(error) => {
            set_last_error(&format!(
                "asset dependency manifest refresh failed: {error}"
            ));
            null_result(out_len)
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

fn dependency_paths_for(
    path: &str,
    reverse: bool,
) -> Result<String, acacia_asset::AssetRegistryError> {
    let Some(path) = normalize_asset_db_path(path) else {
        return Ok("[]".to_string());
    };

    // The guard is only written through by the authoring-gated refresh below.
    #[cfg_attr(not(feature = "authoring"), allow(unused_mut))]
    let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    #[cfg(feature = "authoring")]
    state.refresh_from_project_files()?;
    let Some(entry) = state.entry_by_path(&path) else {
        return Ok("[]".to_string());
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
    Ok(json_string_array(&refs))
}
