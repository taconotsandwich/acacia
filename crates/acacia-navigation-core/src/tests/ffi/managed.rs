use crate::ffi::ERROR_INVALID_HANDLE;
use crate::ffi::managed::FfiNavMeshHit;
use crate::ffi::managed::bake::{
    FfiNavMeshBakeSettings, acacia_nav_bake_tiled_count, acacia_nav_bake_tiled_destroy,
};
use crate::ffi::managed::path::{
    acacia_nav_path_handle_is_complete, acacia_nav_path_handle_try_take,
};
use acacia_scripting_core::abi::Out;

#[test]
fn managed_layouts_match_the_bindgen_contract() {
    assert_eq!(std::mem::size_of::<FfiNavMeshHit>(), 36);
    assert_eq!(std::mem::align_of::<FfiNavMeshHit>(), 4);
    assert_eq!(std::mem::size_of::<FfiNavMeshBakeSettings>(), 40);
    assert_eq!(std::mem::align_of::<FfiNavMeshBakeSettings>(), 4);
}

#[test]
fn path_and_bake_handles_reject_invalid_values() {
    assert!(!acacia_nav_path_handle_is_complete(0));
    assert_eq!(
        // SAFETY: a null buffer with capacity zero is a query.
        unsafe {
            acacia_nav_path_handle_try_take(
                0,
                std::ptr::null_mut(),
                0,
                Out::null(),
                Out::null(),
                Out::null(),
            )
        },
        ERROR_INVALID_HANDLE
    );
    assert_eq!(acacia_nav_bake_tiled_count(0), -1);
    assert!(!acacia_nav_bake_tiled_destroy(0));
}
