#![allow(dead_code, unused_imports)]

use acacia_core::engine::EntityBits;
use std::path::{Path, PathBuf};

#[path = "managed_editor/bootstrap.rs"]
mod bootstrap;
mod component_editor_hooks;
mod component_editors;
mod custom_operations;
#[path = "managed_editor/declarations.rs"]
mod declarations;
mod gizmos;
pub use component_editors::ManagedComponentEditors;
pub(crate) use component_editors::show_component_editor_sections;
pub(crate) use component_editors::{section_guis, section_request_json};
pub use custom_operations::ManagedCustomOperations;
#[cfg(any(test, feature = "test-support"))]
pub mod fixture;
mod invocations;
mod snapshots;
mod window_state;
pub(crate) use snapshots::{ManagedWindowSnapshot, declaration_revision, managed_declarations, window_snapshot};
pub(crate) use window_state::WindowStateRead;
pub use window_state::{EditorWindowStateLocation, ManagedWindowStateInput};
pub(crate) use window_state::{read_project_window_state, read_rust_window_state, write_rust_window_state};
mod tools;
pub use gizmos::EditorGizmoDrawing;
pub use snapshots::{
    ManagedWindowContent, SettingsPageState, ViewportOverlayState, WindowClosePrompt, open_windows, settings_page,
    viewport_overlays,
};
pub use tools::{activate_tool, draw_tool, tool_available, tool_handle, tool_key, tool_pointer};
pub(crate) mod live_host;
mod node_creation;
#[path = "managed_editor/paths.rs"]
mod paths;
#[path = "managed_editor/producer.rs"]
mod producer;
mod project;
pub use invocations::{ExtensionInvocations, ExtensionLookupError, ExtensionProvider, LoadedEditorDeclarations};
pub use node_creation::create_node_from_declaration;
pub mod rust_editor;
pub use rust_editor::{RustEditor, RustEditorCallError};

pub use acacia_script_cs::hosting::bridge::enable_modifiable_assemblies;
pub use bootstrap::load_startup_declarations;
pub use declarations::{
    AssetActionDeclaration, AssetPreviewProviderDeclaration, CommandDeclaration, ComponentEditorDeclaration,
    ComponentTypeDeclaration, EditorOverlayDeclaration, EditorSettingsPageDeclaration, EditorToolDeclaration,
    EditorWindowDeclaration, FieldDrawerDeclaration, GraphLiveAdapterDeclaration, GraphNodePreviewProviderDeclaration,
    GraphSchemaDeclaration, ManagedEditorDeclarations, ManagedTypeDeclaration, MenuItemDeclaration,
    NodeCreationDeclaration, ShortcutChord, ShortcutDeclaration,
};

pub use producer::{
    CoreClrDeclarationProducer, DeclarationLoadRequest, DeclarationProducer, NativeLibraries,
    default_declaration_producer,
};
pub(crate) use project::load_builtin_editor_declarations_with;
pub use project::{
    LinkedDeclarations, ReloadHooks, apply_declared_tools, apply_startup_component_editors,
    apply_startup_settings_pages, load_builtin_editor_declarations, load_project_editor_declarations,
    load_project_startup_declarations,
};

use bootstrap::{
    BOOTSTRAP_TYPE, StartupResultFn, StartupShutdownFn, StartupStringFn, StartupStringResultFn, StartupTickFn,
};
use paths::resolve_dotnet_dir;

static MANAGED_EDITOR_DOTNET: std::sync::OnceLock<acacia_scripting_build::DotnetSdk> = std::sync::OnceLock::new();

fn managed_editor_dotnet()
-> Result<&'static acacia_scripting_build::DotnetSdk, acacia_script_cs::hosting::runtime::ScriptingError> {
    if let Some(dotnet) = MANAGED_EDITOR_DOTNET.get() {
        return Ok(dotnet);
    }
    let dotnet = acacia_scripting_build::ensure_pinned_dotnet_sdk(&Default::default()).map_err(|error| {
        acacia_script_cs::hosting::runtime::ScriptingError::ManagedLoadFailed(format!(
            "prepare pinned .NET SDK for managed editor: {error}"
        ))
    })?;
    let _ = MANAGED_EDITOR_DOTNET.set(dotnet);
    Ok(MANAGED_EDITOR_DOTNET
        .get()
        .expect("successful managed editor SDK provisioning must be cached"))
}

