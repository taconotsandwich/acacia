//! The live state the managed editor session reports on request: its open
//! windows, the overlays of its open viewports and the settings page it
//! shows. Each is one two-phase read of a JSON snapshot: a call with no buffer
//! for the size, then one that copies.

use std::collections::BTreeMap;

use serde::Deserialize;
use serde::de::DeserializeOwned;

use super::{EditorBinding, ManagedEditorInvokeError};

/// One live overlay of one open viewport, with what its `Visible` reads now
/// and what its panel content presents.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ViewportOverlayState {
    pub viewport: String,
    pub id: String,
    pub visible: bool,
    /// The project-relative document its `CreatePanelContent` loaded.
    pub document: Option<String>,
    /// How many repaints the panel content asked for.
    pub repaints: u64,
    /// The managed instance, unique within the editor process.
    pub instance: u64,
}

/// What one open managed window presents through its `EditorGui`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManagedWindowContent {
    pub declaration_id: String,
    pub instance: u64,
    pub document: Option<String>,
    pub repaints: u64,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub min_size: Option<[f32; 2]>,
    #[serde(default)]
    pub max_size: Option<[Option<f32>; 2]>,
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
    #[serde(default)]
    pub declaration_revision: u64,
}

pub(crate) fn window_snapshot() -> Result<ManagedWindowSnapshot, ManagedEditorInvokeError> {
    read_snapshot("ReadStartupWindows", "window")
}

pub(crate) fn managed_declarations() -> Result<super::ManagedEditorDeclarations, ManagedEditorInvokeError> {
    read_snapshot("ReadStartupDeclarations", "declarations")
}

pub(crate) fn declaration_revision() -> Result<u64, ManagedEditorInvokeError> {
    let binding = EditorBinding::bind()?;
    // SAFETY: `EditorPluginBootstrap.ReadStartupDeclarationRevision` takes no
    // arguments and returns the current revision or `u64::MAX` when no session runs.
    let read: extern "C" fn() -> u64 = unsafe { binding.fn_ptr("ReadStartupDeclarationRevision") }?;
    match read() {
        u64::MAX => Err(ManagedEditorInvokeError::InvalidResult(
            "no managed session loaded".into(),
        )),
        revision => Ok(revision),
    }
}

/// The overlays every open viewport of the managed session holds.
pub fn viewport_overlays() -> Result<Vec<ViewportOverlayState>, ManagedEditorInvokeError> {
    read_snapshot("ReadStartupOverlays", "overlay")
}

/// The settings page the managed session shows, with what its GUI presents.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SettingsPageState {
    pub path: String,
    /// The project-relative document its `CreateGui` loaded.
    pub document: Option<String>,
    /// How many repaints its GUI asked for.
    pub repaints: u64,
    /// This showing of the page, unique within the editor process.
    pub instance: u64,
}

/// The settings page the managed session shows, if any.
pub fn settings_page() -> Result<Option<SettingsPageState>, ManagedEditorInvokeError> {
    read_snapshot("ReadStartupSettingsPage", "settings page")
}

fn read_snapshot<T: DeserializeOwned>(entry_point: &str, what: &str) -> Result<T, ManagedEditorInvokeError> {
    EditorBinding::bind()?.read_snapshot_json(entry_point, what)
}
