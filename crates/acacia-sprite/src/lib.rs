//! 2D sprite, camera, sorting, and parallax primitives for Acacia.
//!
//! This crate provides the foundation types that the `2d/sprite` branch will
//! build rendering on top of:
//! - [`Camera2D`] + orthographic projection sync system
//! - Asset type definitions: [`Sprite`], [`TextureAtlas`], [`SpriteAnimation`]
//! - Stored types and TOML loaders bridging on-disk artifacts to runtime
//!   handles (see [`loader::SpriteLoader`])
//! - Marker components: [`YSort`], [`IsometricSort`], [`ParallaxLayer`]
//! - Resources: [`SortLayers`], [`PixelsPerUnit`], [`ScreenSize`],
//!   [`VisibilityBitset2D`]
//! - [`SpritePlugin`] registering 2D transform propagation in `PreRender`
//!
//! No rendering systems live here yet. The sprite batcher, frustum culling,
//! sort-key encoding, and shaders ship later with `2d/sprite`.

pub mod camera2d;
pub mod loader;
pub mod plugin;
pub mod rect2;
pub mod sort;
pub mod sprite_asset;
pub mod visibility;

pub use camera2d::{
    screen_to_world, sync_camera2d_projection_system, viewport_rect, viewport_rect_from_transform,
    world_to_screen, Camera2D, PixelsPerUnit, ScreenSize, DEFAULT_FAR, DEFAULT_NEAR,
    DEFAULT_PIXELS_PER_UNIT, DEFAULT_ZOOM,
};
pub use loader::{SpriteAnimationLoader, SpriteLoader, TextureAtlasLoader};
pub use plugin::SpritePlugin;
pub use rect2::Rect2;
pub use sort::{IsometricSort, ParallaxLayer, SortLayers, YSort};
pub use sprite_asset::{
    AtlasSpriteEntry, ColorSpace, PlaybackDirection, Sprite, SpriteAnimation, SpriteFilter,
    SpriteMesh, SpriteWrap, StoredAtlasEntry, StoredSprite, StoredSpriteAnimation,
    StoredSpriteMesh, StoredTextureAtlas, TextureAtlas,
};
pub use visibility::VisibilityBitset2D;

/// Frame-based sprite animation loop mode. Re-exported from `acacia-animation`
/// so the sprite + sprite-import branches share the same definition without
/// duplicating it.
pub use acacia_animation::clip::LoopMode;
