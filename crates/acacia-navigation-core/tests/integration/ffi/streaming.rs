//! Streaming policy, tile source installation and the streaming tick.

use std::mem::MaybeUninit;

use acacia_navigation_core::ffi::{
    acacia_tiled_nav_create, acacia_tiled_nav_destroy, acacia_tiled_nav_set_filesystem_source,
    acacia_tiled_nav_set_streaming_policy, acacia_tiled_nav_tick_streaming,
};
use acacia_scripting_core::error_buffer::peek_last_error;

use super::grid_tile_bytes;

/// The five counters `acacia_tiled_nav_tick_streaming` reports.
#[derive(Debug, PartialEq)]
struct TickCounts {
    loaded: u32,
    unloaded: u32,
    pending: u32,
    failed: u32,
    excess_in_range: u32,
}

/// Ticks `handle` once and returns its counters, or `None` when the tick
/// fails.
fn tick(handle: u64) -> Option<TickCounts> {
    let mut slots = [MaybeUninit::<u32>::uninit(); 5];
    let [loaded, unloaded, pending, failed, excess_in_range] = &mut slots;
    if !acacia_tiled_nav_tick_streaming(
        handle,
        Some(loaded),
        Some(unloaded),
        Some(pending),
        Some(failed),
        Some(excess_in_range),
    ) {
        return None;
    }
    // SAFETY: a successful tick writes every counter it was given.
    let [loaded, unloaded, pending, failed, excess_in_range] =
        slots.map(|slot| unsafe { slot.assume_init() });
    Some(TickCounts {
        loaded,
        unloaded,
        pending,
        failed,
        excess_in_range,
    })
}

#[test]
fn set_streaming_policy_rejects_invalid_handle() {
    assert!(!acacia_tiled_nav_set_streaming_policy(
        0, 0.0, 0.0, 0.0, 5.0, 4
    ));
    assert!(!acacia_tiled_nav_set_streaming_policy(
        u64::MAX,
        0.0,
        0.0,
        0.0,
        5.0,
        4
    ));
}

#[test]
fn set_streaming_policy_rejects_non_finite_args() {
    let h = acacia_tiled_nav_create(10.0, 0);
    assert!(!acacia_tiled_nav_set_streaming_policy(
        h,
        f32::NAN,
        0.0,
        0.0,
        5.0,
        4
    ));
    assert!(!acacia_tiled_nav_set_streaming_policy(
        h, 0.0, 0.0, 0.0, -1.0, 4
    ));
    acacia_tiled_nav_destroy(h);
}

#[test]
fn set_streaming_policy_accepts_valid_args() {
    let h = acacia_tiled_nav_create(10.0, 0);
    assert!(acacia_tiled_nav_set_streaming_policy(
        h, 0.0, 0.0, 0.0, 5.0, 4
    ));
    acacia_tiled_nav_destroy(h);
}

#[test]
fn set_filesystem_source_round_trip() {
    use std::ffi::CString;

    let dir = std::env::temp_dir();
    let path = CString::new(dir.to_string_lossy().as_bytes()).unwrap();
    let h = acacia_tiled_nav_create(10.0, 0);
    // SAFETY: `path` is a NUL-terminated string that outlives the calls, and
    // a null path is refused before any read.
    unsafe {
        assert!(acacia_tiled_nav_set_filesystem_source(h, path.as_ptr()));
        // Invalid handle returns false.
        assert!(!acacia_tiled_nav_set_filesystem_source(0, path.as_ptr()));
        // Null path returns false.
        assert!(!acacia_tiled_nav_set_filesystem_source(h, std::ptr::null()));
    }
    assert_eq!(peek_last_error(), "tile_dir: null pointer");
    acacia_tiled_nav_destroy(h);
}

#[test]
fn tick_streaming_reports_zeros_without_policy() {
    let h = acacia_tiled_nav_create(10.0, 0);
    assert_eq!(
        tick(h),
        Some(TickCounts {
            loaded: 0,
            unloaded: 0,
            pending: 0,
            failed: 0,
            excess_in_range: 0,
        })
    );
    acacia_tiled_nav_destroy(h);
}

#[test]
fn tick_streaming_rejects_invalid_handle() {
    assert!(!acacia_tiled_nav_tick_streaming(
        0, None, None, None, None, None
    ));
}

/// End-to-end FFI smoke: write a real ATIL tile to a tempdir, point a
/// FilesystemTileSource at it, drive `tick_streaming` until the tile
/// loads.
#[test]
fn tick_streaming_loads_tile_via_filesystem_source() {
    use std::ffi::CString;

    let bytes = grid_tile_bytes();

    let dir = tempfile::tempdir().expect("tempdir");
    let tile_path = dir.path().join("tile_0_0.atil");
    std::fs::write(&tile_path, &bytes).expect("write tile bytes");

    let dir_cstr = CString::new(dir.path().to_string_lossy().as_bytes()).unwrap();
    let h = acacia_tiled_nav_create(10.0, 0);
    assert_ne!(h, 0);
    // SAFETY: `dir_cstr` is a NUL-terminated string that outlives the call.
    unsafe {
        assert!(acacia_tiled_nav_set_filesystem_source(h, dir_cstr.as_ptr()));
    }
    // Anchor inside tile (0, 0).
    assert!(acacia_tiled_nav_set_streaming_policy(
        h, 5.0, 0.0, 5.0, 2.0, 16
    ));

    // Tick until at least one tile loads, with a modest timeout.
    let mut total_loaded = 0_u32;
    for _ in 0..50 {
        let counts = tick(h).expect("tick succeeds on a live handle");
        total_loaded += counts.loaded;
        if counts.pending == 0 && total_loaded > 0 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(
        total_loaded >= 1,
        "expected the central tile to load, got total_loaded={}",
        total_loaded
    );
    acacia_tiled_nav_destroy(h);
}
