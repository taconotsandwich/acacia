//! 2D sprite asset types, importer/loader bridges, renderer components, render
//! feature, and supporting plugins for Acacia.
//!
//! Shipped here:
//! - [`Camera2D`] + orthographic projection sync system
//! - Asset types: [`Sprite`], [`TextureAtlas`]
//! - Stored types and TOML loaders bridging on-disk importer artifacts to
//!   runtime handles (see [`loader::SpriteLoader`])
//! - Components: [`SpriteRenderer`], [`ParallaxOffset`]
//! - Marker components: [`YSort`], [`IsometricSort`], [`ParallaxLayer`]
//! - Resources: [`IsometricProjection`], [`PixelsPerUnit`],
//!   [`ScreenSize`], [`VisibilityBitset2D`]
//! - [`SpritePlugin`] — data-only registration (no GPU dependency)
//! - [`RenderPlugin2D`] — owns [`AcaciaSpritesFeature`], the single painter-ordered 2D pass

#![forbid(unsafe_code)]

#[cfg(feature = "render")]
pub(crate) mod atlas_index;
pub mod atlas_loader;
#[cfg(feature = "render")]
pub mod atlas_upload;
#[cfg(feature = "render")]
pub mod camera2d;
#[cfg(feature = "render")]
pub mod camera2d_serde;
#[cfg(feature = "render")]
pub mod camera_jobs;
#[cfg(feature = "render")]
pub mod camera_selection;
#[cfg(feature = "render")]
mod camera_viewports;
#[cfg(feature = "render")]
pub mod effective_sprite;
pub mod engine;
#[cfg(feature = "render")]
pub mod frame_prep;
#[cfg(feature = "render")]
pub(crate) mod gpu_cull;
#[cfg(feature = "render")]
pub(crate) mod gpu_table;
#[cfg(feature = "render")]
pub mod instance;
#[cfg(feature = "lighting-2d")]
pub(crate) mod light2d_viewport;
pub mod loader;
#[cfg(feature = "render")]
pub mod parallax;
#[cfg(feature = "render")]
pub mod pipeline;
#[cfg(feature = "render")]
pub mod plugin;
#[cfg(feature = "render")]
pub(crate) mod polygon_mesh;
#[cfg(feature = "render")]
pub mod render_feature;
#[cfg(feature = "render")]
pub mod render_plugin;
#[cfg(feature = "render")]
pub mod render_resources;
#[cfg(feature = "render")]
pub mod renderer;
pub mod serde_helpers;
#[cfg(feature = "render")]
pub mod sort;
#[cfg(feature = "render")]
pub mod sort_serde;
#[cfg(feature = "render")]
pub mod sorting_group;
#[cfg(feature = "render")]
pub mod sorting_group_serde;
pub mod sprite_asset;
#[cfg(feature = "render")]
pub mod sprite_mask;
#[cfg(feature = "render")]
pub mod sprite_mask_serde;
#[cfg(feature = "render")]
pub(crate) mod sprite_material;
#[cfg(feature = "render")]
pub(crate) mod sprite_patches;
#[cfg(feature = "render")]
pub mod sprite_renderer_serde;
#[cfg(feature = "ui-integration")]
pub mod ui_integration;
pub mod units;
#[cfg(feature = "render")]
pub mod view_uniform;
#[cfg(feature = "render")]
pub mod visibility;

