use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::{Rc, Weak};
use std::thread::ThreadId;

use acacia_editor_rs::LinkedEditors;
use serde_json::Value;

use super::ExtensionProvider;

#[derive(Debug, thiserror::Error)]
pub enum RustEditorCallError {
    #[error("Rust editor hooks must run on their session thread")]
    WrongThread,

    #[error("The Rust editor code has unloaded")]
    Unloaded,

    #[error("No package editor session is running")]
    LinkedSessionNotRunning,

    #[error(transparent)]
    LinkedEditor(#[from] acacia_editor_rs::LinkedEditorError),
}

/// The Rust code behind the linked extension provider: the package editors
/// linked into the editor.
#[derive(Clone)]
pub struct RustEditor(Rc<dyn LinkedEditors>);

impl RustEditor {
    pub fn linked(editors: Rc<dyn LinkedEditors>) -> Self {
        Self(editors)
    }

    pub fn provider(&self) -> ExtensionProvider {
        ExtensionProvider::Linked
    }

    /// Performs one operation of a running session.
    pub fn call(&self, operation: &str, arguments: Value) -> Result<Value, RustEditorCallError> {
        Ok(self.0.call(operation, &arguments)?)
    }

    /// Whether the running session has any handler or open window listening to `kind`.
    pub fn has_event_subscribers(&self, kind: acacia_editor_protocol::events::EditorEventKind) -> bool {
        (self.0.subscribed_events() & kind.bit()) != 0
    }

    /// Stops the running session with `reason` and returns its failures.
    pub(crate) fn shutdown(&self, reason: acacia_editor_rs::CodeUnloadReason) -> Value {
        self.0.shutdown(reason)
    }

    fn downgrade(&self) -> Weak<dyn LinkedEditors> {
        Rc::downgrade(&self.0)
    }
}

thread_local! {
    static BOUND: RefCell<BTreeMap<u64, Weak<dyn LinkedEditors>>> = const { RefCell::new(BTreeMap::new()) };
}

/// A Rust editor as a session hook holds it. The session is `Send`, so the
/// hook keeps a token rather than the editor: it calls the editor only on
/// the session thread that bound it, and fails once the editor's code has
/// unloaded.
pub struct BoundRustEditor {
    token: u64,
    owner: ThreadId,
}

impl std::fmt::Debug for BoundRustEditor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Rust editor hook")
    }
}

impl BoundRustEditor {
    pub fn bind(editor: &RustEditor) -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let token = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        BOUND.with(|bound| bound.borrow_mut().insert(token, editor.downgrade()));
        Self {
            token,
            owner: std::thread::current().id(),
        }
    }

    pub fn call(&self, operation: &str, arguments: Value) -> Result<Value, RustEditorCallError> {
        if self.owner != std::thread::current().id() {
            return Err(RustEditorCallError::WrongThread);
        }
        let editor = BOUND
            .with(|bound| bound.borrow().get(&self.token).and_then(Weak::upgrade))
            .map(RustEditor)
            .ok_or(RustEditorCallError::Unloaded)?;
        let _detached = super::live_host::DetachedHostScope::enter();
        editor.call(operation, arguments)
    }
}

impl Drop for BoundRustEditor {
    fn drop(&mut self) {
        if self.owner == std::thread::current().id() {
            BOUND.with(|bound| bound.borrow_mut().remove(&self.token));
        }
    }
}
