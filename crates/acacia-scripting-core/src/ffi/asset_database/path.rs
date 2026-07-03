//! Path normalization, traversal-safe resolution, and the small FFI
//! marshalling helpers (string reads, JSON array building, result allocation)
//! shared across the asset-database FFI surface.

use std::path::{Path, PathBuf};

use crate::error_buffer::set_last_error;
use crate::status::StatusCode;

use super::state::STATE;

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

pub(crate) unsafe fn read_optional_str<'a>(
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

pub(crate) unsafe fn read_required_str<'a>(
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

pub(crate) fn null_result(out_len: *mut i32) -> *mut u8 {
    if !out_len.is_null() {
        unsafe {
            *out_len = 0;
        }
    }
    std::ptr::null_mut()
}

pub(crate) unsafe fn alloc_result(s: &str, out_len: *mut i32) -> *mut u8 {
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
pub(crate) fn resolve_asset_path(relative: &str) -> Option<PathBuf> {
    let state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let base = state.project_assets_path.as_ref()?;
    let relative = normalize_asset_db_path(relative)?;
    Some(base.join(relative))
}

/// Like [`resolve_asset_path`] but also returns the base (project assets) path.
pub(crate) fn resolve_asset_path_with_base(relative: &str) -> Option<(PathBuf, PathBuf)> {
    let state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let base = state.project_assets_path.as_ref()?.clone();
    let relative = normalize_asset_db_path(relative)?;
    Some((base.join(relative), base))
}

pub(crate) fn normalize_asset_db_path(path: &str) -> Option<String> {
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

pub(crate) fn normalize_asset_file_name(name: &str) -> Option<String> {
    let normalized = normalize_asset_db_path(name)?;
    if normalized.is_empty() || normalized.contains('/') {
        return None;
    }
    Some(normalized)
}

/// Build a JSON array of strings, properly escaping special characters.
pub(crate) fn json_string_array(items: &[&str]) -> String {
    format!(
        "[{}]",
        items
            .iter()
            .map(|s| format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\"")))
            .collect::<Vec<_>>()
            .join(",")
    )
}
