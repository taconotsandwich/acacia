#![forbid(unsafe_code)]

pub mod editor;
pub mod error;
pub mod scripts;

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

/// Load the route registry with the authoring routes of the engine packages in
/// this build.
pub fn initialize_editor_registry() {
    acacia_editor_protocol::ensure_editor_registry_with(package_editors::register);
}

#[cfg(all(
    test,
    unix,
    feature = "editor-package-acacia-graph",
    feature = "editor-package-acacia-animation3d",
    feature = "editor-package-acacia-terrain2d",
    feature = "editor-package-acacia-tilemap3d",
    any(
        feature = "editor-package-acacia-navigation2d",
        feature = "editor-package-acacia-navigation3d"
    )
))]
#[path = "tests/route_registry/mod.rs"]
mod route_registry;
