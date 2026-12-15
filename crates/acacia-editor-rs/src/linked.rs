use std::{cell::RefCell, collections::BTreeSet, rc::Rc};

use serde_json::{Value, json};

use crate::{
    EditorPluginSession, LinkedEditorError, LinkedEditors, PackageAssetError, native::HostRequest, plugins::PluginScope,
};

/// Runs the editor extensions linked into the editor itself, such as package
/// editor crates, inside the editor's process. It keeps the lifecycle a loaded
/// editor image has, but operations reach the session directly and host
/// requests reach the editor as values, with no byte exchange in between.
///
/// Every linked plugin is compiled in; a session runs only the plugins it is
/// started with, so a project sees the editors of the packages it enables.
#[derive(Default)]
pub struct LinkedEditorSession {
    session: RefCell<Option<Rc<EditorPluginSession>>>,
}

impl LinkedEditors for LinkedEditorSession {
    fn plugins(&self) -> BTreeSet<&'static str> {
        crate::plugins::linked_plugins()
    }

    fn declarations(&self, plugins: &BTreeSet<String>) -> Result<Value, LinkedEditorError> {
        let scope = PluginScope::only(plugins);
        let mut document =
            acacia_script_rs::editor::document::declarations_from(&scope.declaration_values(), scope.level());
        crate::inspectors::apply_multi_edit_declarations(&mut document, |plugin| scope.admits(plugin))
            .map_err(LinkedEditorError::MultiEditCallbackPanicked)?;
        serde_json::to_value(&document).map_err(LinkedEditorError::EncodeDeclarations)
    }

    fn initialize(
        &self,
        plugins: &BTreeSet<String>,
        project: Option<&std::path::Path>,
        state: &Value,
        host: Box<dyn Fn(HostRequest) -> Result<Value, String>>,
    ) -> Result<Value, LinkedEditorError> {
        if self.session.borrow().is_some() {
            return Err(LinkedEditorError::AlreadyInitialized);
        }
        let session = EditorPluginSession::stage(PluginScope::only(plugins), project, host, state)?;
        *self.session.borrow_mut() = Some(Rc::clone(&session));
        Ok(json!(session.start()))
    }

    fn is_running(&self) -> bool {
        self.session.borrow().is_some()
    }

    /// The session is released from the cell first, so an extension that
    /// calls back into the editor can re-enter.
    fn call(&self, operation: &str, arguments: &Value) -> Result<Value, LinkedEditorError> {
        let session = self
            .session
            .borrow()
            .clone()
            .ok_or(LinkedEditorError::NotRunning)?;
        session.call(operation, arguments).map_err(LinkedEditorError::Session)
    }

    fn package_asset(&self, plugins: &BTreeSet<String>, uri: &str) -> Result<&'static [u8], PackageAssetError> {
        crate::package_assets::find(&PluginScope::only(plugins), uri)
    }

    fn shutdown(&self) -> Value {
        let session = self.session.borrow().clone();
        let failures = session.map_or_else(Vec::new, |session| session.shutdown());
        self.session.borrow_mut().take();
        json!(failures)
    }
}

impl Drop for LinkedEditorSession {
    fn drop(&mut self) {
        let _ = self.shutdown();
    }
}
