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
#[cfg(feature = "editor-package-acacia-animation3d")]
pub mod clip_preview;
#[cfg(feature = "editor-package-acacia-graph")]
pub mod graph_authoring;
mod history;
pub mod host;
#[cfg(all(
    feature = "editor-package-acacia-animation3d",
    feature = "editor-package-acacia-graph"
))]
pub mod ik_authoring;
pub mod material_fields;
#[cfg(feature = "editor-package-acacia-animation3d")]
pub mod montage_authoring;
#[cfg(feature = "editor-package-acacia-animation3d")]
pub mod motion_database_authoring;
pub mod package;
pub mod panels;
pub mod play;
#[cfg(all(
    feature = "editor-package-acacia-animation3d",
    feature = "editor-package-acacia-graph"
))]
pub mod pose_layers;
#[cfg(feature = "editor-package-acacia-animation3d")]
pub mod pose_preview;
pub mod presentation;
pub mod project;
pub mod project_capabilities;
pub mod protocol;
pub mod recent;
#[cfg(feature = "editor-package-acacia-animation3d")]
pub mod retarget_authoring;
pub mod session;
pub mod settings_fields;
pub mod state;
#[cfg(feature = "editor-package-acacia-tweening")]
pub mod tween_preview;
pub use acacia_editor_theme as theme;
pub mod ui_document;
pub mod ui_style_properties;
pub mod viewport;

pub use history::{EditorHistoryReplay, EditorTransactionId};

#[cfg(all(test, feature = "editor-package-acacia-animation3d"))]
#[path = "tests/project/retarget/transaction/fixture.rs"]
mod test_rig;
