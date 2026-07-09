//! Per-asset label storage FFI and the nestable batch-editing depth counter.
//! Both guard shared statics ([`LABELS`] and
//! [`BATCH_DEPTH`](super::state::BATCH_DEPTH)) rather than the entry index.

use std::collections::HashMap;
use std::sync::atomic::Ordering;

use crate::error_buffer::set_last_error;
use crate::status::StatusCode;

use super::path::{
    alloc_result, json_string_array, normalize_asset_db_path, null_result, read_required_str,
};
use super::state::{normalize_strings, BATCH_DEPTH, LABELS, REFRESH_REQUESTED};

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
