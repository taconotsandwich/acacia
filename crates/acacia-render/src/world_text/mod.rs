//! World-space text rendering (`TextRenderer`, font asset sync, shaping,
//! GPU glyph atlas upload, and `AcaciaWorldTextFeature`).

mod component;
mod descriptor;
mod feature;
mod fonts;
mod gpu;
pub(crate) mod pixel_grid;
mod prepare;
mod scene_assets;
mod shapes;

pub use component::{TextRenderer, TextRendererError};
pub use descriptor::register_text_renderer_descriptor;
pub use feature::{AcaciaWorldTextFeature, WORLD_TEXT_FEATURE_ID, collect_visible_world_text_entries};
pub use fonts::{FontAssets, font_asset_sync_system};
#[cfg(feature = "immediate")]
pub(crate) use gpu::draw_gizmo_label_in_view;
pub use gpu::{
    WORLD_TEXT_SHADER, WorldTextGpu, draw_world_text_entry, draw_world_text_entry_in_view, world_text_gpu_upload_system,
};
#[cfg(feature = "immediate")]
pub(crate) use prepare::GizmoLabelDrawEntry;
#[cfg(all(test, feature = "immediate"))]
pub(crate) use prepare::gizmo_label_matrix;
pub use prepare::{
    WorldTextDrawEntry, WorldTextDrawList, WorldTextGpuInstance, projected_text_is_stable, world_text_matrix,
    world_text_prepare_system,
};
pub use scene_assets::collect_world_text_scene_assets;
