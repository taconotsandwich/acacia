#![forbid(unsafe_code)]

pub mod editor;
pub mod error;

pub use acacia_editor::project::EnvOverrides;
pub use acacia_editor_host::managed_editor::enable_modifiable_assemblies;
pub use editor::{InternalEditorAction, cmd_internal_editor, open_in_process};
mod host;
mod interface;
mod package_editors;
pub use error::EditorCliError;
pub use host::serve_headless;
pub use interface::{EditorAction, cmd_editor};

fn initialize_editor_registry() {
    static INSTALL: std::sync::Once = std::sync::Once::new();
    INSTALL.call_once(|| {
        let mut registry = acacia_editor_protocol::EditorRegistry::default();
        package_editors::register(&mut registry);
        acacia_editor_protocol::install_editor_registry(registry);
    });
}
