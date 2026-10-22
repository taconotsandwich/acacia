use std::ffi::c_void;
use std::path::Path;
use std::sync::Mutex;

use super::declarations::{parse_declarations, ManagedEditorDeclarations};
use super::paths::{editor_plugin_paths, resolve_dotnet_dir, EditorPluginPaths};
use super::producer::{default_declaration_producer, DeclarationProducer};
use super::{required_file, shared_managed_editor_host, ManagedEditorLoadError};

pub(super) type LoadStartupDeclarationsFn = StartupStringResultFn;
pub(super) type FreeStartupDeclarationsFn = unsafe extern "C" fn();
type CommitStartupDeclarationsFn = StartupResultFn;
/// A call that writes a pinned UTF-8 result the managed side keeps until the
/// next call of its kind.
pub(super) type StartupResultFn = unsafe extern "C" fn(*mut *mut u8, *mut i32) -> i32;
pub(super) type StartupStringFn = unsafe extern "C" fn(*const u8, i32) -> i32;
/// A call that takes a UTF-8 string and writes a pinned UTF-8 result, as
/// [`StartupResultFn`] does.
pub(super) type StartupStringResultFn =
    unsafe extern "C" fn(*const u8, i32, *mut *mut u8, *mut i32) -> i32;
pub(super) type StartupShutdownFn = unsafe extern "C" fn();

pub(super) const BOOTSTRAP_TYPE: &str = "Acacia.Editor.EditorPluginBootstrap, Acacia.Editor";
pub(super) static STARTUP_LOAD_GATE: Mutex<()> = Mutex::new(());

/// Load (or reload) the editor's startup declarations through the host's default
/// declaration producer (see [`super::producer`]), which is the CoreCLR one.
pub fn load_startup_declarations(
    extra_plugin_assembly: Option<&Path>,
) -> Result<ManagedEditorDeclarations, ManagedEditorLoadError> {
    default_declaration_producer().startup_declarations(extra_plugin_assembly, None, &|_| Ok(()))
}

/// The CoreCLR producer's body. `extra_plugin_assembly` is loaded as the
/// project assembly, after the configured packages (see
/// [`editor_plugin_paths`]); pass the open project's compiled script assembly
/// to pick up the editor extensions and component editors it declares.
/// Calling this again after the initial startup load is a supported reload:
/// the CoreCLR host is a process-wide singleton (see
/// `acacia_runtime::shared_coreclr_host_with_hostfxr`), and the managed
/// `EditorPluginBootstrap.LoadStartupDeclarations` entry point prepares a fresh
/// session from the new assemblies' declaration tables without running their
/// code. The shared decoder validates those before commit retires the previous
/// session, so a failed candidate leaves its declarations and callbacks intact.
/// Commit then runs the reload in its fixed order (the old code's
/// `[OnCodeDeinitializing]`, window OnDisable and field capture,
/// `[OnCodeUnloading]` and unload; the new code's `[OnCodeLoaded]`, field
/// restore, `[OnCodeInitializing]` and window OnEnable) and returns the full
/// document, which is decoded and validated again.
pub(super) fn coreclr_startup_declarations(
    extra_plugin_assembly: Option<&Path>,
    window_state: Option<&super::EditorWindowStateLocation>,
    validate: &dyn Fn(&ManagedEditorDeclarations) -> Result<(), ManagedEditorLoadError>,
) -> Result<ManagedEditorDeclarations, ManagedEditorLoadError> {
    let mut paths = editor_plugin_paths(extra_plugin_assembly);
    paths.state = window_state.cloned();
    coreclr_declarations(&paths, validate)
}

pub(super) fn coreclr_builtin_declarations(
) -> Result<ManagedEditorDeclarations, ManagedEditorLoadError> {
    coreclr_declarations(&EditorPluginPaths::default(), &|_| Ok(()))
}

