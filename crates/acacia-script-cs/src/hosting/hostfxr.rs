use std::ffi::{c_int, c_void};
use std::path::{Path, PathBuf};

use super::managed_fn::resolve;
use super::strings::{HostChar, HostString};

/// Errors from hostfxr operations.
#[derive(Debug, thiserror::Error)]
pub enum HostfxrError {
    #[error("hostfxr library not found: {0}")]
    NotFound(String),
    #[error("failed to load hostfxr: {0}")]
    LoadFailed(String),
    #[error("failed to resolve symbol '{symbol}': {reason}")]
    SymbolNotFound { symbol: String, reason: String },
    #[error("hostfxr_initialize_for_runtime_config failed with code {0:#010x}")]
    InitFailed(i32),
    #[error("hostfxr_get_runtime_delegate failed with code {0:#010x}")]
    DelegateFailed(i32),
}

type HostfxrInitializeFn = unsafe extern "C" fn(
    runtime_config_path: *const HostChar,
    parameters: *const c_void,
    host_context_handle: *mut *mut c_void,
) -> c_int;

type HostfxrInitializeCommandLineFn = unsafe extern "C" fn(
    argc: c_int,
    argv: *const *const HostChar,
    parameters: *const c_void,
    host_context_handle: *mut *mut c_void,
) -> c_int;

type HostfxrGetRuntimeDelegateFn = unsafe extern "C" fn(
    host_context_handle: *mut c_void,
    delegate_type: i32,
    delegate: *mut *mut c_void,
) -> c_int;

type HostfxrCloseFn = unsafe extern "C" fn(host_context_handle: *mut c_void) -> c_int;

const HOSTFXR_DELEGATE_LOAD_ASSEMBLY_AND_GET_FUNCTION_POINTER: i32 = 5;

/// Function pointer type for the `load_assembly_and_get_function_pointer` delegate
/// returned by hostfxr. Callers must ensure all pointer arguments point to valid
/// null-terminated platform strings (UTF-16 on Windows) for the duration of the call.
pub type LoadAssemblyAndGetFunctionPointerFn = unsafe extern "system" fn(
    assembly_path: *const HostChar,
    type_name: *const HostChar,
    method_name: *const HostChar,
    delegate_type_name: *const HostChar,
    reserved: *mut c_void,
    function_pointer: *mut *mut c_void,
) -> c_int;

/// A loaded hostfxr library with its exported function pointers.
///
/// The `_library` field keeps the `libloading::Library` alive for the lifetime
/// of this struct. Dropping it would invalidate the function pointers stored
/// in the other fields, causing undefined behaviour on the next call.
pub struct Hostfxr {
    _library: libloading::Library,
    initialize: HostfxrInitializeFn,
    initialize_command_line: HostfxrInitializeCommandLineFn,
    get_runtime_delegate: HostfxrGetRuntimeDelegateFn,
    close: HostfxrCloseFn,
}

impl Hostfxr {
    /// Load the hostfxr library from the given path.
    pub fn load(path: &Path) -> Result<Self, HostfxrError> {
        // Safety: We are loading a known platform library. The library must
        // export the standard hostfxr ABI symbols resolved below.
        let library = unsafe {
            libloading::Library::new(path).map_err(|e| {
                HostfxrError::LoadFailed(format!(
                    "{}: {}",
                    path.display(),
                    acacia_dylib::format_error_chain(&e)
                ))
            })?
        };

        // Safety: Each symbol name is a valid null-terminated byte string matching
        // the exported name in the hostfxr ABI. We immediately dereference the
        // Symbol to copy the function pointer out before the temporary Symbol
        // goes out of scope. The Library outlives the copied pointer because it
        // is stored in the same struct.
        let initialize: HostfxrInitializeFn = unsafe {
            *library
                .get(b"hostfxr_initialize_for_runtime_config\0")
                .map_err(|e| HostfxrError::SymbolNotFound {
                    symbol: "hostfxr_initialize_for_runtime_config".to_owned(),
                    reason: acacia_dylib::format_error_chain(&e),
                })?
        };

        // SAFETY: `Library::get` requires the requested type to be the symbol's real type.
        // hostfxr.h declares `hostfxr_initialize_for_dotnet_command_line` as `int32_t
        // HOSTFXR_CALLTYPE (int argc, const char_t **argv, const hostfxr_initialize_parameters *,
        // hostfxr_handle *)`, which is `HostfxrInitializeCommandLineFn` (cdecl is `extern "C"`).
        // The `*` copies the pointer out of the borrowed `Symbol`, and `library` moves into
        // `_library` of the returned `Hostfxr`, so the code stays mapped while this copy is
        // reachable.
        let initialize_command_line: HostfxrInitializeCommandLineFn = unsafe {
            *library
                .get(b"hostfxr_initialize_for_dotnet_command_line\0")
                .map_err(|e| HostfxrError::SymbolNotFound {
                    symbol: "hostfxr_initialize_for_dotnet_command_line".to_owned(),
                    reason: acacia_dylib::format_error_chain(&e),
                })?
        };

        // SAFETY: hostfxr.h declares `hostfxr_get_runtime_delegate` as `int32_t HOSTFXR_CALLTYPE
        // (const hostfxr_handle, enum hostfxr_delegate_type, void **)`; the handle is a `void *`,
        // the C enum is `int`-sized, so `HostfxrGetRuntimeDelegateFn` is its exact type as
        // `Library::get` requires. The copied pointer is only reachable through the returned
        // `Hostfxr`, whose `_library` keeps the image loaded.
        let get_runtime_delegate: HostfxrGetRuntimeDelegateFn = unsafe {
            *library
                .get(b"hostfxr_get_runtime_delegate\0")
                .map_err(|e| HostfxrError::SymbolNotFound {
                    symbol: "hostfxr_get_runtime_delegate".to_owned(),
                    reason: acacia_dylib::format_error_chain(&e),
                })?
        };

        // SAFETY: `hostfxr_close` is `int32_t HOSTFXR_CALLTYPE (const hostfxr_handle)` in
        // hostfxr.h, which is exactly `HostfxrCloseFn`, so the type passed to `Library::get`
        // matches the export. The pointer copied out of the `Symbol` lives in the same `Hostfxr` as
        // `_library`, which keeps the library mapped for as long as the pointer exists.
        let close: HostfxrCloseFn = unsafe {
            *library
                .get(b"hostfxr_close\0")
                .map_err(|e| HostfxrError::SymbolNotFound {
                    symbol: "hostfxr_close".to_owned(),
                    reason: acacia_dylib::format_error_chain(&e),
                })?
        };

        Ok(Self {
            _library: library,
            initialize,
            initialize_command_line,
            get_runtime_delegate,
            close,
        })
    }

