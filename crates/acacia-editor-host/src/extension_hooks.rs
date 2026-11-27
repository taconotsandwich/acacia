use acacia_editor::session::EditorSession;

use crate::managed_editor::{ExtensionInvocations, RustEditor};

pub struct EditorExtensionHooks {
    pub install: fn(&mut EditorSession, &ExtensionInvocations, &[RustEditor]) -> Vec<String>,
    pub reset: fn(&mut EditorSession),
}

#[linkme::distributed_slice]
pub static EDITOR_EXTENSION_HOOKS: [EditorExtensionHooks];
