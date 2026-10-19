use std::ffi::c_void;
use std::path::Path;
use std::sync::Mutex;

use super::declarations::{parse_declarations, ManagedEditorDeclarations};
use super::paths::{editor_plugin_paths, resolve_dotnet_dir, EditorPluginPaths};
use super::producer::{default_declaration_producer, DeclarationProducer};
use super::{required_file, shared_managed_editor_host, ManagedEditorLoadError};

pub(super) type LoadStartupDeclarationsFn =
    unsafe extern "C" fn(*const u8, i32, *mut *mut u8, *mut i32) -> i32;
pub(super) type FreeStartupDeclarationsFn = unsafe extern "C" fn();
type CommitStartupDeclarationsFn = unsafe extern "C" fn() -> i32;
pub(super) type StartupStringFn = unsafe extern "C" fn(*const u8, i32) -> i32;
pub(super) type StartupShutdownFn = unsafe extern "C" fn();

pub(super) const BOOTSTRAP_TYPE: &str = "Acacia.Editor.EditorPluginBootstrap, Acacia.Editor";
pub(super) static STARTUP_LOAD_GATE: Mutex<()> = Mutex::new(());

/// Load (or reload) the editor's startup declarations through the host's default
/// declaration producer (see [`super::producer`]), which is the CoreCLR one.
pub fn load_startup_declarations(
    extra_plugin_assembly: Option<&Path>,
) -> Result<ManagedEditorDeclarations, ManagedEditorLoadError> {
    default_declaration_producer().startup_declarations(extra_plugin_assembly, &|_| Ok(()))
}

/// The CoreCLR producer's body. `extra_plugin_assembly` is loaded as the
/// project assembly, after the configured packages (see
/// [`editor_plugin_paths`]); pass the open project's compiled script assembly
/// to pick up the `EditorPlugin` subclasses and component editors it defines.
/// Calling this again after the initial startup load is a supported reload:
/// the CoreCLR host is a process-wide singleton (see
/// `acacia_runtime::shared_coreclr_host_with_hostfxr`), and the managed
/// `EditorPluginBootstrap.LoadStartupDeclarations` entry point prepares a
/// fresh session. The shared decoder validates it before commit retires the
/// previous session, so a failed candidate leaves its declarations and
/// callbacks intact.
pub(super) fn coreclr_startup_declarations(
    extra_plugin_assembly: Option<&Path>,
    validate: &dyn Fn(&ManagedEditorDeclarations) -> Result<(), ManagedEditorLoadError>,
) -> Result<ManagedEditorDeclarations, ManagedEditorLoadError> {
    coreclr_declarations(&editor_plugin_paths(extra_plugin_assembly), validate)
}

pub(super) fn coreclr_builtin_declarations(
) -> Result<ManagedEditorDeclarations, ManagedEditorLoadError> {
    coreclr_declarations(&EditorPluginPaths::default(), &|_| Ok(()))
}

fn coreclr_declarations(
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
        if result_ptr.is_null() || result_len < 0 {
            return Err(ManagedEditorLoadError::InvalidBuffer);
        }
        let result_len =
            usize::try_from(result_len).map_err(|_| ManagedEditorLoadError::InvalidBuffer)?;
        let json = unsafe {
            let slice = std::slice::from_raw_parts(result_ptr, result_len);
            std::str::from_utf8(slice)?
        };
        let declarations = parse_declarations(json)?;
        validate(&declarations)?;
        let code = unsafe { commit() };
        if code != 0 {
            return Err(ManagedEditorLoadError::BootstrapFailed {
                code,
                detail: "managed editor declaration commit failed".to_owned(),
            });
        }
        Ok(declarations)
    })();
    unsafe { free() };
    declarations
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