    /// Initialize the .NET runtime from a framework-dependent `runtimeconfig.json`
    /// and obtain the `load_assembly_and_get_function_pointer` delegate.
    ///
    /// This is the "component" hosting path. It rejects a self-contained config
    /// (one with `includedFrameworks`) with `InitFailed(0x80008093)` —
    /// "Initialization for self-contained components is not supported"; use
    /// [`Self::init_runtime_self_contained`] for those.
    ///
    /// The delegate remains valid as long as the `Hostfxr` instance (and therefore
    /// the underlying library) is kept alive.
    pub fn init_runtime(
        &self,
        runtime_config_path: &Path,
    ) -> Result<LoadAssemblyAndGetFunctionPointerFn, HostfxrError> {
        let config_cstr = HostString::from_path(runtime_config_path);
        let mut handle: *mut c_void = std::ptr::null_mut();

        // Safety: config_cstr is a valid null-terminated string for the duration
        // of the call. handle is a local out-parameter. null parameters are
        // permitted by the hostfxr spec for the optional `parameters` argument.
        let rc = unsafe { (self.initialize)(config_cstr.as_ptr(), std::ptr::null(), &mut handle) };

        self.runtime_delegate_from_init(rc, handle)
    }

    /// Initialize a *self-contained* .NET runtime by its application assembly and
    /// obtain the `load_assembly_and_get_function_pointer` delegate.
    ///
    /// A self-contained publish bundles the entire runtime and writes a
    /// `runtimeconfig.json` with `includedFrameworks`, which the component-init
    /// API rejects. The command-line init path (`initialize_for_dotnet_command_line`,
    /// with the app assembly as `argv[0]`) instead starts the bundled runtime
    /// without running its entry point, and still exposes the
    /// load-assembly-and-get-function-pointer delegate. `app_assembly_path` is the
    /// game's managed entry DLL (e.g. `GameAssembly.dll`); its sibling
    /// `*.deps.json` drives self-contained dependency resolution.
    pub fn init_runtime_self_contained(
        &self,
        app_assembly_path: &Path,
    ) -> Result<LoadAssemblyAndGetFunctionPointerFn, HostfxrError> {
        let app_cstr = HostString::from_path(app_assembly_path);
        let argv: [*const HostChar; 1] = [app_cstr.as_ptr()];
        let mut handle: *mut c_void = std::ptr::null_mut();

        // Safety: app_cstr (and thus the pointer in `argv`) outlives the call.
        // handle is a local out-parameter; the optional `parameters` argument is
        // permitted to be null per the hostfxr spec.
        let rc = unsafe {
            (self.initialize_command_line)(1, argv.as_ptr(), std::ptr::null(), &mut handle)
        };

        self.runtime_delegate_from_init(rc, handle)
    }

