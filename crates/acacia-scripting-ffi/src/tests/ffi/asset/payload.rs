use super::support::make_loaded_text_handle;
use crate::ffi::asset::{acacia_asset_handle_release, acacia_binary_asset_bytes, acacia_text_asset_text};

#[test]
fn binary_asset_bytes_negative_len_returns_negative() {
    let mut buffer = [0u8; 16];
    // SAFETY: the export rejects the negative length before writing `buffer`.
    let len = unsafe { acacia_binary_asset_bytes(99999, buffer.as_mut_ptr(), -1) };
    assert_eq!(len, -1);
}

/// The two-call protocol: ask with no buffer to learn the length, then ask
/// again with one that size. Both calls answer the full length; only the second
/// writes.
#[test]
fn text_asset_text_reports_length_before_it_copies() {
    let handle = make_loaded_text_handle("story");

    // SAFETY: a null pointer with length 0 asks for the length only.
    let needed = unsafe { acacia_text_asset_text(handle, std::ptr::null_mut(), 0) };
    assert_eq!(needed, "story".len() as i32);

    let mut buffer = vec![0u8; needed as usize];
    // SAFETY: `buffer` is `needed` writable bytes.
    let written = unsafe { acacia_text_asset_text(handle, buffer.as_mut_ptr(), needed) };
    assert_eq!(written, needed);
    assert_eq!(std::str::from_utf8(&buffer).unwrap(), "story");

    // A buffer shorter than the text still reports the full length and copies
    // only what fits.
    let mut short = [0u8; 2];
    // SAFETY: `short` is 2 writable bytes.
    let written = unsafe { acacia_text_asset_text(handle, short.as_mut_ptr(), 2) };
    assert_eq!(written, needed);
    assert_eq!(&short, b"st");

    acacia_asset_handle_release(handle);
}

#[test]
fn text_asset_text_on_a_non_text_handle_returns_negative() {
    // SAFETY: a null pointer with length 0 asks for the length only.
    let len = unsafe { acacia_text_asset_text(99999, std::ptr::null_mut(), 0) };
    assert_eq!(len, -1);
}
