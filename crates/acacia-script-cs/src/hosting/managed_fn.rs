//! Typed resolution of the function pointers the .NET host hands back.
//!
//! hostfxr and CoreCLR return every entry point as a `void*`. Rust has no
//! cast from a data pointer to a function pointer, so [`resolve`] holds the
//! one conversion, and [`ManagedFn`] limits it to the native signatures the
//! engine, the editor, the importer and their tests resolve.

use std::ffi::c_void;
use std::mem::{size_of, transmute_copy};

use super::hostfxr::LoadAssemblyAndGetFunctionPointerFn;

mod sealed {
    pub trait Sealed {}
}

/// A function pointer type a managed entry point can be resolved as.
///
/// The trait is sealed: the list below names every signature that is resolved
/// from the .NET host, and no other type can implement it.
pub trait ManagedFn: sealed::Sealed + Copy {}

macro_rules! managed_fn {
    ($($signature:ty,)*) => {
        $(
            impl sealed::Sealed for $signature {}
            impl ManagedFn for $signature {}
        )*
    };
}

// Each entry is one structural signature; aliases of the same signature share
// it. The comments name the callers that resolve it.
managed_fn! {
    // hostfxr's `load_assembly_and_get_function_pointer` delegate.
    LoadAssemblyAndGetFunctionPointerFn,
    // Frees, shutdowns and the editor's `void` entries. They take no pointer,
    // so the type is safe.
    extern "C" fn(),
    // Bootstrap, version, reload-mode, FFI toggle, and play-phase entries, safe
    // for the same reason.
    extern "C" fn() -> i32,
    extern "C" fn(i32) -> i32,
    // Play-mode result release.
    unsafe extern "C" fn(*mut u8),
    // Editor live-host binding: the dispatch, report, plugin error and plugin
    // signature check callbacks, and the session wake, refresh and event
    // subscription calls with the session they are made for.
    unsafe extern "C" fn(unsafe extern "C" fn(*const u8, i32, *mut u8, i32) -> i32),
    unsafe extern "C" fn(unsafe extern "C" fn(i32, *const u8, i32)),
    unsafe extern "C" fn(extern "C" fn() -> *const u8),
    unsafe extern "C" fn(
        unsafe extern "C" fn(*const u8, usize, *const u8, usize, *const u8, usize) -> i32,
    ),
    unsafe extern "C" fn(extern "C" fn(u64), extern "C" fn(u64), u64),
    unsafe extern "C" fn(extern "C" fn(u64, u32)),
    // Error and handler readers that copy into a caller buffer.
    unsafe extern "C" fn(*mut u8, i32) -> i32,
    unsafe extern "C" fn(*mut u8, i32, i32) -> i32,
    // Terrain probe results in the script-cs tests.
    unsafe extern "C" fn(*mut f32, i32) -> i32,
    // Script dispatch packets.
    unsafe extern "C" fn(*mut u8, u32) -> u32,
    // Calls that take one UTF-8 string.
    unsafe extern "C" fn(*const u8, i32) -> i32,
    // Calls that write a pinned UTF-8 result.
    unsafe extern "C" fn(*mut *mut u8, *mut i32) -> i32,
    // Data-asset reload.
    unsafe extern "C" fn(*const u8, i32, *const u8, i32) -> i32,
    // Request/reply calls and the managed test dispatch bridge.
    unsafe extern "C" fn(*const u8, i32, *mut u8, i32) -> i32,
    // Editor tool keys.
    unsafe extern "C" fn(*const u8, i32, i32, i32) -> i32,
    // Calls that take a UTF-8 string and write a pinned UTF-8 result.
    unsafe extern "C" fn(*const u8, i32, *mut *mut u8, *mut i32) -> i32,
    // Data-asset load.
    unsafe extern "C" fn(*const u8, i32, u64, *const u8, i32) -> i32,
    // Hot-reload metadata patches.
    unsafe extern "C" fn(*const u8, i32, *const u8, i32, *const u8, i32) -> i32,
    // Importer assembly load.
    unsafe extern "C" fn(*const u8, i32, *const u8, i32, *mut *mut u8, *mut i32) -> i32,
    // Importer runs.
    unsafe extern "C" fn(i32, *const u8, i32, *mut *mut u8, *mut i32) -> i32,
    // Editor tool pointer events.
    unsafe extern "C" fn(i32, i32, i32, *const f32) -> i32,
    // Native plugin library registration with the managed import resolver.
    unsafe extern "C" fn(*const u8, i32, *const u8, i32),
    unsafe extern "C" fn(*const u8, i32),
    // The script-cs test fixtures below take only plain values, or raw
    // pointers where the type is `unsafe`.
    unsafe extern "C" fn(*const u8) -> i32,
    unsafe extern "C" fn(u64, *const u8) -> i32,
    unsafe extern "C" fn(u64, u64),
    unsafe extern "C" fn(u32, u64, u64) -> i32,
    unsafe extern "C" fn(u64, *const u8, u64, *mut u64) -> i32,
    unsafe extern "C" fn(u64, *const u8, u64, i32, *mut u64) -> i32,
    extern "C" fn() -> u64,
    extern "C" fn() -> f32,
    extern "C" fn(i32),
    extern "C" fn(i32) -> u64,
    extern "C" fn(i32) -> i64,
    extern "C" fn(i32, i32) -> i32,
    extern "C" fn(u32, u8) -> u64,
    extern "C" fn(u64),
    extern "C" fn(u64) -> i32,
    extern "C" fn(u64) -> f32,
    extern "C" fn(u64, i32),
    extern "C" fn(u64, f32),
    extern "C" fn(u64, i32) -> i32,
    extern "C" fn(u64, f32) -> i32,
    extern "C" fn(u64, f64) -> i32,
    extern "C" fn(u64, u64) -> i32,
    extern "C" fn(u64, i32, i32) -> i32,
    extern "C" fn(u64, i32, u32) -> i32,
    extern "C" fn(u64, f32, f32) -> i32,
    extern "C" fn(u64, u64, u32) -> i32,
    extern "C" fn(u64, u64, u32, u64) -> i32,
}

/// Convert a function pointer the .NET host returned into its typed form.
/// Returns `None` for a null pointer.
///
/// # Safety
///
/// `ptr` must be null or a function pointer that hostfxr or the managed
/// runtime produced for an entry point whose native signature is exactly `F`.
/// Choosing a safe `F` promises that the entry point takes no pointer and that
/// every call, with any argument values and in any runtime state, is sound: the
/// managed side reports a wrong state as a status code. An entry that reads or
/// writes caller memory must be resolved as an `unsafe extern "C" fn`. The
/// runtime that produced `ptr` must stay loaded for every call through the
/// returned value.
pub unsafe fn resolve<F: ManagedFn>(ptr: *mut c_void) -> Option<F> {
    const {
        assert!(size_of::<F>() == size_of::<*mut c_void>());
    }
    if ptr.is_null() {
        return None;
    }
    // SAFETY: every `ManagedFn` is a function pointer, which has the size of
    // a data pointer (checked above) and no niche besides null, ruled out
    // here. The caller guarantees `ptr` is an entry point of signature `F`.
    Some(unsafe { transmute_copy::<*mut c_void, F>(&ptr) })
}
