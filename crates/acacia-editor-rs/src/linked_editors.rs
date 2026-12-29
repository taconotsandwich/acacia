use std::collections::BTreeSet;

use acacia_editor_protocol::EditorHostError;
use serde_json::Value;

use crate::{LinkedEditorError, PackageAssetError, native::HostRequest};

/// The package editors linked into an editor, as its host runs them in
/// process. An editor that links package editor crates hands the host its
/// [`crate::LinkedEditorSession`]; one that links none, such as the headless
/// editor, hands it nothing and never links the script runtime.
pub trait LinkedEditors {
    /// Every linked plugin that contributes editor declarations or package documents.
    fn plugins(&self) -> BTreeSet<&'static str>;

    /// The declaration document of the chosen linked `plugins`.
    fn declarations(&self, plugins: &BTreeSet<String>) -> Result<Value, LinkedEditorError>;

    /// Starts a session of the chosen linked `plugins` for the open
    /// `project`: stages the saved window `state`, runs the load hooks,
    /// restores windows and enables tools. Returns the failures they
    /// reported.
    fn initialize(
        &self,
        plugins: &BTreeSet<String>,
        project: Option<&std::path::Path>,
        state: &Value,
        host: Box<dyn Fn(HostRequest) -> Result<Value, EditorHostError>>,
    ) -> Result<Value, LinkedEditorError>;

    fn is_running(&self) -> bool;

    /// Bitmask of [`acacia_editor_protocol::events::EditorEventKind`] bits
    /// the running session currently listens to (handlers or open windows).
    fn subscribed_events(&self) -> u32 {
        acacia_editor_protocol::events::EditorEventKind::ALL_MASK
    }

    /// Performs one operation of the running session.
    fn call(&self, operation: &str, arguments: &Value) -> Result<Value, LinkedEditorError>;

    /// The asset `package://<package>/<path>` that one of the chosen linked
    /// `plugins` embeds.
    fn package_asset(&self, plugins: &BTreeSet<String>, uri: &str) -> Result<&'static [u8], PackageAssetError>;

    /// Runs the unload hooks and retires every window, tool and inspector.
    /// Returns the failures they reported.
    fn shutdown(&self) -> Value;
}
