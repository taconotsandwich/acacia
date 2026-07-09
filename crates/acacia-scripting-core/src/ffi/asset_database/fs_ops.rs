//! Filesystem-mutation FFI: delete/rename/move/import/copy/trash/create-folder
//! plus the folder probe and the refresh trigger. These perform real
//! `std::fs` I/O against the traversal-validated project assets directory.

use std::sync::atomic::Ordering;

use crate::error_buffer::set_last_error;
use crate::status::StatusCode;

use super::path::{
    normalize_asset_file_name, read_optional_str, read_required_str, resolve_asset_path,
};
use super::state::{REFRESH_REQUESTED, STATE};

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