pub(super) fn coreclr_declarations(
    plugin_paths: &EditorPluginPaths,
    validate: &dyn Fn(&ManagedEditorDeclarations) -> Result<(), ManagedEditorLoadError>,
) -> Result<ManagedEditorDeclarations, ManagedEditorLoadError> {
    let _load = STARTUP_LOAD_GATE
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let dotnet_dir = resolve_dotnet_dir().ok_or(ManagedEditorLoadError::DotnetDirNotFound)?;
    let runtime_config = required_file(dotnet_dir.join("Acacia.Editor.runtimeconfig.json"))?;
    let editor_dll = required_file(dotnet_dir.join("Acacia.Editor.dll"))?;
    let plugin_paths_json = plugin_paths.to_json();

    let host = shared_managed_editor_host(&runtime_config)?;
    super::live_host::bind(host.runtime(), &editor_dll)?;
    let load = resolve_callback::<LoadStartupDeclarationsFn>(
        host.runtime(),
        &editor_dll,
        "LoadStartupDeclarations",
    )?;
    let free = resolve_callback::<FreeStartupDeclarationsFn>(
        host.runtime(),
        &editor_dll,
        "FreeStartupDeclarations",
    )?;
    let commit = resolve_callback::<CommitStartupDeclarationsFn>(
        host.runtime(),
        &editor_dll,
        "CommitStartupDeclarations",
    )?;

    let mut result_ptr: *mut u8 = std::ptr::null_mut();
    let mut result_len: i32 = 0;
    let bytes = plugin_paths_json.as_bytes();
    let bytes_len =
        i32::try_from(bytes.len()).map_err(|_| ManagedEditorLoadError::InvalidBuffer)?;
    let rc = unsafe { load(bytes.as_ptr(), bytes_len, &mut result_ptr, &mut result_len) };
    if rc != 0 {
        let detail = read_error(host.runtime(), &editor_dll);
        unsafe { free() };
        return Err(ManagedEditorLoadError::BootstrapFailed { code: rc, detail });
    }

    let declarations = (|| {
        // The candidate holds only what the new assemblies' tables declare:
        // none of their code has run, and the running session is untouched.
        let candidate = parse_declarations(unsafe { result_json(result_ptr, result_len) }?)?;
        validate(&candidate)?;
        let mut committed_ptr: *mut u8 = std::ptr::null_mut();
        let mut committed_len: i32 = 0;
        let code = unsafe { commit(&mut committed_ptr, &mut committed_len) };
        if code != 0 {
            return Err(ManagedEditorLoadError::BootstrapFailed {
                code,
                detail: read_error(host.runtime(), &editor_dll),
            });
        }
        // The committed document adds what the new session's hooks
        // registered. The new session is already running, so a conflict here
        // is reported but cannot bring the old one back.
        let declarations =
            parse_declarations(unsafe { result_json(committed_ptr, committed_len) }?)?;
        validate(&declarations)?;
        Ok(declarations)
    })();
    unsafe { free() };
    declarations
}

/// The UTF-8 document a bootstrap call returned.
///
/// # Safety
///
/// `ptr` and `len` must come from a successful bootstrap call whose buffer the
/// managed side keeps pinned until the next load, commit or free.
unsafe fn result_json<'a>(ptr: *const u8, len: i32) -> Result<&'a str, ManagedEditorLoadError> {
    if ptr.is_null() || len < 0 {
        return Err(ManagedEditorLoadError::InvalidBuffer);
    }
    let len = usize::try_from(len).map_err(|_| ManagedEditorLoadError::InvalidBuffer)?;
    Ok(std::str::from_utf8(unsafe {
        std::slice::from_raw_parts(ptr, len)
    })?)
}

pub(super) fn resolve_callback<T>(
    runtime: &acacia_script_cs::hosting::runtime::CoreClrRuntime,
    editor_dll: &Path,
    method: &str,
) -> Result<T, acacia_script_cs::hosting::runtime::ScriptingError> {
    assert!(
        std::mem::size_of::<T>() == std::mem::size_of::<*mut c_void>(),
        "managed editor callback type size must match pointer size"
    );
    let ptr = runtime.get_function_pointer(editor_dll, BOOTSTRAP_TYPE, method)?;
    Ok(unsafe { std::mem::transmute_copy::<*mut c_void, T>(&ptr) })
}

pub(super) fn read_error(
    runtime: &acacia_script_cs::hosting::runtime::CoreClrRuntime,
    assembly: &Path,
) -> String {
    let read = match resolve_callback::<unsafe extern "C" fn(*mut u8, i32) -> i32>(
        runtime,
        assembly,
        "ReadStartupError",
    ) {
        Ok(read) => read,
        Err(error) => return format!("Could not read managed error: {error}"),
    };
    let size = unsafe { read(std::ptr::null_mut(), 0) };
    if !(1..=16 * 1024 * 1024).contains(&size) {
        return "No valid managed error buffer was provided".into();
    }
    let mut bytes = vec![0; size as usize];
    if unsafe { read(bytes.as_mut_ptr(), size) } != size {
        return "Managed error changed during transfer".into();
    }
    String::from_utf8_lossy(&bytes).into_owned()
}
