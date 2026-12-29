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
pub mod launcher;
pub mod material_fields;
pub mod package;
pub mod panels;
pub mod play;
pub mod presentation;
pub mod project;
pub mod project_capabilities;
pub mod protocol;
pub mod session;
pub mod settings_fields;
pub mod state;
#[cfg(any(test, feature = "test-support"))]
#[doc(hidden)]
pub mod test_play_backend;
#[cfg(all(unix, feature = "test-support"))]
#[doc(hidden)]
pub mod test_play_project;
pub mod thumbnails;
pub mod viewport;

pub use history::{EditorHistoryReplay, EditorTransactionId};

#[cfg(test)]
fn initialize_editor_registry() {
    acacia_editor_protocol::ensure_editor_registry_with(host::tests::package_routes::register);
}