pub use atlas_loader::{TextureAtlasLoader, decode_stored, register_texture_atlas_data_loaders};
#[cfg(feature = "render")]
pub use atlas_upload::{SpriteAtlasTextures, SpriteAtlasUploadPlugin, upload_sprite_atlas_textures_system};
#[cfg(feature = "render")]
pub use camera_jobs::{camera_2d_render_jobs, prepare_camera_2d_job};
#[cfg(feature = "render")]
pub use camera_selection::{
    ExclusiveCamera2D, Render2DView, RenderCamera2D, active_camera_2d, active_camera_2d_with_transform,
    active_render_camera_2d, render_2d_view, select_active_camera_2d,
};
#[cfg(feature = "render")]
pub use camera2d::{
    Camera2D, Camera2DError, DEFAULT_FAR, DEFAULT_NEAR, DEFAULT_ZOOM, PixelFramingMode, PixelScalingMode,
    PixelSnapMode, PixelUpscaleFilter, Render2DSettings, ScreenSize, active_camera_2d_background,
    active_camera_2d_clear_color, camera_2d_target_size, screen_to_world, viewport_rect, viewport_rect_from_transform,
    world_to_screen,
};
#[cfg(feature = "render")]
pub use effective_sprite::{EffectiveSpriteContributor, EffectiveSpriteRegistry, ResolveEffectiveSprite};
#[cfg(feature = "render")]
pub use frame_prep::{PreparedAtlas, SpriteInstanceBuffer, SpriteNormalMapBindings, SpritePreparedFrame};
#[cfg(feature = "render")]
pub use instance::{
    INSTANCE_ATLAS_MASK, INSTANCE_ATLAS_SHIFT, INSTANCE_FLIP_X, INSTANCE_FLIP_Y, SpriteInstance, pack_flags_atlas,
    pack_region_uv, quantize_color, quantize_unorm16, vertex_buffer_layout,
};
pub use loader::SpriteLoader;
#[cfg(feature = "render")]
pub use parallax::{MAX_PARALLAX_COPIES, ParallaxCopyRange, ParallaxOffset, parallax_offset_system};
#[cfg(all(feature = "render", feature = "shader-authoring"))]
pub use pipeline::shader_variants::{
    RENDER2D_SHADER_VARIANTS, SPRITE_CULL_SHADER_SRC, SPRITE_LIT_SHADER_SRC, SPRITE_LIT_SHADER_VARIANTS,
    SPRITE_SHADER_SRC, SPRITE_SHADER_VARIANTS,
};
#[cfg(feature = "render")]
pub use pipeline::{
    SPRITE_NORMAL_FORMAT, SPRITE_STENCIL_FORMAT, SpritePipelineDescriptor, SpriteQuadVertex, SpriteTargetSpace,
    UNIT_QUAD_INDICES, UNIT_QUAD_VERTICES, ViewUniform, atlas_bind_group_layout, blend_state_for,
    compile_sprite_lit_shader, compile_sprite_shader, create_sprite_fill_pipeline, create_sprite_pipeline,
    normal_bind_group_layout, sprite_stencil_depth_state, view_bind_group_layout,
};
#[cfg(feature = "render")]
pub use plugin::SpritePlugin;
#[cfg(feature = "render")]
pub use render_feature::feature::{
    AcaciaSpritesFeature, AcaciaWorldSpritesFeature, SPRITES_FEATURE_ID, WORLD_SPRITES_FEATURE_ID,
};
#[cfg(feature = "render")]
pub use render_feature::{
    CollectedFrame, CollectedSprite, PrepareRenderDraws2D, RenderDraw2D, RenderDrawContributor2D, RenderDrawRegistry2D,
    RenderPassTarget2D, SPRITE_NORMAL_TARGET, collect_sprites,
};
#[cfg(feature = "render")]
pub use render_plugin::{
    Camera2DJobsPlugin, InterleavedCamera2DPlugin, RenderPlugin2D, SpriteRenderPrepPlugin,
    register_authored_feature_constructors,
};
#[cfg(feature = "render")]
pub use render_resources::{SpritePipelines, SpriteRenderResources};
#[cfg(feature = "render")]
pub use renderer::{
    FLAG_FLIP_X, FLAG_FLIP_Y, FLAG_USE_ASSET_PIVOT, FLAG_VISIBLE, PivotMode, SpriteDrawMode, SpriteRenderer,
    SpriteRendererError, SpriteRendererFlags,
};
#[cfg(feature = "render")]
pub use sort::{
    IsometricProjection, IsometricSort, ParallaxLayer, ParallaxLayerError, YSort, apply_sort_settings, sort_depth,
    sprite_sort_key,
};
#[cfg(feature = "render")]
pub use sorting_group::SortingGroup;
pub use sprite_asset::{
    AtlasSpriteEntry, Sprite, SpriteAlphaEncoding, SpriteMesh, StoredAtlasEntry, StoredSprite, StoredSpriteMesh,
    StoredTextureAtlas, TextureAtlas,
};
#[cfg(feature = "render")]
pub use sprite_mask::{SpriteMask, SpriteMaskError, SpriteMaskInteraction};
#[cfg(feature = "render")]
pub use sprite_patches::MAX_TILED_SPRITE_QUADS;
#[cfg(feature = "ui-integration")]
pub use ui_integration::{register_ui_integration, resolve_sprite_ui_image};
pub use units::{DEFAULT_PIXELS_PER_UNIT, PixelsPerUnit};
#[cfg(feature = "render")]
pub use view_uniform::{SpriteViewBuffer, build_view_projection};
#[cfg(feature = "render")]
pub use visibility::VisibilityBitset2D;

pub mod script;

#[cfg(all(test, feature = "render"))]
#[path = "tests/camera_selection_regression/mod.rs"]
mod camera_selection_regression;

#[cfg(all(test, feature = "shader-authoring"))]
#[path = "tests/gpu/mod.rs"]
mod gpu_tests;
