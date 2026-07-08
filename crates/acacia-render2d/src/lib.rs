//! 2D sprite asset types, importer/loader bridges, renderer components, render
//! feature, and supporting plugins for Acacia.
//!
//! Shipped here:
//! - [`Camera2D`] + orthographic projection sync system
//! - Asset types: [`Sprite`], [`TextureAtlas`], [`AnimationClip2D`]
//! - Stored types and TOML loaders bridging on-disk importer artifacts to
//!   runtime handles (see [`loader::SpriteLoader`])
//! - Components: [`SpriteRenderer2D`], [`Animator2D`], [`ParallaxOffset`]
//! - Marker components: [`YSort`], [`IsometricSort`], [`ParallaxLayer`]
//! - Resources: [`SortLayers`], [`IsometricProjection`], [`YSortScale`], [`PixelsPerUnit`],
//!   [`ScreenSize`], [`VisibilityBitset2D`]
//! - [`SpritePlugin`] — data-only registration (no GPU dependency)
//! - [`SpriteRenderPlugin`] — registers the sprite render feature; opt-in

pub mod animation;
pub mod animator2d_serde;
pub mod atlas_upload;
pub mod camera2d;
pub mod camera2d_serde;
pub mod frame_prep;
pub mod instance;
#[cfg(feature = "lighting-2d")]
pub mod light2d_viewport;
pub mod loader;
pub mod loop_mode;
pub mod parallax;
pub mod pipeline;
pub mod plugin;
pub mod rect2;
pub mod render_feature;
pub mod render_plugin;
pub mod render_resources;
pub mod renderer;
pub mod serde_helpers;
pub mod sort;
pub mod sort_key;
pub mod sort_serde;
pub mod sprite_asset;
pub mod sprite_renderer_serde;
#[cfg(feature = "ui-integration")]
pub mod ui_integration;
pub mod view_uniform;
pub mod visibility;

pub use animation::{animator2d_tick_system, Animator2D};
pub use atlas_upload::{
    upload_sprite_atlas_textures_system, SpriteAtlasTextures, SpriteAtlasUploadPlugin,
};
pub use camera2d::{
    active_camera2d_background, active_camera2d_clear_color, screen_to_world, srgb_to_linear,
    sync_camera2d_projection_system, viewport_rect, viewport_rect_from_transform, world_to_screen,
    Camera2D, PixelsPerUnit, ScreenSize, DEFAULT_FAR, DEFAULT_NEAR, DEFAULT_PIXELS_PER_UNIT,
    DEFAULT_ZOOM,
};
pub use frame_prep::{
    PreparedAtlas, SpriteInstanceBuffer, SpriteNormalMapBindings, SpritePreparedFrame,
};
pub use instance::{
    pack_flags_atlas, pack_region_uv, quantize_color, quantize_unorm16, vertex_buffer_layout,
    SpriteInstance, INSTANCE_ATLAS_MASK, INSTANCE_ATLAS_SHIFT, INSTANCE_FLIP_X, INSTANCE_FLIP_Y,
};
pub use loader::{AnimationClip2DLoader, SpriteLoader, TextureAtlasLoader};
pub use loop_mode::LoopMode;
pub use parallax::{parallax_offset_system, ParallaxOffset};
pub use pipeline::{
    atlas_bind_group_layout, blend_state_for, compile_sprite_lit_shader, compile_sprite_shader,
    create_sprite_pipeline, normal_bind_group_layout, quad_vertex_buffer_layout,
    view_bind_group_layout, SpritePipelineDescriptor, SpriteQuadVertex, ViewUniform,
    SPRITE_LIT_SHADER_SRC, SPRITE_NORMAL_FORMAT, SPRITE_SHADER_SRC, UNIT_QUAD_INDICES,
    UNIT_QUAD_VERTICES,
};
pub use plugin::SpritePlugin;
pub use rect2::Rect2;
pub use render_feature::{
    collect_sprites, CollectedFrame, CollectedSprite, SpriteRenderFeature, SPRITE_NORMAL_TARGET,
};
pub use render_plugin::{SpriteRenderPlugin, SpriteRenderPrepPlugin};
pub use render_resources::SpriteRenderResources;
pub use renderer::{
    PivotMode, SpriteRenderer2D, SpriteRendererFlags, FLAG_FLIP_X, FLAG_FLIP_Y,
    FLAG_USE_ASSET_PIVOT, FLAG_VISIBLE,
};
pub use sort::{
    IsometricProjection, IsometricSort, ParallaxLayer, SortLayers, UnknownSortLayer, YSort,
    YSortScale,
};
pub use sort_key::{
    bias_order, decode_atlas, decode_layer, decode_order, decode_tag, decode_translucent, encode,
    MAX_ATLAS_INDEX,
};
pub use sprite_asset::{
    AlphaMode, AnimationClip2D, AtlasSpriteEntry, ColorSpace, FilterMode, PlaybackDirection,
    Sprite, SpriteFilter, SpriteMesh, SpriteWrap, StoredAnimationClip2D, StoredAtlasEntry,
    StoredSprite, StoredSpriteMesh, StoredTextureAtlas, TextureAtlas,
};
#[cfg(feature = "ui-integration")]
pub use ui_integration::{
    camera2d_ui_viewports_into, is_camera2d_target, register_ui_integration,
    resolve_sprite_ui_image,
};
pub use view_uniform::{build_view_projection, SpriteViewBuffer};
pub use visibility::VisibilityBitset2D;
