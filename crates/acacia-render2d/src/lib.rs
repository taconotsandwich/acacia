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
//! - Resources: [`SortLayers`], [`IsometricProjection`], [`PixelsPerUnit`],
//!   [`ScreenSize`], [`VisibilityBitset2D`]
//! - [`SpritePlugin`] — data-only registration (no GPU dependency)
//! - [`RenderPlugin2D`] — owns the single painter-ordered 2D render feature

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
pub mod effective_sprite;
#[cfg(feature = "ffi")]
pub mod ffi;
#[cfg(feature = "render")]
pub mod frame_prep;
#[cfg(feature = "render")]
pub mod instance;
#[cfg(feature = "lighting-2d")]
pub mod light2d_viewport;
#[cfg(feature = "render")]
pub mod loader;
#[cfg(feature = "render")]
pub mod parallax;
#[cfg(feature = "render")]
pub mod pipeline;
#[cfg(feature = "render")]
pub mod plugin;
pub mod rect2;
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
pub mod sort_key;
#[cfg(feature = "render")]
pub mod sort_serde;
pub mod sprite_asset;
#[cfg(feature = "render")]
pub mod sprite_renderer_serde;
#[cfg(feature = "ui-integration")]
pub mod ui_integration;
pub mod units;
#[cfg(feature = "render")]
pub mod view_uniform;
#[cfg(feature = "render")]
pub mod visibility;

pub use atlas_loader::{decode_stored, register_texture_atlas_data_loaders, TextureAtlasLoader};
#[cfg(feature = "render")]
pub use atlas_upload::{
    upload_sprite_atlas_textures_system, SpriteAtlasTextures, SpriteAtlasUploadPlugin,
};
#[cfg(feature = "render")]
pub use camera2d::{
    active_camera2d_background, active_camera2d_clear_color, camera2d_target_size, screen_to_world,
    srgb_to_linear, viewport_rect, viewport_rect_from_transform, world_to_screen, Camera2D,
    ScreenSize, DEFAULT_FAR, DEFAULT_NEAR, DEFAULT_ZOOM,
};
#[cfg(feature = "render")]
pub use camera_jobs::{camera2d_render_jobs, prepare_camera2d_job, render2d_pipeline_system};
#[cfg(feature = "render")]
pub use camera_selection::{
    active_camera2d, active_camera2d_with_transform, active_render_camera2d, render2d_view,
    select_active_camera2d, ExclusiveCamera2D, Render2DView, RenderCamera2D,
};
#[cfg(feature = "render")]
pub use effective_sprite::{
    EffectiveSpriteContributor, EffectiveSpriteRegistry, ResolveEffectiveSprite,
};
#[cfg(feature = "render")]
pub use frame_prep::{
    PreparedAtlas, SpriteInstanceBuffer, SpriteNormalMapBindings, SpritePreparedFrame,
};
#[cfg(feature = "render")]
pub use instance::{
    pack_flags_atlas, pack_region_uv, quantize_color, quantize_unorm16, vertex_buffer_layout,
    SpriteInstance, INSTANCE_ATLAS_MASK, INSTANCE_ATLAS_SHIFT, INSTANCE_FLIP_X, INSTANCE_FLIP_Y,
};
#[cfg(feature = "render")]
pub use loader::SpriteLoader;
#[cfg(feature = "render")]
pub use parallax::{parallax_offset_system, ParallaxOffset};
#[cfg(feature = "render")]
pub use pipeline::{
    atlas_bind_group_layout, blend_state_for, compile_sprite_lit_shader, compile_sprite_shader,
    create_sprite_fill_pipeline, create_sprite_pipeline, normal_bind_group_layout,
    quad_vertex_buffer_layout, view_bind_group_layout, SpritePipelineDescriptor, SpriteQuadVertex,
    SpriteTargetSpace, ViewUniform, SPRITE_NORMAL_FORMAT, UNIT_QUAD_INDICES, UNIT_QUAD_VERTICES,
};
#[cfg(all(feature = "render", feature = "shader-authoring"))]
pub use pipeline::{
    RENDER2D_SHADER_VARIANTS, SPRITE_LIT_SHADER_SRC, SPRITE_LIT_SHADER_VARIANTS,
    SPRITE_SCENE_REFERRED_SHADER_VARIANTS, SPRITE_SHADER_SRC, SPRITE_SHADER_VARIANTS,
};
#[cfg(feature = "render")]
pub use plugin::SpritePlugin;
pub use rect2::Rect2;
#[cfg(feature = "render")]
pub use render_feature::{
    collect_sprites, CollectedFrame, CollectedSprite, PrepareRenderDraws2D, RenderDraw2D,
    RenderDrawContributor2D, RenderDrawRegistry2D, RenderFeature2D, RenderPassTarget2D,
    RENDER2D_FEATURE_ID, SPRITE_NORMAL_TARGET, WORLD_SPRITES_FEATURE_ID,
};
#[cfg(feature = "render")]
pub use render_plugin::{
    register_authored_feature_constructors, InterleavedCamera2DPlugin, RenderPlugin2D,
    SpriteRenderPrepPlugin,
};
#[cfg(feature = "render")]
pub use render_resources::{SpritePipelines, SpriteRenderResources};
#[cfg(feature = "render")]
pub use renderer::{
    PivotMode, SpriteRenderer, SpriteRendererFlags, FLAG_FLIP_X, FLAG_FLIP_Y, FLAG_USE_ASSET_PIVOT,
    FLAG_VISIBLE,
};
#[cfg(feature = "render")]
pub use sort::{
    apply_sort_settings, sort_depth, sprite_sort_key, IsometricProjection, IsometricSort,
    ParallaxLayer, SortLayers, UnknownSortLayer, YSort,
};
#[cfg(feature = "render")]
pub use sort_key::{
    bias_order, decode_atlas, decode_depth, decode_layer, decode_order, decode_tag,
    decode_translucent, encode, MAX_ATLAS_INDEX,
};
pub use sprite_asset::{
    AlphaMode, AtlasSpriteEntry, ColorSpace, FilterMode, Sprite, SpriteFilter, SpriteMesh,
    SpriteWrap, StoredAtlasEntry, StoredSprite, StoredSpriteMesh, StoredTextureAtlas, TextureAtlas,
};
#[cfg(feature = "ui-integration")]
pub use ui_integration::{
    camera2d_ui_viewports_into, is_camera2d_target, register_ui_integration,
    resolve_sprite_ui_image,
};
pub use units::{PixelsPerUnit, DEFAULT_PIXELS_PER_UNIT};
#[cfg(feature = "render")]
pub use view_uniform::{build_view_projection, SpriteViewBuffer};
#[cfg(feature = "render")]
pub use visibility::VisibilityBitset2D;

#[cfg(all(test, feature = "render"))]
#[path = "tests/camera_selection_regression/mod.rs"]
mod camera_selection_regression;
