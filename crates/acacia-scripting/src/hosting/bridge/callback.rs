use std::ffi::c_void;
use std::path::Path;

use crate::hosting::runtime::{CoreClrRuntime, ScriptingError};

/// Resolve a single managed callback function pointer by type and method name.
///
/// Shared low-level helper used by all of the `CoreClrHost` dispatcher
/// resolution paths (`ScriptBridge`/`DataBridge`, `PlayModeRuntime`, the
/// generated per-project `GeneratedRuntimeBootstrap`, and the assembly
/// hot-plug lifecycle entry points).
pub(super) fn resolve_callback<T>(
    runtime: &CoreClrRuntime,
    assembly_path: &Path,
    type_name: &str,
    method_name: &str,
) -> Result<T, ScriptingError> {
    assert!(
        std::mem::size_of::<T>() == std::mem::size_of::<*mut c_void>(),
        "resolve_callback: size of T must equal size of *mut c_void (function pointer)"
    );
    let ptr = runtime
        .get_function_pointer(assembly_path, type_name, method_name)
        .map_err(|err| match err {
            ScriptingError::LoadFailed(code) => ScriptingError::FunctionNotFound {
                type_name: type_name.to_owned(),
                method_name: format!(
                    "{method_name}: load_assembly_and_get_function_pointer failed with code {code:#010x}"
                ),
            },
            other => other,
        })?;
    // Safety: ptr comes from get_function_pointer, which validates that the
    // managed method exists and has the [UnmanagedCallersOnly] attribute.
    // The assert above guarantees T is a function pointer type of the same size
    // as *mut c_void. The caller is responsible for ensuring T matches the
    // actual managed function signature.
    Ok(unsafe { std::mem::transmute_copy::<*mut c_void, T>(&ptr) })
}