fn shared_managed_editor_host(
    runtime_config: &Path,
) -> Result<&'static acacia_script_cs::hosting::bridge::CoreClrHost, acacia_script_cs::hosting::runtime::ScriptingError>
{
    let dotnet = managed_editor_dotnet()?;
    let hostfxr = dotnet.hostfxr_path().map_err(|error| {
        acacia_script_cs::hosting::runtime::ScriptingError::ManagedLoadFailed(format!(
            "resolve pinned hostfxr for managed editor: {error}"
        ))
    })?;
    acacia_runtime::shared_coreclr_host_with_hostfxr(
        runtime_config,
        &hostfxr,
        acacia_script_cs::hosting::abi::ManagedHostKind::Editor,
    )
}

#[derive(Debug, thiserror::Error)]
pub enum ManagedEditorLoadError {
    #[error("managed editor dotnet directory was not found; set ACACIA_EDITOR_DOTNET_DIR or build the editor bundle")]
    DotnetDirNotFound,
    #[error("managed editor file was not found: {0}")]
    MissingFile(String),
    #[error("managed editor bootstrap returned code {code}: {detail}")]
    BootstrapFailed { code: i32, detail: String },
    #[error("managed editor bootstrap returned an invalid buffer")]
    InvalidBuffer,
    #[error("managed editor bootstrap returned non-UTF8 JSON: {0}")]
    Utf8(#[from] std::str::Utf8Error),
    #[error(transparent)]
    Declaration(#[from] acacia_script_manifest::editor::DeclarationError),
    #[error(transparent)]
    LinkedEditor(#[from] acacia_editor_rs::LinkedEditorError),
    #[error(transparent)]
    RustEditorCall(#[from] RustEditorCallError),
    #[error("project editor declarations could not be loaded: {0}")]
    Project(String),
    #[error(transparent)]
    Scripting(#[from] acacia_script_cs::hosting::runtime::ScriptingError),
}

#[derive(Debug, thiserror::Error)]
pub enum ManagedEditorInvokeError {
    #[error("managed editor dotnet directory was not found; set ACACIA_EDITOR_DOTNET_DIR or build the editor bundle")]
    DotnetDirNotFound,
    #[error("managed editor file was not found: {0}")]
    MissingFile(String),
    #[error("managed editor invocation value was too large")]
    InvalidInput,
    #[error("managed editor bootstrap returned code {code}: {detail}")]
    BootstrapFailed { code: i32, detail: String },
    #[error("managed editor returned an invalid result: {0}")]
    InvalidResult(String),
    #[error(transparent)]
    Scripting(#[from] acacia_script_cs::hosting::runtime::ScriptingError),
}

pub fn execute_command(command_id: &str) -> Result<(), ManagedEditorInvokeError> {
    invoke_startup_string("ExecuteStartupCommand", command_id)
}

pub(crate) fn execute_asset_action(
    action_id: &str,
    asset_id: &str,
    path: &str,
) -> Result<(), ManagedEditorInvokeError> {
    use acacia_editor_protocol::{EditorHostRequest, EditorHostResponse, EditorHostValue, routes::api};
    use std::collections::BTreeMap;

    let context = BTreeMap::from([
        ("actionId".to_string(), EditorHostValue::String(action_id.to_string())),
        ("asset".to_string(), EditorHostValue::String(asset_id.to_string())),
        ("path".to_string(), EditorHostValue::String(path.to_string())),
        ("arguments".to_string(), EditorHostValue::Object(BTreeMap::new())),
    ]);
    let request = EditorHostRequest::new(api::EDITOR_WINDOW_ASSET_ACTION_REGISTRY_EXECUTE)
        .with_argument("context", EditorHostValue::Object(context));
    let encoded =
        acacia_editor_protocol::encode_request(&request).map_err(|_| ManagedEditorInvokeError::InvalidInput)?;
    let response: EditorHostResponse = invoke_startup_json("DispatchStartupRoute", &encoded)?;
    match response.error {
        None => Ok(()),
        Some(error) => Err(ManagedEditorInvokeError::BootstrapFailed {
            code: -1,
            detail: error.message,
        }),
    }
}

pub fn open_window(window_id: &str) -> Result<(), ManagedEditorInvokeError> {
    invoke_startup_string("OpenStartupWindow", window_id)
}

pub fn close_window(window_id: &str) -> Result<(), ManagedEditorInvokeError> {
    invoke_startup_string("CloseStartupWindow", window_id)
}

pub(crate) fn retire_window(window_id: &str) -> Result<(), ManagedEditorInvokeError> {
    invoke_startup_string("RetireStartupWindow", window_id)
}

pub(crate) fn complete_window_close(
    prompt: &WindowClosePrompt,
    decision: crate::document_workflow::SaveDecision,
) -> Result<(), ManagedEditorInvokeError> {
    use crate::document_workflow::SaveDecision;
    let decision = match decision {
        SaveDecision::Save => "save",
        SaveDecision::Discard => "discard",
        SaveDecision::Cancel => "cancel",
    };
    let json = serde_json::json!({ "id": prompt.id, "instance": prompt.instance, "request": prompt.request, "decision": decision }).to_string();
    invoke_startup_string("CompleteStartupWindowClose", &json)
}

pub(crate) fn window_asset_opened(window_id: &str, asset: &str, path: &str) -> Result<(), ManagedEditorInvokeError> {
    let json = serde_json::json!({ "id": window_id, "asset": asset, "path": path }).to_string();
    invoke_startup_string("OpenStartupWindowAsset", &json)
}

pub(crate) fn set_window_visibility(ids: &[String]) -> Result<(), ManagedEditorInvokeError> {
    let json = serde_json::to_string(ids).map_err(|_| ManagedEditorInvokeError::InvalidInput)?;
    invoke_startup_string("SetStartupWindowVisibility", &json)
}

pub(crate) fn update_windows(now_millis: f64) -> Result<bool, ManagedEditorInvokeError> {
    let json = serde_json::to_string(&now_millis).map_err(|_| ManagedEditorInvokeError::InvalidInput)?;
    match invoke_startup_code("UpdateStartupWindows", &json)? {
        0 => Ok(false),
        1 => Ok(true),
        code => Err(ManagedEditorInvokeError::BootstrapFailed {
            code,
            detail: "Unexpected window update result.".into(),
        }),
    }
}

pub(crate) fn focus_window(previous: Option<&str>, current: Option<&str>) -> Result<(), ManagedEditorInvokeError> {
    invoke_startup_string(
        "FocusStartupWindow",
        &serde_json::json!({ "previous": previous, "current": current }).to_string(),
    )
}

fn wire_events_json(canvas: acacia_core::Entity) -> Vec<serde_json::Value> {
    use base64::Engine as _;
    let Some(proxy) = crate::presentation::bound() else {
        return Vec::new();
    };
    proxy
        .take_events(canvas)
        .into_iter()
        .map(|event| {
            serde_json::json!({
                "frame": event.frame,
                "sequence": event.sequence,
                "wire": base64::engine::general_purpose::STANDARD.encode(&event.wire),
            })
        })
        .collect()
}

fn document_instance_u64(canvas: acacia_core::Entity) -> u64 {
    crate::presentation::bound()
        .and_then(|proxy| proxy.document_instance(canvas))
        .map_or(0, |id| id.value())
}

pub(crate) fn present_windows(
    canvases: &std::collections::BTreeMap<String, acacia_core::Entity>,
) -> Result<(), ManagedEditorInvokeError> {
    let mut events = serde_json::Map::new();
    let mut instances = serde_json::Map::new();
    for canvas in canvases.values() {
        let key = entity_to_u64(*canvas).to_string();
        if !events.contains_key(&key) {
            events.insert(key.clone(), serde_json::Value::Array(wire_events_json(*canvas)));
            instances.insert(key, serde_json::Value::from(document_instance_u64(*canvas)));
        }
    }
    let json = serde_json::json!({ "canvases": canvases, "events": events, "instances": instances }).to_string();
    invoke_startup_string("PresentStartupWindows", &json)
}

/// Bind each overlay's panel content to the canvas the shell mounted for it,
/// by viewport and overlay id, and run its handlers for that canvas's events.
pub(crate) fn present_overlays(
    canvases: &std::collections::BTreeMap<String, std::collections::BTreeMap<String, acacia_core::Entity>>,
) -> Result<(), ManagedEditorInvokeError> {
    let mut events = serde_json::Map::new();
    let mut instances = serde_json::Map::new();
    for viewport in canvases.values() {
        for canvas in viewport.values() {
            let key = entity_to_u64(*canvas).to_string();
            if !events.contains_key(&key) {
                events.insert(key.clone(), serde_json::Value::Array(wire_events_json(*canvas)));
                instances.insert(key, serde_json::Value::from(document_instance_u64(*canvas)));
            }
        }
    }
    let json = serde_json::json!({ "canvases": canvases, "events": events, "instances": instances }).to_string();
    invoke_startup_string("PresentStartupOverlays", &json)
}

fn entity_to_u64(entity: acacia_core::Entity) -> u64 {
    (u64::from(entity.generation()) << 32) | u64::from(entity.index())
}

/// Create the declared overlays of viewport `viewport_id` in the managed session.
pub fn open_viewport(viewport_id: &str) -> Result<(), ManagedEditorInvokeError> {
    invoke_startup_string("OpenStartupViewport", viewport_id)
}

/// Destroy the overlays viewport `viewport_id` holds in the managed session.
pub fn close_viewport(viewport_id: &str) -> Result<(), ManagedEditorInvokeError> {
    invoke_startup_string("CloseStartupViewport", viewport_id)
}

/// Show the settings page declared under `path` in the managed session, or
/// none; the page shown before is deactivated first.
pub fn show_settings_page(path: Option<&str>) -> Result<(), ManagedEditorInvokeError> {
    invoke_startup_string("ShowStartupSettingsPage", path.unwrap_or_default())
}

/// Bind the shown settings page's GUI to the canvas the shell mounted for
/// showing `instance`, and run its handlers for that canvas's events.
pub(crate) fn present_settings_page(
    instance: u64,
    canvas: acacia_core::Entity,
) -> Result<(), ManagedEditorInvokeError> {
    let events = wire_events_json(canvas);
    let document_instance = document_instance_u64(canvas);
    let json = serde_json::json!({
        "instance": instance,
        "canvas": canvas,
        "events": events,
        "documentInstance": document_instance,
    })
    .to_string();
    invoke_startup_string("PresentStartupSettingsPage", &json)
}

/// Run one kind of play-mode hook, by its declaration name (`exitingEditMode`,
/// `exitingPlayMode` or `enteringEditMode`), in the loaded editor code.
pub fn run_play_mode_hooks(hook: &str) -> Result<(), ManagedEditorInvokeError> {
    invoke_startup_string("RunStartupHooks", hook)
}

/// Run the loaded editor code's `EditorEvents` handlers for one event.
pub fn raise_editor_event(event_json: &str) -> Result<(), ManagedEditorInvokeError> {
    invoke_startup_string("RaiseStartupEvent", event_json)
}

/// Run the loaded editor code's menu validators and return the commands they
/// disable.
pub fn disabled_commands() -> Result<Vec<String>, ManagedEditorInvokeError> {
    let (host, editor_dll) = bound_editor_host()?;
    // SAFETY: `EditorPluginBootstrap.ReadStartupDisabledCommands` writes a
    // pinned UTF-8 result, the `StartupResultFn` signature.
    let read: StartupResultFn = unsafe {
        host.runtime()
            .get_function_pointer(&editor_dll, BOOTSTRAP_TYPE, "ReadStartupDisabledCommands")
    }?;
    let mut ptr: *mut u8 = std::ptr::null_mut();
    let mut len: i32 = 0;
    // SAFETY: both out-parameters point to live locals.
    let rc = unsafe { read(&mut ptr, &mut len) };
    startup_json(rc, ptr, len, host, &editor_dll)
}

/// Run one stage of the loaded editor code's build processors, as the
/// JSON `BuildStage` writes, and return the ones that threw.
pub fn run_build_processors(stage_json: &str) -> Result<Vec<String>, ManagedEditorInvokeError> {
    invoke_startup_json("RunStartupBuildProcessors", stage_json)
}

/// Run the loaded editor code's asset postprocessors with the changes of
/// one import, as `asset_changes_json` writes them, and return the ones
/// that threw.
pub fn run_asset_postprocessors(changes_json: &str) -> Result<Vec<String>, ManagedEditorInvokeError> {
    invoke_startup_json("RunStartupAssetPostprocessors", changes_json)
}

/// Run one asset preview operation on the provider it names. The reply is the
/// provider's answer, or an `error` field with why it has none.
pub fn call_asset_preview(call_json: &str) -> Result<serde_json::Value, ManagedEditorInvokeError> {
    invoke_startup_json("RunStartupAssetPreview", call_json)
}

/// Run one graph schema, live-adapter, or node-preview operation in the active
/// managed editor startup session.
pub fn call_graph(
    operation: &str,
    arguments: serde_json::Value,
) -> Result<serde_json::Value, ManagedEditorInvokeError> {
    let call_json = serde_json::json!({
        "operation": operation,
        "arguments": arguments,
    })
    .to_string();
    let envelope: serde_json::Value = invoke_startup_json("RunStartupGraph", &call_json)?;
    if let Some(error) = envelope.get("error").and_then(serde_json::Value::as_str) {
        return Err(ManagedEditorInvokeError::InvalidResult(error.to_owned()));
    }
    envelope
        .get("ok")
        .cloned()
        .ok_or_else(|| ManagedEditorInvokeError::InvalidResult("missing 'ok' in graph reply".into()))
}

/// Call a startup entry that takes one string and returns JSON.
pub(crate) fn invoke_startup_json<T: serde::de::DeserializeOwned>(
    entry: &str,
    input: &str,
) -> Result<T, ManagedEditorInvokeError> {
    let bytes = input.as_bytes();
    let bytes_len = i32::try_from(bytes.len()).map_err(|_| ManagedEditorInvokeError::InvalidInput)?;
    let (host, editor_dll) = bound_editor_host()?;
    // SAFETY: every `entry` passed here is an `EditorPluginBootstrap` method
    // that takes a UTF-8 string and writes a pinned UTF-8 result.
    let run: StartupStringResultFn =
        unsafe { host.runtime().get_function_pointer(&editor_dll, BOOTSTRAP_TYPE, entry) }?;
    let mut ptr: *mut u8 = std::ptr::null_mut();
    let mut len: i32 = 0;
    // SAFETY: `bytes` is live for `bytes_len` bytes and both out-parameters
    // point to live locals.
    let rc = unsafe { run(bytes.as_ptr(), bytes_len, &mut ptr, &mut len) };
    startup_json(rc, ptr, len, host, &editor_dll)
}

/// The JSON a startup call returned in its pinned buffer, or the error it
/// reported.
fn startup_json<T: serde::de::DeserializeOwned>(
    rc: i32,
    ptr: *mut u8,
    len: i32,
    host: &acacia_script_cs::hosting::bridge::CoreClrHost,
    editor_dll: &Path,
) -> Result<T, ManagedEditorInvokeError> {
    if rc != 0 {
        return Err(ManagedEditorInvokeError::BootstrapFailed {
            code: rc,
            detail: bootstrap::read_error(host.runtime(), editor_dll),
        });
    }
    let len = usize::try_from(len)
        .ok()
        .filter(|_| !ptr.is_null())
        .ok_or_else(|| ManagedEditorInvokeError::InvalidResult("no buffer".into()))?;
    // SAFETY: the call succeeded and `ptr` is not null; the managed side
    // keeps its `len`-byte buffer pinned until its next call.
    let bytes = unsafe { std::slice::from_raw_parts(ptr, len) };
    serde_json::from_slice(bytes).map_err(|error| ManagedEditorInvokeError::InvalidResult(error.to_string()))
}

pub fn shutdown_startup_session() -> Result<(), ManagedEditorInvokeError> {
    let _load = bootstrap::STARTUP_LOAD_GATE
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let binding = EditorBinding::bind()?;
    // SAFETY: `EditorPluginBootstrap.ShutdownStartupSession` takes no
    // arguments and returns a status code.
    let shutdown: StartupShutdownFn = unsafe { binding.fn_ptr("ShutdownStartupSession") }?;
    let result = retired(shutdown(), || binding.read_error());
    bootstrap::persist_captured_window_state(binding.host.runtime(), &binding.assembly);
    result
}

/// What a `ShutdownStartupSession` status means. A failure carries the
/// managed error that `read_error` reads.
fn retired(code: i32, read_error: impl FnOnce() -> String) -> Result<(), ManagedEditorInvokeError> {
    match code {
        0 => Ok(()),
        code => Err(ManagedEditorInvokeError::BootstrapFailed {
            code,
            detail: read_error(),
        }),
    }
}

/// What one tick of the C# editor code did and left behind.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct EditorCodeTick {
    /// A delayed call or posted item ran (update handlers are not counted).
    pub(crate) ran: bool,
    /// The code has an `EditorApplication.Update` handler, which has work at
    /// every tick.
    pub(crate) updates_subscribed: bool,
    /// More of the code's posted work was ready than one tick runs, so the
    /// rest is due at once.
    pub(crate) work_due: bool,
}

/// The bit of a [`StartupTickFn`] answer set while an update handler is added.
const TICK_UPDATES_SUBSCRIBED: i32 = 1;
/// The bit of a [`StartupTickFn`] answer set when posted work is still due.
const TICK_WORK_DUE: i32 = 2;
/// How far a [`StartupTickFn`] answer shifts how many items ran.
const TICK_RAN_SHIFT: u32 = 2;

impl EditorCodeTick {
    fn decode(code: i32) -> Self {
        Self {
            ran: code >> TICK_RAN_SHIFT > 0,
            updates_subscribed: code & TICK_UPDATES_SUBSCRIBED != 0,
            work_due: code & TICK_WORK_DUE != 0,
        }
    }
}

/// Run the C# editor code's work that is due on the session thread: its
/// delayed calls, its update handlers and the awaits that resumed since the
/// last tick.
pub(crate) fn tick_session() -> Result<EditorCodeTick, ManagedEditorInvokeError> {
    let binding = EditorBinding::bind()?;
    // SAFETY: `EditorPluginBootstrap.TickStartupSession` takes no arguments
    // and returns a tick's answer, or a negative code.
    let tick: StartupTickFn = unsafe { binding.fn_ptr("TickStartupSession") }?;
    match tick() {
        code if code < 0 => Err(binding.failed(code)),
        code => Ok(EditorCodeTick::decode(code)),
    }
}

fn invoke_startup_string(method: &str, value: &str) -> Result<(), ManagedEditorInvokeError> {
    match invoke_startup_code(method, value)? {
        0 => Ok(()),
        code => Err(ManagedEditorInvokeError::BootstrapFailed {
            code,
            detail: format!("Unexpected result from {method}."),
        }),
    }
}

fn invoke_startup_code(method: &str, value: &str) -> Result<i32, ManagedEditorInvokeError> {
    let bytes = value.as_bytes();
    let bytes_len = i32::try_from(bytes.len()).map_err(|_| ManagedEditorInvokeError::InvalidInput)?;
    let binding = EditorBinding::bind()?;
    // SAFETY: every `method` passed here is an `EditorPluginBootstrap` method
    // that takes one UTF-8 string and returns `int`.
    let invoke: StartupStringFn = unsafe { binding.fn_ptr(method) }?;
    // SAFETY: `bytes` is live for `bytes_len` bytes.
    let rc = unsafe { invoke(bytes.as_ptr(), bytes_len) };
    if rc < 0 {
        return Err(binding.failed(rc));
    }

    Ok(rc)
}

/// The shared editor runtime, with the live host bound, and the editor
/// assembly its entry points are resolved from.
#[derive(Clone)]
pub(super) struct EditorBinding {
    pub(super) host: &'static acacia_script_cs::hosting::bridge::CoreClrHost,
    pub(super) assembly: PathBuf,
}

impl EditorBinding {
    pub(super) fn bind() -> Result<Self, ManagedEditorInvokeError> {
        let dotnet_dir = resolve_dotnet_dir().ok_or(ManagedEditorInvokeError::DotnetDirNotFound)?;
        let runtime_config = required_file_for_invoke(dotnet_dir.join("Acacia.Editor.runtimeconfig.json"))?;
        let assembly = required_file_for_invoke(dotnet_dir.join("Acacia.Editor.dll"))?;
        let host = shared_managed_editor_host(&runtime_config)?;
        live_host::bind(host.runtime(), &assembly)?;
        Ok(Self { host, assembly })
    }

    /// Resolves a managed entry point by name on `EditorPluginBootstrap`.
    ///
    /// # Safety
    /// The caller must supply the exact ABI signature of `method`.
    pub(super) unsafe fn fn_ptr<F: acacia_script_cs::hosting::managed_fn::ManagedFn>(
        &self,
        method: &str,
    ) -> Result<F, acacia_script_cs::hosting::runtime::ScriptingError> {
        // SAFETY: Forwarded to CoreClrRuntime with the caller's ABI guarantee.
        unsafe {
            self.host
                .runtime()
                .get_function_pointer(&self.assembly, BOOTSTRAP_TYPE, method)
        }
    }

    pub(super) fn read_error(&self) -> String {
        bootstrap::read_error(self.host.runtime(), &self.assembly)
    }

    pub(super) fn failed(&self, code: i32) -> ManagedEditorInvokeError {
        ManagedEditorInvokeError::BootstrapFailed {
            code,
            detail: self.read_error(),
        }
    }

    pub(super) fn exchange_json<Req: serde::Serialize, Resp: serde::de::DeserializeOwned>(
        &self,
        entry: &str,
        what: &str,
        request: &Req,
    ) -> Result<Resp, ManagedEditorInvokeError> {
        let request = serde_json::to_vec(request).map_err(|_| ManagedEditorInvokeError::InvalidInput)?;
        // SAFETY: `entry` follows the two-phase `(ptr, len, out, cap) -> i32` protocol.
        let dispatch: unsafe extern "C" fn(*const u8, i32, *mut u8, i32) -> i32 = unsafe { self.fn_ptr(entry) }?;
        // SAFETY: `dispatch` follows the two-phase exchange contract.
        let bytes =
            unsafe { acacia_editor_protocol::callback::exchange_bytes(&request, |r, l, o, c| dispatch(r, l, o, c)) }
                .map_err(|error| self.map_exchange_error(error, what))?;
        serde_json::from_slice(&bytes).map_err(|error| ManagedEditorInvokeError::BootstrapFailed {
            code: -1,
            detail: format!("Invalid {what}: {error}"),
        })
    }

    pub(super) fn read_snapshot_json<Resp: serde::de::DeserializeOwned>(
        &self,
        entry: &str,
        what: &str,
    ) -> Result<Resp, ManagedEditorInvokeError> {
        // SAFETY: `entry` follows the two-phase `(out, cap) -> i32` reader protocol.
        let read: unsafe extern "C" fn(*mut u8, i32) -> i32 = unsafe { self.fn_ptr(entry) }?;
        // SAFETY: `read` follows the two-phase reader contract.
        let bytes = unsafe { acacia_editor_protocol::callback::read_bytes(|o, c| read(o, c)) }
            .map_err(|error| self.map_exchange_error(error, what))?;
        serde_json::from_slice(&bytes).map_err(|error| ManagedEditorInvokeError::BootstrapFailed {
            code: -1,
            detail: format!("Invalid managed {what} snapshot: {error}"),
        })
    }

    pub(super) fn map_exchange_error(
        &self,
        error: acacia_editor_protocol::callback::ExchangeError,
        what: &str,
    ) -> ManagedEditorInvokeError {
        use acacia_editor_protocol::callback::ExchangeError;
        match error {
            ExchangeError::RequestTooLarge => ManagedEditorInvokeError::InvalidInput,
            ExchangeError::InvalidSize(code) => self.failed(code),
            ExchangeError::ChangedDuringCopy(_) => ManagedEditorInvokeError::BootstrapFailed {
                code: -1,
                detail: format!("{what} changed during transfer"),
            },
        }
    }
}

fn bound_editor_host()
-> Result<(&'static acacia_script_cs::hosting::bridge::CoreClrHost, PathBuf), ManagedEditorInvokeError> {
    let binding = EditorBinding::bind()?;
    Ok((binding.host, binding.assembly))
}

fn required_file(path: PathBuf) -> Result<PathBuf, ManagedEditorLoadError> {
    if path.is_file() {
        Ok(path)
    } else {
        Err(ManagedEditorLoadError::MissingFile(path.display().to_string()))
    }
}

fn required_file_for_invoke(path: PathBuf) -> Result<PathBuf, ManagedEditorInvokeError> {
    if path.is_file() {
        Ok(path)
    } else {
        Err(ManagedEditorInvokeError::MissingFile(path.display().to_string()))
    }
}

#[cfg(test)]
#[path = "tests/managed_editor/mod.rs"]
pub(crate) mod tests;

pub mod presentation;
