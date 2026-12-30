use std::path::Path;
use std::sync::Mutex;

use super::declarations::{ManagedEditorDeclarations, parse_declarations};
use super::paths::{EditorPluginPaths, editor_plugin_paths, resolve_dotnet_dir};
use super::producer::{DeclarationLoadRequest, DeclarationProducer, NativeLibraries, default_declaration_producer};
use super::{ManagedEditorLoadError, required_file, shared_managed_editor_host};

pub(super) type LoadStartupDeclarationsFn = StartupStringResultFn;
pub(super) type FreeStartupDeclarationsFn = extern "C" fn();
type StopStartupSessionFn = extern "C" fn() -> i32;
type CommitStartupDeclarationsFn = StartupStringResultFn;
/// A call that writes a pinned UTF-8 result the managed side keeps until the
/// next call of its kind.
pub(super) type StartupResultFn = unsafe extern "C" fn(*mut *mut u8, *mut i32) -> i32;
pub(super) type StartupStringFn = unsafe extern "C" fn(*const u8, i32) -> i32;
/// A call that takes a UTF-8 string and writes a pinned UTF-8 result, as
/// [`StartupResultFn`] does.
pub(super) type StartupStringResultFn = unsafe extern "C" fn(*const u8, i32, *mut *mut u8, *mut i32) -> i32;
pub(super) type StartupShutdownFn = extern "C" fn() -> i32;
/// A call that runs the session's due work and returns how many items ran
/// shifted left by two, with bit 0 set while an update handler is added and
/// bit 1 set when more posted work was ready than one tick runs, or a
/// negative code.
pub(super) type StartupTickFn = extern "C" fn() -> i32;

pub(super) const BOOTSTRAP_TYPE: &str = "Acacia.Editor.EditorPluginBootstrap, Acacia.Editor";
pub(super) static STARTUP_LOAD_GATE: Mutex<()> = Mutex::new(());
static ACTIVE_STATE_LOCATION: Mutex<Option<super::EditorWindowStateLocation>> = Mutex::new(None);

pub(super) fn persist_captured_window_state(
    runtime: &acacia_script_cs::hosting::runtime::CoreClrRuntime,
    editor_dll: &Path,
) {
    let previous_location = ACTIVE_STATE_LOCATION
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .take();
    let captured = read_captured_window_state(runtime, editor_dll);
    if let (Some(location), Some(states)) = (previous_location, captured)
        && let Err(error) = super::window_state::write_managed_window_state(&location, &states)
    {
        tracing::warn!(
            target: "editor extensions",
            "Acacia editor window state could not be saved: {error}"
        );
    }
}

fn read_captured_window_state(
    runtime: &acacia_script_cs::hosting::runtime::CoreClrRuntime,
    assembly: &Path,
) -> Option<Vec<super::window_state::ManagedWindowState>> {
    // SAFETY: `EditorPluginBootstrap.ReadCapturedWindowState` follows the
    // two-phase `(out, cap) -> i32` reader ABI.
    let read: unsafe extern "C" fn(*mut u8, i32) -> i32 =
        match unsafe { runtime.get_function_pointer(assembly, BOOTSTRAP_TYPE, "ReadCapturedWindowState") } {
            Ok(read) => read,
            Err(error) => {
                tracing::warn!(
                    target: "editor extensions",
                    "Acacia editor window state could not be read: {error}"
                );
                return None;
            }
        };
    // SAFETY: `ReadCapturedWindowState` follows the two-phase reader ABI and
    // returns 0 when nothing was captured.
    let bytes = match unsafe { acacia_editor_protocol::callback::read_bytes(|buffer, capacity| read(buffer, capacity)) }
    {
        Ok(bytes) => bytes,
        Err(acacia_editor_protocol::callback::ExchangeError::InvalidSize(0)) => return None,
        Err(error) => {
            tracing::warn!(
                target: "editor extensions",
                "Acacia editor window state could not be read: {error:?}"
            );
            return None;
        }
    };
    match serde_json::from_slice::<Vec<super::window_state::ManagedWindowState>>(&bytes) {
        Ok(states) => Some(states),
        Err(error) => {
            tracing::warn!(
                target: "editor extensions",
                "Acacia editor window state could not be decoded: {error}"
            );
            None
        }
    }
}

/// Load (or reload) the editor's startup declarations through the host's default
/// declaration producer (see [`super::producer`]), which is the CoreCLR one.
pub fn load_startup_declarations(
    extra_plugin_assembly: Option<&Path>,
) -> Result<ManagedEditorDeclarations, ManagedEditorLoadError> {
    default_declaration_producer().startup_declarations(extra_plugin_assembly, None, &[], &|_| Ok(()))
}

