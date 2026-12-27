//! 2D skeletal renderer (`SkeletonRenderer`), `RenderDrawContributor2D` painter
//! integration (`SkeletonRenderPlugin2D`), 4-mode `SlotBlendMode` + `LIT` MRT
//! pipelines, and `SkeletonShadowCaster` 2D shadow occluder synchronization.

pub mod batch;
pub mod component;
pub mod contributor;
pub mod picking;
pub mod pipeline;
pub mod resources;
pub mod shadow;

pub use picking::{
    Animator2DAssetIdBuckets, SkeletonBoneGuide2D, SkeletonGuideGeometry2D, collect_animator_2d_asset_ids,
    collect_skeleton_2d_guides, pick_skeleton_2d_at,
};

pub use batch::{
    SkeletonBatchScratch2D, SkeletonDrawCall2D, SkeletonPreparedFrame2D, SkeletonTextureBinding2D, SkeletonVertex2D,
    prepare_skeleton_frame_2d, prepare_skeleton_frame_system,
};
pub use component::{MAX_SEPARATOR_SLOTS_2D, SkeletonRenderer, SkeletonRendererError, SlotTintOverride2D};
pub use contributor::{
    PREPARE_SKELETON_FRAME_2D_SET, PREPARE_SKELETON_RENDER_RESOURCES_2D_SET, SKELETON2D_DRAW_CONTRIBUTOR,
    SKELETON2D_DRAW_CONTRIBUTOR_ID, SkeletonRenderPlugin2D, UPLOAD_SKELETON_GPU_FRAME_2D_SET,
};
pub use pipeline::{
    SkeletonPipelineKey2D, blend_state_for_slot_mode, compile_skeleton_shader, create_skeleton_pipeline,
    skeleton_shader_defines, skeleton_vertex_buffer_layout,
};
pub use resources::{
    SkeletonGpuDraw2D, SkeletonGpuFrame2D, SkeletonRenderResources2D, SkeletonTextureCache2D,
    prepare_skeleton_render_resources_system, upload_skeleton_gpu_frame_system,
};
#[cfg(feature = "lighting-2d")]
pub use shadow::{SKELETON_SHADOW_OCCLUDER_SOURCE, sync_skeleton_shadow_caster_system};
pub use shadow::{
    SYNC_SKELETON_SHADOW_CASTER_2D_SET, SkeletonShadowCaster, compute_convex_hull_2d,
    compute_skeleton_shadow_polygon_2d,
};

#[cfg(test)]
#[path = "../tests/renderer/mod.rs"]
mod tests;