    /// Shared tail of both init paths: validate the init result code, fetch the
    /// `load_assembly_and_get_function_pointer` delegate, close the host context,
    /// and hand back the typed function pointer.
    fn runtime_delegate_from_init(
        &self,
        init_rc: c_int,
        handle: *mut c_void,
    ) -> Result<LoadAssemblyAndGetFunctionPointerFn, HostfxrError> {
        // rc < 0 means a real error; rc 0/1/2 are all success codes per the
        // .NET hosting spec (0=Success, 1=HostAlreadyInitialized,
        // 2=DifferentRuntimeProperties).
        if init_rc < 0 || handle.is_null() {
            return Err(HostfxrError::InitFailed(init_rc));
        }

        let mut delegate: *mut c_void = std::ptr::null_mut();

        // Safety: handle is a valid context pointer returned by an initialize call.
        // delegate is a local out-parameter. The delegate type constant is valid
        // per the hostfxr_delegate_type enum in hostfxr.h.
        let rc = unsafe {
            (self.get_runtime_delegate)(
                handle,
                HOSTFXR_DELEGATE_LOAD_ASSEMBLY_AND_GET_FUNCTION_POINTER,
                &mut delegate,
            )
        };

        // Safety: handle was successfully initialised above and must be closed
        // exactly once regardless of whether get_runtime_delegate succeeded.
        unsafe { (self.close)(handle) };

        // Same convention: negative rc is a failure.
        if rc < 0 {
            return Err(HostfxrError::DelegateFailed(rc));
        }

        // SAFETY: the .NET hosting spec documents delegate type 5 as a
        // function with the `LoadAssemblyAndGetFunctionPointerFn` signature.
        // It lives in the initialized runtime, which is never unloaded.
        unsafe { resolve(delegate) }.ok_or(HostfxrError::DelegateFailed(rc))
    }
}

/// Discover the hostfxr library a managed application in `app_dir` hosts
/// through. `app_dir` is the directory holding the application's
/// `*.runtimeconfig.json`.
///
/// Resolution order:
/// 1. A `libhostfxr` bundled in `app_dir` (self-contained publish). A
///    self-contained game ships its own CoreCLR — host, runtime, and framework
///    assemblies — next to its runtime config, and must host through that
///    bundled runtime, never a host-installed one.
/// 2. The exact Acacia-owned hostfxr path recorded beside a framework-dependent
///    runtime config when its managed project was built.
///
/// It never falls back to process or machine-wide SDK discovery. A tooling
/// probe that has a .NET installation but no application resolves through
/// [`discover_hostfxr_in`] with that installation's root.
pub fn discover_hostfxr(app_dir: &Path) -> Result<PathBuf, HostfxrError> {
    let bundled = app_dir.join(hostfxr_lib_name());
    if bundled.is_file() {
        return Ok(bundled);
    }
    let marker = app_dir.join(acacia_scripting_core::DOTNET_HOSTFXR_MARKER_FILE);
    if marker.is_file() {
        return read_hostfxr_marker(&marker);
    }
    Err(HostfxrError::NotFound(
        "no bundled hostfxr or Acacia hostfxr marker was found beside the runtime config"
            .to_owned(),
    ))
}

pub fn discover_hostfxr_in(dotnet_root: &Path) -> Result<PathBuf, HostfxrError> {
    let fxr_dir = dotnet_root.join("host").join("fxr");
    if let Some(hostfxr) = find_latest_hostfxr(&fxr_dir) {
        return Ok(hostfxr);
    }
    Err(HostfxrError::NotFound(format!(
        "no hostfxr was found under dotnet root {}",
        fxr_dir.display()
    )))
}

fn find_latest_hostfxr(fxr_dir: &Path) -> Option<PathBuf> {
    let mut versions = std::fs::read_dir(fxr_dir)
        .ok()?
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().ok().is_some_and(|kind| kind.is_dir()))
        .map(|entry| entry.path())
        .collect::<Vec<_>>();
    versions.sort();
    versions.reverse();
    versions
        .into_iter()
        .map(|directory| directory.join(hostfxr_lib_name()))
        .find(|path| path.is_file())
}

fn read_hostfxr_marker(marker: &Path) -> Result<PathBuf, HostfxrError> {
    let text = std::fs::read_to_string(marker).map_err(|error| {
        HostfxrError::NotFound(format!("read hostfxr marker {}: {error}", marker.display()))
    })?;
    let mut lines = text.lines();
    let value = lines.next().unwrap_or_default().trim();
    if value.is_empty() || lines.next().is_some() {
        return Err(HostfxrError::NotFound(format!(
            "hostfxr marker {} must contain exactly one absolute path",
            marker.display()
        )));
    }
    let recorded = PathBuf::from(value);
    if !recorded.is_absolute()
        || recorded.file_name() != Some(std::ffi::OsStr::new(hostfxr_lib_name()))
    {
        return Err(HostfxrError::NotFound(format!(
            "hostfxr marker {} does not name an absolute {} path",
            marker.display(),
            hostfxr_lib_name()
        )));
    }
    recorded.canonicalize().map_err(|error| {
        HostfxrError::NotFound(format!(
            "hostfxr path {} recorded by {} is unavailable: {error}",
            recorded.display(),
            marker.display()
        ))
    })
}

fn hostfxr_lib_name() -> &'static str {
    #[cfg(target_os = "macos")]
    {
        "libhostfxr.dylib"
    }
    #[cfg(target_os = "linux")]
    {
        "libhostfxr.so"
    }
    #[cfg(target_os = "windows")]
    {
        "hostfxr.dll"
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    {
        "libhostfxr.so"
    }
}
