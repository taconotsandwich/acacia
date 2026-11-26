use crate::managed::FfiNavMeshHit3D;
use crate::query::{acacia_nav3d_path_handle_is_complete, acacia_nav3d_path_handle_try_take};
use crate::status::ERROR_INVALID_HANDLE;
use acacia_scripting_core::abi::Out;

#[test]
fn managed_layouts_match_the_bindgen_contract() {
    assert_eq!(std::mem::size_of::<FfiNavMeshHit3D>(), 36);
    assert_eq!(std::mem::align_of::<FfiNavMeshHit3D>(), 4);
}

#[test]
fn path_handles_reject_invalid_values() {
    assert!(!acacia_nav3d_path_handle_is_complete(0));
    assert_eq!(
        // SAFETY: a null buffer with capacity zero is a query.
        unsafe {
            acacia_nav3d_path_handle_try_take(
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
}

#[test]
fn status_codes_match_the_managed_contract() {
    use crate::status::{
        ERROR_INVALID_ARG, ERROR_NO_WORLD, ERROR_PENDING, FFI_ERROR, FFI_FALSE, FFI_TRUE, TRUNCATED,
    };
    assert_eq!(
        (
            ERROR_INVALID_ARG,
            ERROR_NO_WORLD,
            ERROR_INVALID_HANDLE,
            ERROR_PENDING,
            TRUNCATED
        ),
        (-2, -3, -4, -5, -1)
    );
    assert_eq!((FFI_FALSE, FFI_TRUE, FFI_ERROR), (0, 1, 255));
}
