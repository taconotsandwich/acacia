#![forbid(unsafe_code)]

pub mod editor;
pub mod error;

pub use acacia_editor::project::EnvOverrides;
pub use acacia_editor_host::logs::console_tracing_layer;
pub use acacia_editor_host::managed_editor::enable_modifiable_assemblies;
pub use editor::{InternalEditorAction, cmd_internal_editor, open_in_process};
mod host;
mod interface;
mod package_editors;
pub use error::EditorCliError;
pub use host::serve_headless;
pub use interface::{EditorAction, cmd_editor};

fn initialize_editor_registry() {
    acacia_editor_protocol::ensure_editor_registry_with(package_editors::register);
}
