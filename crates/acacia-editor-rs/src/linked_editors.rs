use std::collections::BTreeSet;

use serde_json::Value;

use crate::native::HostRequest;

/// The scheme of an asset an engine package's editor embeds.
pub const PACKAGE_SCHEME: &str = "package://";

/// The package editors linked into an editor, as its host runs them in
/// process. An editor that links package editor crates hands the host its
/// [`crate::LinkedEditorSession`]; one that links none, such as the headless
/// editor, hands it nothing and never links the script runtime.
pub trait LinkedEditors {
    /// Every linked plugin that contributes editor declarations or package documents.
    fn plugins(&self) -> BTreeSet<&'static str>;

    /// The declaration document of the chosen linked `plugins`.
    fn declarations(&self, plugins: &BTreeSet<String>) -> Result<Value, String>;

    /// Starts a session of the chosen linked `plugins`: stages the saved
    /// window `state`, runs the load hooks, restores windows and enables
    /// tools. Returns the failures they reported.
    fn initialize(
        &self,
        plugins: &BTreeSet<String>,
        state: &Value,
        host: Box<dyn Fn(HostRequest) -> Result<Value, String>>,
    ) -> Result<Value, String>;

    fn is_running(&self) -> bool;

    /// Performs one operation of the running session.
    fn call(&self, operation: &str, arguments: &Value) -> Result<Value, String>;

    /// The asset `package://<package>/<path>` that one of the chosen linked
    /// `plugins` embeds.
    fn package_asset(&self, plugins: &BTreeSet<String>, uri: &str)
        -> Result<&'static [u8], String>;

    /// Runs the unload hooks and retires every window, tool and inspector.
    /// Returns the failures they reported.
    fn shutdown(&self) -> Value;
}
