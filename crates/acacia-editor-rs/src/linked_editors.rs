use std::collections::BTreeSet;

use acacia_editor_protocol::EditorHostError;
use serde_json::Value;

use crate::{LinkedEditorError, PackageAssetError, native::HostRequest};

/// Why Rust editor extension code is being loaded in `#[on_code_loaded]` and
/// `#[on_code_initializing]` hooks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CodeLoadReason {
    /// First time this project's editor code loads since the project was opened.
    Initial,
    /// Subsequent load of this project's editor code, including recovery after a failed reload.
    Reload,
}

impl CodeLoadReason {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Initial => "initial",
            Self::Reload => "reload",
        }
    }

    pub fn from_wire(value: &str) -> Result<Self, String> {
        match value {
            "initial" | "" => Ok(Self::Initial),
            "reload" => Ok(Self::Reload),
            other => Err(format!("unknown CodeLoadReason '{other}'")),
        }
    }
}

/// Why Rust editor extension code is being unloaded in
/// `#[on_code_deinitializing]` and `#[on_code_unloading]` hooks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CodeUnloadReason {
    /// Unloading to replace the code during a reload.
    Reload,
    /// Unloading because the editor is shutting down or the project is closing or switching.
    Shutdown,
}

impl CodeUnloadReason {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Reload => "reload",
            Self::Shutdown => "shutdown",
        }
    }

    pub fn from_wire(value: &str) -> Result<Self, String> {
        match value {
            "reload" => Ok(Self::Reload),
            "shutdown" | "" => Ok(Self::Shutdown),
            other => Err(format!("unknown CodeUnloadReason '{other}'")),
        }
    }
}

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
    /// `project`: stages the saved window `state`, runs the load hooks with
    /// `reason`, restores windows and enables tools. Returns the failures they
    /// reported.
    fn initialize(
        &self,
        plugins: &BTreeSet<String>,
        project: Option<&std::path::Path>,
        state: &Value,
        reason: CodeLoadReason,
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

    /// Runs the unload hooks with `reason` and retires every window, tool and
    /// inspector. Returns the failures they reported.
    fn shutdown(&self, reason: CodeUnloadReason) -> Value;
}
