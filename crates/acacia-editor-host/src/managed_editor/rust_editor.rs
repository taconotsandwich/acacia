use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::{Rc, Weak};
use std::thread::ThreadId;

use acacia_editor_rs::{LinkedEditors, LoadedEditorImage};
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

    #[error("No Rust editor image is loaded")]
    ImageNotLoaded,

    #[error("{0}")]
    EditorCallMessage(String),

    #[error(transparent)]
    DecodeDeclarations(#[from] serde_json::Error),

    #[error("failed to read Rust editor declarations from {path}: {source}")]
    ReadDeclarations {
        path: std::path::PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error(transparent)]
    ParseDeclarations(#[from] acacia_script_manifest::editor::DeclarationError),

    #[error("The Rust editor image does not match its declaration artifact")]
    DeclarationArtifactMismatch,
}

/// The Rust code behind one Rust extension provider: the project's editor
/// image, or the package editors linked into the editor.
#[derive(Clone)]
pub enum RustEditor {
    Image(Rc<LoadedEditorImage>),
    Linked(Rc<dyn LinkedEditors>),
}

pub(crate) enum WeakRustEditor {
    Image(Weak<LoadedEditorImage>),
    Linked(Weak<dyn LinkedEditors>),
}

impl RustEditor {
    pub fn provider(&self) -> ExtensionProvider {
        match self {
            Self::Image(_) => ExtensionProvider::Rust,
            Self::Linked(_) => ExtensionProvider::Linked,
        }
    }

    /// Performs one operation of a running session.
    pub fn call(&self, operation: &str, arguments: Value) -> Result<Value, RustEditorCallError> {
        match self {
            Self::Image(image) => image
                .call(operation, arguments, None)
                .map_err(RustEditorCallError::EditorCallMessage),
            Self::Linked(linked) => linked
                .call(operation, &arguments)
                .map_err(RustEditorCallError::EditorCallMessage),
        }
    }

    pub(crate) fn downgrade(&self) -> WeakRustEditor {
        match self {
            Self::Image(image) => WeakRustEditor::Image(Rc::downgrade(image)),
            Self::Linked(linked) => WeakRustEditor::Linked(Rc::downgrade(linked)),
        }
    }
}

impl WeakRustEditor {
    pub(crate) fn upgrade(&self) -> Option<RustEditor> {
        match self {
            Self::Image(image) => image.upgrade().map(RustEditor::Image),
            Self::Linked(linked) => linked.upgrade().map(RustEditor::Linked),
        }
    }
}

thread_local! {
    static BOUND: RefCell<BTreeMap<u64, WeakRustEditor>> = const { RefCell::new(BTreeMap::new()) };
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
            .with(|bound| bound.borrow().get(&self.token).and_then(WeakRustEditor::upgrade))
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
