use std::rc::{Rc, Weak};

use acacia_editor_rs::{LinkedEditors, LoadedEditorImage};
use serde_json::Value;

use super::ExtensionProvider;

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
    pub fn call(&self, operation: &str, arguments: Value) -> Result<Value, String> {
        match self {
            Self::Image(image) => image.call(operation, arguments, None),
            Self::Linked(linked) => linked.call(operation, &arguments),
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
