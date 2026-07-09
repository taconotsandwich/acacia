#[path = "viewport_world/app.rs"]
mod app;
#[path = "viewport_world/assets.rs"]
mod assets;
#[path = "viewport_world/canonicalize.rs"]
mod canonicalize;
#[path = "viewport_world/pipeline.rs"]
mod pipeline;

#[cfg(feature = "editor-package-acacia-render2d")]
#[path = "viewport_world/render2d.rs"]
mod render2d;
#[path = "viewport_world/render3d.rs"]
mod render3d;
#[cfg(feature = "editor-package-acacia-render2d")]
#[path = "viewport_world/tilemap.rs"]
mod tilemap;
#[cfg(feature = "editor-package-acacia-ui")]
#[path = "viewport_world/ui.rs"]
mod ui;
#[cfg(feature = "editor-package-acacia-video")]
#[path = "viewport_world/video.rs"]
mod video;

pub use app::build_editor_viewport_app;
pub use assets::{hydrate_material_assets, hydrate_mesh_assets};
pub use canonicalize::{canonicalize_node_file, canonicalize_project_node_file};
#[cfg(feature = "editor-package-acacia-ui")]
pub use ui::hydrate_ui_document_assets;