/// The CoreCLR producer's body. `extra_plugin_assembly` is loaded as the
/// project assembly, after the configured packages (see
/// [`editor_plugin_paths`]); pass the open project's compiled script assembly
/// to pick up the editor extensions and component editors it declares, and
/// its `engine_packages` to keep the surfaces those packages own.
/// Calling this again after the initial startup load is a supported reload:
/// the CoreCLR host is a process-wide singleton (see
/// `acacia_runtime::shared_coreclr_host_with_hostfxr`), and the managed
/// `EditorPluginBootstrap.LoadStartupDeclarations` entry point prepares a fresh
/// session from the new assemblies' declaration tables without running their
/// code. The shared decoder validates those before commit retires the previous
/// session, so a failed candidate leaves its declarations and callbacks intact.
/// The reload then runs in its fixed order. Stop runs the old code's
/// `[OnCodeDeinitializing]`, window OnDisable and field capture,
/// `[OnCodeUnloading]` and unload; the host persists the captured C# window
/// states through `window_state/store.rs`. `replace_native_plugins` runs next,
/// while no editor code is running, and says which libraries the new code can
/// import. Commit runs the new code's `[OnCodeLoaded]`, field restore,
/// `[OnCodeInitializing]` and window OnEnable, and returns the full document,
/// which is decoded and validated again.
pub(super) fn coreclr_startup_declarations(
    request: DeclarationLoadRequest<'_>,
    validate: &dyn Fn(&ManagedEditorDeclarations) -> Result<(), ManagedEditorLoadError>,
    before_stop: &dyn Fn() -> Result<(), ManagedEditorLoadError>,
    after_stop: &dyn Fn() -> Result<NativeLibraries, ManagedEditorLoadError>,
) -> Result<ManagedEditorDeclarations, ManagedEditorLoadError> {
    let mut paths = editor_plugin_paths(request.extra_plugin_assembly);
    paths.project_identity = request.project_root.map(acacia_paths::project_path_key).or_else(|| {
        request
            .window_state
            .map(|state| state.location.project_identity.clone())
    });
    if let Some(state) = request.window_state {
        paths.saved_windows = Some(state.saved_windows.clone());
    }
    paths.engine_packages = request.engine_packages.to_vec();
    coreclr_declarations(
        &paths,
        request.window_state.map(|state| &state.location),
        validate,
        before_stop,
        after_stop,
    )
}

pub(super) fn coreclr_builtin_declarations_with(
    before_stop: &dyn Fn() -> Result<(), ManagedEditorLoadError>,
    after_stop: &dyn Fn() -> Result<NativeLibraries, ManagedEditorLoadError>,
) -> Result<ManagedEditorDeclarations, ManagedEditorLoadError> {
    coreclr_declarations(
        &EditorPluginPaths::default(),
        None,
        &|_| Ok(()),
        before_stop,
        after_stop,
    )
}

