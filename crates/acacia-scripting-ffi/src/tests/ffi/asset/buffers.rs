use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::peek_last_error;

use crate::ffi::asset::{
    acacia_asset_dependency_count_ref, acacia_asset_dependency_ref, acacia_asset_handle_error, acacia_asset_load_label,
    acacia_asset_unload_label,
};
use acacia_scripting_core::abi::{Out, out_value};

/// A null label that claims bytes used to be read as a slice; it is now
/// refused with the export's old failure value and names the argument.
#[test]
fn a_null_label_with_a_length_is_refused_by_name() {
    // SAFETY: the export rejects a null pointer with a nonzero length before reading.
    let count = unsafe { acacia_asset_unload_label(std::ptr::null(), 4) };
    assert_eq!(count, -1);
    assert_eq!(peek_last_error(), "label_ptr: null pointer with length 4");

    // SAFETY: the export rejects a null pointer with a nonzero length before reading.
    let (status, _) = out_value(|out| unsafe { acacia_asset_load_label(std::ptr::null(), 4, out) });
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(peek_last_error(), "label_ptr: null pointer with length 4");
}

/// Negative lengths are refused before any byte is touched, for text read in
/// and for text copied out, each with its old failure value.
#[test]
fn a_negative_length_is_refused_by_name() {
    let label = "level_1";
    // SAFETY: the export rejects the negative length before reading `label`.
    let count = unsafe { acacia_asset_unload_label(label.as_ptr(), -1) };
    assert_eq!(count, -1);
    assert_eq!(peek_last_error(), "label_ptr: negative length -1");

    let mut buffer = [0u8; 4];
    // SAFETY: the export rejects the negative length before writing `buffer`.
    let len = unsafe { acacia_asset_handle_error(99999, buffer.as_mut_ptr(), -1) };
    assert_eq!(len, -1);
    assert_eq!(peek_last_error(), "out_ptr: negative length -1");
}

/// A missing asset id and a missing id output each name their argument and
/// keep the export's old failure value.
#[test]
fn a_null_asset_id_or_output_is_refused_by_name() {
    assert_eq!(acacia_asset_dependency_count_ref(None), i32::MIN);
    assert_eq!(peek_last_error(), "asset_id_ptr: null pointer");

    let id = [1u8; 16];
    let status = acacia_asset_dependency_ref(Some(&id), 0, Out::null());
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(peek_last_error(), "out_asset_id_ptr: null pointer");
}

/// A null pointer with length 0 is the empty label, so the call reaches the
/// export's own blank check instead of a pointer error.
#[test]
fn a_null_empty_label_reads_as_blank() {
    // SAFETY: a null pointer with length 0 is the empty buffer.
    let count = unsafe { acacia_asset_unload_label(std::ptr::null(), 0) };
    assert_eq!(count, -1);
    assert_eq!(peek_last_error(), "label cannot be empty");
}
