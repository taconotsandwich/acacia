//! Streaming policy, tile source installation and the streaming tick.

use acacia_navigation_core::ffi::{
    acacia_tiled_nav_bake_test_grid_tile, acacia_tiled_nav_create, acacia_tiled_nav_destroy,
    acacia_tiled_nav_free_test_bytes, acacia_tiled_nav_set_filesystem_source,
    acacia_tiled_nav_set_streaming_policy, acacia_tiled_nav_tick_streaming,
};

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
    unsafe {
        assert!(acacia_tiled_nav_set_filesystem_source(h, path.as_ptr()));
        // Invalid handle returns false.
        assert!(!acacia_tiled_nav_set_filesystem_source(0, path.as_ptr()));
        // Null path returns false.
        assert!(!acacia_tiled_nav_set_filesystem_source(h, std::ptr::null()));
    }
    acacia_tiled_nav_destroy(h);
}

#[test]
fn tick_streaming_reports_zeros_without_policy() {
    let h = acacia_tiled_nav_create(10.0, 0);
    unsafe {
        let mut loaded: u32 = 99;
        let mut unloaded: u32 = 99;
        let mut pending: u32 = 99;
        let mut failed: u32 = 99;
        let mut excess_in_range: u32 = 99;
        assert!(acacia_tiled_nav_tick_streaming(
            h,
            &mut loaded,
            &mut unloaded,
            &mut pending,
            &mut failed,
            &mut excess_in_range,
        ));
        assert_eq!(loaded, 0);
        assert_eq!(unloaded, 0);
        assert_eq!(pending, 0);
        assert_eq!(failed, 0);
        assert_eq!(excess_in_range, 0);
    }
    acacia_tiled_nav_destroy(h);
}

#[test]
fn tick_streaming_rejects_invalid_handle() {
    unsafe {
        assert!(!acacia_tiled_nav_tick_streaming(
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        ));
    }
}

/// End-to-end FFI smoke: write a real ATIL tile to a tempdir, point a
/// FilesystemTileSource at it, drive `tick_streaming` until the tile
/// loads.
#[test]
fn tick_streaming_loads_tile_via_filesystem_source() {
    use std::ffi::CString;

    // Reuse the test helper that mints an ATIL blob for tile (0, 0).
    let mut byte_len: u32 = 0;
    let ptr = unsafe { acacia_tiled_nav_bake_test_grid_tile(0, 0, &mut byte_len) };
    assert!(!ptr.is_null() && byte_len > 0);
    let bytes: Vec<u8> = unsafe { std::slice::from_raw_parts(ptr, byte_len as usize).to_vec() };
    unsafe { acacia_tiled_nav_free_test_bytes(ptr, byte_len) };

    let dir = tempfile::tempdir().expect("tempdir");
    let tile_path = dir.path().join("tile_0_0.atil");
    std::fs::write(&tile_path, &bytes).expect("write tile bytes");

    let dir_cstr = CString::new(dir.path().to_string_lossy().as_bytes()).unwrap();
    let h = acacia_tiled_nav_create(10.0, 0);
    assert_ne!(h, 0);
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
        let mut loaded: u32 = 0;
        let mut unloaded: u32 = 0;
        let mut pending: u32 = 0;
        let mut failed: u32 = 0;
        let mut excess_in_range: u32 = 0;
        unsafe {
            assert!(acacia_tiled_nav_tick_streaming(
                h,
                &mut loaded,
                &mut unloaded,
                &mut pending,
                &mut failed,
                &mut excess_in_range,
            ));
        }
        total_loaded += loaded;
        if pending == 0 && total_loaded > 0 {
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
