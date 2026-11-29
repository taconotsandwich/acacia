pub mod asset_tree;
pub mod authoring_source;
pub mod data_fields;
pub mod editor_preferences;
pub mod file_stamp;
pub mod project_paths;
pub mod dock {
    pub mod controller;
    pub mod min_size;
    pub mod model;
    pub mod persist;
    pub mod registry;
    pub mod solve;
}
mod history;
pub mod host;
pub mod material_fields;
pub mod package;
pub mod panels;
pub mod play;
pub mod presentation;
pub mod project;
pub mod project_capabilities;
pub mod protocol;
pub mod recent;
pub mod session;
pub mod settings_fields;
pub mod state;
#[cfg(any(test, feature = "test-support"))]
#[doc(hidden)]
pub mod test_play_backend;
pub use acacia_editor_theme as theme;
pub mod viewport;

pub use history::{EditorHistoryReplay, EditorTransactionId};

#[cfg(test)]
fn initialize_editor_registry() {
    static INSTALL: std::sync::Once = std::sync::Once::new();
    INSTALL.call_once(|| {
        let mut registry = acacia_editor_protocol::EditorRegistry::default();
        host::tests::package_routes::register(&mut registry);
        acacia_editor_protocol::install_editor_registry(registry);
    });
}
