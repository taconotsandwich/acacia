use std::ffi::c_void;
use std::path::{Path, PathBuf};

use super::hostfxr::{Hostfxr, HostfxrError, LoadAssemblyAndGetFunctionPointerFn};
use super::managed_fn::{ManagedFn, resolve};
use super::strings::{HostChar, HostString};

/// Sentinel value from coreclr_delegates.h indicating the target method uses
/// `[UnmanagedCallersOnly]` rather than a named delegate type.
const UNMANAGEDCALLERSONLY_METHOD: *const HostChar = usize::MAX as *const HostChar;

/// Errors from the scripting runtime.
#[derive(Debug, thiserror::Error)]
pub enum ScriptingError {
    #[error(transparent)]
    Hostfxr(#[from] HostfxrError),
    #[error("assembly not found: {0}")]
    AssemblyNotFound(String),
    #[error("function not found: type={type_name}, method={method_name}")]
    FunctionNotFound {
        type_name: String,
        method_name: String,
    },
    #[error("load_assembly_and_get_function_pointer failed with code {0:#010x}")]
    LoadFailed(i32),
    #[error("managed gameplay assembly load failed: {0}")]
    ManagedLoadFailed(String),
}

/// A loaded .NET runtime via CoreCLR hostfxr.
pub struct CoreClrRuntime {
    load_fn: LoadAssemblyAndGetFunctionPointerFn,
}

impl CoreClrRuntime {
    /// Initialize the CoreCLR runtime from a `runtimeconfig.json`.
    ///
    /// A framework-dependent config (the dev / editor layout) initializes through
    /// the component path. A self-contained config — written by a desktop release
    /// publish and marked by `includedFrameworks` — cannot use that path
    /// (hostfxr rejects it), so it initializes the bundled runtime through the
    /// command-line path keyed on the game's entry assembly instead.
    pub fn init(hostfxr: &Hostfxr, runtime_config: &Path) -> Result<Self, ScriptingError> {
        let load_fn = if is_self_contained_config(runtime_config) {
            let app_assembly = self_contained_app_assembly(runtime_config)?;
            hostfxr.init_runtime_self_contained(&app_assembly)?
        } else {
            hostfxr.init_runtime(runtime_config)?
        };
        Ok(Self { load_fn })
    }

    /// Load an assembly and resolve a managed static method as the native
    /// function `F`.
    ///
    /// The target method must be `static` and decorated with `[UnmanagedCallersOnly]`
    /// in C#. Passing the `UNMANAGEDCALLERSONLY_METHOD` sentinel selects the
    /// `UnmanagedCallersOnly` path in the .NET runtime.
    ///
    /// # Safety
    ///
    /// `F` must be exactly the native signature of `type_name.method_name`, as
    /// [`resolve`] requires. The returned function is valid while this runtime
    /// stays loaded.
    pub unsafe fn get_function_pointer<F: ManagedFn>(
        &self,
        assembly_path: &Path,
        type_name: &str,
        method_name: &str,
    ) -> Result<F, ScriptingError> {
        if !assembly_path.exists() {
            return Err(ScriptingError::AssemblyNotFound(
                assembly_path.display().to_string(),
            ));
        }

        let assembly_cstr = HostString::from_path(assembly_path);
        let type_cstr = HostString::new(type_name);
        let method_cstr = HostString::new(method_name);

        let mut fn_ptr: *mut c_void = std::ptr::null_mut();

        // SAFETY: All HostString arguments are valid null-terminated platform
        // strings for the duration of the call. UNMANAGEDCALLERSONLY_METHOD is the sentinel value
        // `(char_t*)-1` from coreclr_delegates.h that tells the .NET runtime the
        // target method carries [UnmanagedCallersOnly]. The reserved parameter
        // must be null per the spec.
        let rc = unsafe {
            (self.load_fn)(
                assembly_cstr.as_ptr(),
                type_cstr.as_ptr(),
                method_cstr.as_ptr(),
                UNMANAGEDCALLERSONLY_METHOD,
                std::ptr::null_mut(),
                &mut fn_ptr,
            )
        };

        if rc < 0 {
            return Err(ScriptingError::LoadFailed(rc));
        }
        // SAFETY: the runtime wrote the entry point of `type_name.method_name`,
        // whose signature the caller guarantees is `F`.
        unsafe { resolve(fn_ptr) }.ok_or_else(|| ScriptingError::FunctionNotFound {
            type_name: type_name.to_owned(),
            method_name: method_name.to_owned(),
        })
    }
}

/// Whether a `runtimeconfig.json` describes a self-contained deployment.
///
/// A self-contained publish lists the bundled runtime under `includedFrameworks`;
/// a framework-dependent build lists shared frameworks under `frameworks`. The
/// distinction selects the hostfxr init path, so a missing/unreadable config is
/// treated as framework-dependent (the historical default).
fn is_self_contained_config(runtime_config: &Path) -> bool {
    std::fs::read_to_string(runtime_config)
        .map(|text| text.contains("includedFrameworks"))
        .unwrap_or(false)
}

/// Derive the game's entry assembly (`<Stem>.dll`) from its
/// `<Stem>.runtimeconfig.json`, for self-contained command-line initialization.
fn self_contained_app_assembly(runtime_config: &Path) -> Result<PathBuf, ScriptingError> {
    let not_found = || ScriptingError::AssemblyNotFound(runtime_config.display().to_string());
    let stem = runtime_config
        .file_name()
        .and_then(|name| name.to_str())
        .and_then(|name| name.strip_suffix(".runtimeconfig.json"))
        .ok_or_else(not_found)?;
    let dir = runtime_config.parent().ok_or_else(not_found)?;
    Ok(dir.join(format!("{stem}.dll")))
}
