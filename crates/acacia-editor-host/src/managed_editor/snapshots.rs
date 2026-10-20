//! The live state the managed editor session reports on request: its open
//! windows and the overlays of its open viewports. Each is one two-phase read
//! of a JSON snapshot: a call with no buffer for the size, then one that copies.

use std::collections::BTreeMap;

use serde::de::DeserializeOwned;
use serde::Deserialize;

use super::{required_file_for_invoke, shared_managed_editor_host, ManagedEditorInvokeError};

/// One live overlay of one open viewport, with what its `Visible` reads now.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ViewportOverlayState {
    pub viewport: String,
    pub id: String,
    pub visible: bool,
}

/// What one open managed window presents through its `EditorGui`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManagedWindowContent {
    pub declaration_id: String,
    pub instance: u64,
    pub document: Option<String>,
    pub repaints: u64,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WindowClosePrompt {
    pub id: String,
    pub instance: u64,
    pub request: u64,
    pub title: String,
    pub message: String,
}

pub fn open_windows() -> Result<BTreeMap<String, ManagedWindowContent>, ManagedEditorInvokeError> {
    window_snapshot().map(|snapshot| snapshot.open)
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ManagedWindowSnapshot {
    pub registered: Vec<super::EditorWindowDeclaration>,
    pub open: BTreeMap<String, ManagedWindowContent>,
    pub close_prompts: Vec<WindowClosePrompt>,
    #[serde(default)]
    pub failures: Vec<String>,
}

pub(crate) fn window_snapshot() -> Result<ManagedWindowSnapshot, ManagedEditorInvokeError> {
    read_snapshot("ReadStartupWindows", "window")
}

/// The overlays every open viewport of the managed session holds.
pub fn viewport_overlays() -> Result<Vec<ViewportOverlayState>, ManagedEditorInvokeError> {
    read_snapshot("ReadStartupOverlays", "overlay")
}

fn read_snapshot<T: DeserializeOwned>(
    entry_point: &str,
    what: &str,
) -> Result<T, ManagedEditorInvokeError> {
    let directory =
        super::paths::resolve_dotnet_dir().ok_or(ManagedEditorInvokeError::DotnetDirNotFound)?;
    let config = required_file_for_invoke(directory.join("Acacia.Editor.runtimeconfig.json"))?;
    let assembly = required_file_for_invoke(directory.join("Acacia.Editor.dll"))?;
    let host = shared_managed_editor_host(&config)?;
    super::live_host::bind(host.runtime(), &assembly)?;
    let read = super::bootstrap::resolve_callback::<unsafe extern "C" fn(*mut u8, i32) -> i32>(
        host.runtime(),
        &assembly,
        entry_point,
    )?;
    let size = unsafe { read(std::ptr::null_mut(), 0) };
    if !(1..=16 * 1024 * 1024).contains(&size) {
        return Err(ManagedEditorInvokeError::BootstrapFailed {
            code: size,
            detail: super::bootstrap::read_error(host.runtime(), &assembly),
        });
    }
    let mut bytes = vec![0; size as usize];
    if unsafe { read(bytes.as_mut_ptr(), size) } != size {
        return Err(ManagedEditorInvokeError::BootstrapFailed {
            code: -1,
            detail: format!("Managed {what} snapshot changed during transfer"),
        });
    }
    serde_json::from_slice(&bytes).map_err(|error| ManagedEditorInvokeError::BootstrapFailed {
        code: -1,
        detail: format!("Invalid managed {what} snapshot: {error}"),
    })
}