pub(super) fn coreclr_declarations(
    plugin_paths: &EditorPluginPaths,
    window_state: Option<&super::EditorWindowStateLocation>,
    validate: &dyn Fn(&ManagedEditorDeclarations) -> Result<(), ManagedEditorLoadError>,
    before_stop: &dyn Fn() -> Result<(), ManagedEditorLoadError>,
    after_stop: &dyn Fn() -> Result<NativeLibraries, ManagedEditorLoadError>,
) -> Result<ManagedEditorDeclarations, ManagedEditorLoadError> {
    let _load = STARTUP_LOAD_GATE.lock().unwrap_or_else(|error| error.into_inner());
    let dotnet_dir = resolve_dotnet_dir().ok_or(ManagedEditorLoadError::DotnetDirNotFound)?;
    let runtime_config = required_file(dotnet_dir.join("Acacia.Editor.runtimeconfig.json"))?;
    let editor_dll = required_file(dotnet_dir.join("Acacia.Editor.dll"))?;
    let plugin_paths_json = plugin_paths.to_json();

    let host = shared_managed_editor_host(&runtime_config)?;
    super::live_host::bind(host.runtime(), &editor_dll)?;
    let runtime = host.runtime();
    // SAFETY: `EditorPluginBootstrap` declares these `UnmanagedCallersOnly`
    // entries with the signatures of the bindings they fill.
    let load: LoadStartupDeclarationsFn =
        unsafe { runtime.get_function_pointer(&editor_dll, BOOTSTRAP_TYPE, "LoadStartupDeclarations") }?;
    // SAFETY: as above.
    let free: FreeStartupDeclarationsFn =
        unsafe { runtime.get_function_pointer(&editor_dll, BOOTSTRAP_TYPE, "FreeStartupDeclarations") }?;
    // SAFETY: as above.
    let stop: StopStartupSessionFn =
        unsafe { runtime.get_function_pointer(&editor_dll, BOOTSTRAP_TYPE, "StopStartupSession") }?;
    // SAFETY: as above.
    let commit: CommitStartupDeclarationsFn =
        unsafe { runtime.get_function_pointer(&editor_dll, BOOTSTRAP_TYPE, "CommitStartupDeclarations") }?;

    let mut result_ptr: *mut u8 = std::ptr::null_mut();
    let mut result_len: i32 = 0;
    let bytes = plugin_paths_json.as_bytes();
    let bytes_len = i32::try_from(bytes.len()).map_err(|_| ManagedEditorLoadError::InvalidBuffer)?;
    // SAFETY: `bytes` is live for `bytes_len` bytes and both out-parameters
    // point to live locals.
    let rc = unsafe { load(bytes.as_ptr(), bytes_len, &mut result_ptr, &mut result_len) };
    if rc != 0 {
        let detail = read_error(host.runtime(), &editor_dll);
        free();
        return Err(ManagedEditorLoadError::BootstrapFailed { code: rc, detail });
    }

    let declarations = (|| {
        // The candidate holds only what the new assemblies' tables declare:
        // none of their code has run, and the running session is untouched.
        // SAFETY: the load succeeded, and its buffer stays pinned until the
        // commit or free below.
        let candidate = parse_declarations(unsafe { result_json(result_ptr, result_len) }?)?;
        validate(&candidate)?;
        before_stop()?;
        let code = stop();
        persist_captured_window_state(runtime, &editor_dll);
        if code != 0 {
            return Err(ManagedEditorLoadError::BootstrapFailed {
                code,
                detail: read_error(host.runtime(), &editor_dll),
            });
        }
        // The old code is gone and the new code has not started, so a plugin
        // never sees editor code that outlives it or that came before it.
        let libraries =
            serde_json::to_vec(&after_stop()?).map_err(|error| ManagedEditorLoadError::Project(error.to_string()))?;
        let libraries_len = i32::try_from(libraries.len()).map_err(|_| ManagedEditorLoadError::InvalidBuffer)?;
        let mut committed_ptr: *mut u8 = std::ptr::null_mut();
        let mut committed_len: i32 = 0;
        // SAFETY: `libraries` is live for `libraries_len` bytes and both
        // out-parameters point to live locals.
        let code = unsafe {
            commit(
                libraries.as_ptr(),
                libraries_len,
                &mut committed_ptr,
                &mut committed_len,
            )
        };
        if code != 0 {
            return Err(ManagedEditorLoadError::BootstrapFailed {
                code,
                detail: read_error(host.runtime(), &editor_dll),
            });
        }
        *ACTIVE_STATE_LOCATION.lock().unwrap_or_else(|error| error.into_inner()) = window_state.cloned();
        // The committed document adds what the new session's hooks
        // registered. The new session is already running, so a conflict here
        // is reported but cannot bring the old one back.
        // SAFETY: the commit succeeded, and its buffer stays pinned until the
        // free below.
        let declarations = parse_declarations(unsafe { result_json(committed_ptr, committed_len) }?)?;
        validate(&declarations)?;
        Ok(declarations)
    })();
    free();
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
    // SAFETY: the caller guarantees `ptr` is a pinned buffer of `len` bytes,
    // and both were checked for null and sign above.
    Ok(std::str::from_utf8(unsafe { std::slice::from_raw_parts(ptr, len) })?)
}

pub(super) fn read_error(runtime: &acacia_script_cs::hosting::runtime::CoreClrRuntime, assembly: &Path) -> String {
    // SAFETY: `EditorPluginBootstrap.ReadStartupError` takes a byte buffer and
    // its capacity and returns the error's size.
    let read: unsafe extern "C" fn(*mut u8, i32) -> i32 =
        match unsafe { runtime.get_function_pointer(assembly, BOOTSTRAP_TYPE, "ReadStartupError") } {
            Ok(read) => read,
            Err(error) => return format!("Could not read managed error: {error}"),
        };
    // SAFETY: `ReadStartupError` follows the two-phase reader ABI.
    match unsafe { acacia_editor_protocol::callback::read_bytes(|buffer, capacity| read(buffer, capacity)) } {
        Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
        Err(acacia_editor_protocol::callback::ExchangeError::ChangedDuringCopy(_)) => {
            "Managed error changed during transfer".into()
        }
        Err(_) => "No valid managed error buffer was provided".into(),
    }
}
