//! The tiled bake output handles and their settings layout.

use acacia_navigation3d_ffi::{
    FfiNavMeshBakeSettings3D, acacia_nav3d_bake_tiled_count, acacia_nav3d_bake_tiled_destroy,
};

#[test]
fn ffi_bake_settings_layout() {
    // Must match the bindgen-generated struct on the C# side, 40 bytes
    // total with explicit padding bytes so the layout is identical
    // across alignment boundaries.
    assert_eq!(std::mem::size_of::<FfiNavMeshBakeSettings3D>(), 40);
    assert_eq!(std::mem::align_of::<FfiNavMeshBakeSettings3D>(), 4);
}

#[test]
fn ffi_bake_tiled_count_invalid_handle_returns_minus_one() {
    assert_eq!(acacia_nav3d_bake_tiled_count(0), -1);
    assert_eq!(acacia_nav3d_bake_tiled_count(u64::MAX), -1);
}

#[test]
fn ffi_bake_tiled_destroy_invalid_handle_is_safe() {
    assert!(!acacia_nav3d_bake_tiled_destroy(0));
    assert!(!acacia_nav3d_bake_tiled_destroy(u64::MAX));
}
