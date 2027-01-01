//! Engine-facing 2D sprite/atlas construction, GPU/internal state accessors,
//! and validated `check_*` / `apply_*` writes for [`Camera2D`],
//! [`SpriteRenderer`], and [`ParallaxLayer`].

use acacia_core::engine::ToScript;
use std::collections::HashMap;

use acacia_core::{AssetId, FilterMode, Rect, TextureColorSpace, TextureWrapMode};
#[cfg(feature = "render")]
use acacia_core::{ClockId, Entity, TextureRef};
#[cfg(feature = "render")]
use acacia_gpu::GpuTextureId;
#[cfg(feature = "render")]
use acacia_image::Texture;
use acacia_loader::Handle;
#[cfg(feature = "render")]
use acacia_render::TargetTextureError;
#[cfg(feature = "render")]
use acacia_render::camera::AcaciaRenderer2DId;
#[cfg(feature = "render")]
use acacia_render::render_texture_asset::check_camera_target_texture;
use glam::{Vec2, Vec4};

#[cfg(feature = "render")]
use crate::camera2d::{Camera2D, UNSET_RAW};
#[cfg(feature = "render")]
pub use crate::camera2d::{PixelPerfectDefaults, Render2DSettings};
#[cfg(feature = "render")]
use crate::renderer::{SpriteDrawMode, SpriteRenderer, SpriteRendererError, SpriteRendererFlags};
#[cfg(feature = "render")]
use crate::sort::{ParallaxLayer, ParallaxLayerError};
#[cfg(feature = "render")]
pub use crate::sorting_group::{contributed_sort_key, effective_sort_layer};
use crate::sprite_asset::{AtlasSpriteEntry, Sprite, SpriteAlphaEncoding, SpriteMesh, TextureAtlas};
#[cfg(feature = "render")]
use crate::sprite_mask::{SpriteMask, SpriteMaskError, SpriteMaskInteraction};

/// Engine-side full field bundle for constructing a [`Sprite`].
#[derive(Debug, Clone)]
pub struct SpriteData {
    pub atlas: Handle<TextureAtlas>,
    pub rect: Rect,
    pub trim_rect: Option<Rect>,
    pub pivot: Vec2,
    pub pixels_per_unit: f32,
    pub border: Option<Vec4>,
    pub mesh: Option<SpriteMesh>,
    pub physics_shape: Option<Vec<Vec<Vec2>>>,
    #[cfg(feature = "render")]
    pub normal_map: Option<Handle<Texture>>,
    pub color_space: TextureColorSpace,
    pub premultiplied: bool,
    pub filter: FilterMode,
    pub wrap: TextureWrapMode,
}

/// Construct a [`Sprite`] from full engine [`SpriteData`].
pub fn sprite_from_data(data: SpriteData) -> Sprite {
    Sprite {
        atlas: data.atlas,
        rect: data.rect,
        trim_rect: data.trim_rect,
        pivot: data.pivot.to_script(),
        pixels_per_unit: data.pixels_per_unit,
        border: data.border.to_script(),
        mesh: data.mesh,
        physics_shape: data.physics_shape,
        #[cfg(feature = "render")]
        normal_map: data.normal_map,
        color_space: data.color_space,
        premultiplied: data.premultiplied,
        filter: data.filter,
        wrap: data.wrap,
    }
}

/// Minimal sprite from an atlas handle, rect, pivot, and pixels-per-unit.
/// Other fields take importer defaults (no trim, border, mesh, physics, or
/// normal map; sRGB; premultiplied; nearest + clamp).
pub fn sprite_from_atlas(atlas: Handle<TextureAtlas>, rect: Rect, pivot: Vec2, pixels_per_unit: f32) -> Sprite {
    Sprite {
        atlas,
        rect,
        trim_rect: None,
        pivot: pivot.to_script(),
        pixels_per_unit,
        border: None,
        mesh: None,
        physics_shape: None,
        #[cfg(feature = "render")]
        normal_map: None,
        color_space: TextureColorSpace::Srgb,
        premultiplied: true,
        filter: FilterMode::Nearest,
        wrap: TextureWrapMode::Clamp,
    }
}

pub fn sprite_physics_shape(sprite: &Sprite) -> Option<&[Vec<Vec2>]> {
    sprite.physics_shape.as_deref()
}

pub fn sprite_mesh(sprite: &Sprite) -> Option<&SpriteMesh> {
    sprite.mesh.as_ref()
}

pub fn set_sprite_mesh(sprite: &mut Sprite, mesh: Option<SpriteMesh>) {
    sprite.mesh = mesh;
}

pub fn sprite_color_space(sprite: &Sprite) -> TextureColorSpace {
    sprite.color_space
}

pub fn set_sprite_color_space(sprite: &mut Sprite, color_space: TextureColorSpace) {
    sprite.color_space = color_space;
}

#[cfg(feature = "render")]
pub fn sprite_normal_map(sprite: &Sprite) -> Option<&Handle<Texture>> {
    sprite.normal_map.as_ref()
}

#[cfg(feature = "render")]
pub fn set_sprite_normal_map(sprite: &mut Sprite, normal_map: Option<Handle<Texture>>) {
    sprite.normal_map = normal_map;
}

/// Engine-side full field bundle for constructing a [`TextureAtlas`].
#[derive(Debug, Clone, Default)]
pub struct TextureAtlasData {
    pub key: String,
    #[cfg(feature = "render")]
    pub texture: Option<Handle<Texture>>,
    #[cfg(feature = "render")]
    pub gpu_texture: Option<GpuTextureId>,
    pub source_texture: AssetId,
    pub sprites: Vec<AtlasSpriteEntry>,
    pub sprites_by_name: HashMap<String, u32>,
    pub width: u32,
    pub height: u32,
    pub filter_mode: FilterMode,
    pub alpha_mode: SpriteAlphaEncoding,
}

/// Construct a [`TextureAtlas`] from full engine [`TextureAtlasData`].
pub fn texture_atlas_from_data(data: TextureAtlasData) -> TextureAtlas {
    TextureAtlas {
        key: data.key,
        #[cfg(feature = "render")]
        texture: data.texture,
        #[cfg(feature = "render")]
        gpu_texture: data.gpu_texture,
        source_texture: data.source_texture,
        sprites: data.sprites,
        sprites_by_name: data.sprites_by_name,
        width: data.width,
        height: data.height,
        filter_mode: data.filter_mode,
        alpha_mode: data.alpha_mode,
    }
}

pub fn atlas_key(atlas: &TextureAtlas) -> &str {
    &atlas.key
}

#[cfg(feature = "render")]
pub fn atlas_texture(atlas: &TextureAtlas) -> Option<&Handle<Texture>> {
    atlas.texture.as_ref()
}

#[cfg(feature = "render")]
pub fn set_atlas_texture(atlas: &mut TextureAtlas, texture: Option<Handle<Texture>>) {
    atlas.texture = texture;
}

#[cfg(feature = "render")]
pub fn atlas_gpu_texture(atlas: &TextureAtlas) -> Option<GpuTextureId> {
    atlas.gpu_texture
}

#[cfg(feature = "render")]
pub fn set_atlas_gpu_texture(atlas: &mut TextureAtlas, gpu_texture: Option<GpuTextureId>) {
    atlas.gpu_texture = gpu_texture;
}

pub fn atlas_source_texture(atlas: &TextureAtlas) -> AssetId {
    atlas.source_texture
}

pub fn atlas_sprites(atlas: &TextureAtlas) -> &[AtlasSpriteEntry] {
    &atlas.sprites
}

pub fn atlas_sprites_by_name(atlas: &TextureAtlas) -> &HashMap<String, u32> {
    &atlas.sprites_by_name
}

pub fn atlas_sprite<'a>(atlas: &'a TextureAtlas, name: &str) -> Option<&'a AtlasSpriteEntry> {
    let idx = *atlas.sprites_by_name.get(name)? as usize;
    atlas.sprites.get(idx)
}

pub fn atlas_alpha_mode(atlas: &TextureAtlas) -> SpriteAlphaEncoding {
    atlas.alpha_mode
}

pub fn set_atlas_alpha_mode(atlas: &mut TextureAtlas, mode: SpriteAlphaEncoding) {
    atlas.alpha_mode = mode;
}

#[cfg(feature = "render")]
pub fn camera_2d_fit_zoom(
    camera: &Camera2D,
    world_size: Vec2,
    screen: &crate::ScreenSize,
    settings: &Render2DSettings,
) -> Option<f32> {
    camera.fit_zoom(world_size.to_script(), screen, settings)
}

#[cfg(feature = "render")]
pub fn camera_2d_viewport_raw(camera: &Camera2D) -> [f32; 4] {
    camera.viewport
}

#[cfg(feature = "render")]
pub fn camera_2d_clear_mode_raw(camera: &Camera2D) -> u8 {
    camera.clear_mode
}

#[cfg(feature = "render")]
pub const fn camera_2d_scaling_mode_raw(camera: &Camera2D) -> u8 {
    camera.scaling_mode
}

#[cfg(feature = "render")]
pub const fn camera_2d_framing_mode_raw(camera: &Camera2D) -> u8 {
    camera.framing_mode
}

#[cfg(feature = "render")]
pub const fn camera_2d_pixel_snap_mode_raw(camera: &Camera2D) -> u8 {
    camera.pixel_snap_mode
}

#[cfg(feature = "render")]
pub const fn camera_2d_upscale_filter_raw(camera: &Camera2D) -> u8 {
    camera.upscale_filter
}

/// Validation failure for a [`Camera2D`] write.
#[cfg(feature = "render")]
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Camera2DWriteError {
    #[error("Camera2D zoom must be finite and greater than zero")]
    InvalidZoom,
    #[error("{0} must be finite and in [0, 1]")]
    InvalidColorChannel(&'static str),
    #[error("Camera2D viewport must be finite")]
    NonFiniteViewport,
    #[error("Camera2D viewport origin must be in [0, 1]")]
    ViewportOriginOutOfRange,
    #[error("Camera2D viewport width and height must be greater than zero")]
    NonPositiveViewportSize,
    #[error("Camera2D viewport must fit within the normalized render target")]
    ViewportOutOfBounds,
    #[error("Camera2D clear_mode must be 0, 1, 2, or 3")]
    InvalidClearMode,
    #[error("Camera2D scaling_mode must be 0, 1, or 2")]
    InvalidScalingMode,
    #[error("Camera2D reference_resolution width and height must be greater than zero")]
    NonPositiveReferenceResolution,
    #[error("Camera2D framing_mode must be 0, 1, 2, or 3")]
    InvalidFramingMode,
    #[error("Camera2D pixel_snap_mode must be 0, 1, 2, or 255 (unset)")]
    InvalidPixelSnapMode,
    #[error("Camera2D upscale_filter must be 0, 1, 2, or 255 (unset)")]
    InvalidUpscaleFilter,
    #[error("Camera2D smooth_camera must be 0 or 1")]
    InvalidSmoothCamera,
    #[error("{0}")]
    InvalidTargetTexture(#[from] TargetTextureError),
}

/// Validated [`Camera2D`] snapshot ready to apply.
#[cfg(feature = "render")]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ValidatedCamera2D(Camera2D);

#[cfg(feature = "render")]
impl ValidatedCamera2D {
    pub fn into_camera(self) -> Camera2D {
        self.0
    }
}

/// Validate all fields of a [`Camera2D`] write.
#[cfg(feature = "render")]
#[allow(clippy::too_many_arguments)]
pub fn check_camera_2d(
    zoom: f32,
    background_color: [f32; 4],
    viewport: [f32; 4],
    target_texture: TextureRef,
    zone_anchor: Option<Entity>,
    culling_mask: u32,
    zone_layers: u32,
    priority: i32,
    clear_mode: u8,
    renderer: AcaciaRenderer2DId,
    scaling_mode: u8,
    reference_resolution: [u32; 2],
    framing_mode: u8,
    pixel_snap_mode: u8,
    upscale_filter: u8,
    smooth_camera: u8,
) -> Result<ValidatedCamera2D, Camera2DWriteError> {
    if !zoom.is_finite() || zoom <= 0.0 {
        return Err(Camera2DWriteError::InvalidZoom);
    }
    for (channel, name) in [
        (background_color[0], "Camera2D background red"),
        (background_color[1], "Camera2D background green"),
        (background_color[2], "Camera2D background blue"),
        (background_color[3], "Camera2D background alpha"),
    ] {
        if !channel.is_finite() || !(0.0..=1.0).contains(&channel) {
            return Err(Camera2DWriteError::InvalidColorChannel(name));
        }
    }
    if viewport.iter().any(|v| !v.is_finite()) {
        return Err(Camera2DWriteError::NonFiniteViewport);
    }
    if !(0.0..=1.0).contains(&viewport[0]) || !(0.0..=1.0).contains(&viewport[1]) {
        return Err(Camera2DWriteError::ViewportOriginOutOfRange);
    }
    if viewport[2] <= 0.0 || viewport[3] <= 0.0 {
        return Err(Camera2DWriteError::NonPositiveViewportSize);
    }
    if viewport[0] + viewport[2] > 1.0 || viewport[1] + viewport[3] > 1.0 {
        return Err(Camera2DWriteError::ViewportOutOfBounds);
    }
    if clear_mode > 3 {
        return Err(Camera2DWriteError::InvalidClearMode);
    }
    if scaling_mode > 2 {
        return Err(Camera2DWriteError::InvalidScalingMode);
    }
    if reference_resolution[0] == 0 || reference_resolution[1] == 0 {
        return Err(Camera2DWriteError::NonPositiveReferenceResolution);
    }
    if framing_mode > 3 {
        return Err(Camera2DWriteError::InvalidFramingMode);
    }
    if pixel_snap_mode > 2 && pixel_snap_mode != UNSET_RAW {
        return Err(Camera2DWriteError::InvalidPixelSnapMode);
    }
    if upscale_filter > 2 && upscale_filter != UNSET_RAW {
        return Err(Camera2DWriteError::InvalidUpscaleFilter);
    }
    let smooth_camera = match smooth_camera {
        0 => false,
        1 => true,
        _ => return Err(Camera2DWriteError::InvalidSmoothCamera),
    };
    let target_texture = check_camera_target_texture(target_texture)?;
    Ok(ValidatedCamera2D(Camera2D {
        zoom,
        background_color,
        viewport,
        target_texture,
        culling_mask,
        zone_layers,
        priority,
        clear_mode,
        renderer,
        zone_anchor,
        scaling_mode,
        reference_resolution,
        framing_mode,
        pixel_snap_mode,
        upscale_filter,
        smooth_camera,
    }))
}

#[cfg(feature = "render")]
pub fn apply_camera_2d(camera: &mut Camera2D, validated: ValidatedCamera2D) {
    *camera = validated.0;
}

#[cfg(feature = "render")]
pub fn sprite_renderer_flags(renderer: &SpriteRenderer) -> SpriteRendererFlags {
    renderer.flags
}

#[cfg(feature = "render")]
pub fn set_sprite_renderer_flags(renderer: &mut SpriteRenderer, flags: SpriteRendererFlags) {
    renderer.flags = flags;
}

/// Effective world-unit size drawn by `renderer` for `sprite`: the sprite's
/// natural `rect / pixels_per_unit` in [`SpriteDrawMode::Simple`], or
/// `renderer.size()` in [`SpriteDrawMode::Sliced`] and [`SpriteDrawMode::Tiled`].
#[cfg(feature = "render")]
#[inline]
pub fn effective_sprite_size_world(renderer: &SpriteRenderer, sprite: &Sprite) -> Vec2 {
    crate::sprite_patches::effective_sprite_size_world(renderer, sprite)
}

#[cfg(feature = "render")]
pub const fn camera_2d_zoom_offset() -> usize {
    core::mem::offset_of!(Camera2D, zoom)
}

#[cfg(feature = "render")]
pub const fn sprite_draw_mode_from_u8(raw: u8) -> Option<SpriteDrawMode> {
    match raw {
        0 => Some(SpriteDrawMode::Simple),
        1 => Some(SpriteDrawMode::Sliced),
        2 => Some(SpriteDrawMode::Tiled),
        _ => None,
    }
}

/// The C ABI byte of a sprite filter override that uses the atlas's filter.
#[cfg(feature = "render")]
pub const SPRITE_FILTER_OF_ATLAS: u8 = u8::MAX;

/// Decode a sprite filter override, or `None` for a byte that names none.
#[cfg(feature = "render")]
pub const fn sprite_filter_mode_from_u8(raw: u8) -> Option<Option<FilterMode>> {
    match raw {
        SPRITE_FILTER_OF_ATLAS => Some(None),
        raw => match acacia_core::engine::filter_mode_from_u8(raw) {
            Some(mode) => Some(Some(mode)),
            None => None,
        },
    }
}

/// The byte [`sprite_filter_mode_from_u8`] decodes to `mode`.
#[cfg(feature = "render")]
pub const fn sprite_filter_mode_to_u8(mode: Option<FilterMode>) -> u8 {
    match mode {
        None => SPRITE_FILTER_OF_ATLAS,
        Some(mode) => mode as u8,
    }
}

#[cfg(feature = "render")]
pub const fn sprite_mask_interaction_from_u8(raw: u8) -> Option<SpriteMaskInteraction> {
    SpriteMaskInteraction::from_raw(raw)
}

#[cfg(feature = "render")]
pub const fn sprite_mask_interaction_to_u8(interaction: SpriteMaskInteraction) -> u8 {
    interaction.to_raw()
}

#[cfg(feature = "render")]
pub fn check_set_mask_interaction(
    _current: &SpriteRenderer,
    interaction: SpriteMaskInteraction,
) -> Result<SpriteMaskInteraction, SpriteRendererError> {
    Ok(interaction)
}

#[cfg(feature = "render")]
pub fn apply_set_mask_interaction(target: &mut SpriteRenderer, interaction: SpriteMaskInteraction) {
    target.mask_interaction = interaction;
}

#[cfg(feature = "render")]
pub fn apply_set_material(
    target: &mut SpriteRenderer,
    material: Option<Handle<acacia_render::material::MaterialInstance>>,
) {
    target.material = material;
}

/// A renderer of the sprite `sprite` holds loaded, for engine code that
/// already has the asset.
#[cfg(feature = "render")]
pub fn sprite_renderer_from_handle(sprite: Handle<Sprite>) -> SpriteRenderer {
    SpriteRenderer::from_handle(sprite)
}

/// The handle `renderer` draws its sprite through.
#[cfg(feature = "render")]
pub const fn sprite_renderer_handle(renderer: &SpriteRenderer) -> &Handle<Sprite> {
    &renderer.sprite
}

#[cfg(feature = "render")]
pub fn sprite_renderer_set_handle(renderer: &mut SpriteRenderer, sprite: Handle<Sprite>) {
    renderer.sprite = sprite;
}

/// A mask of the sprite `sprite` holds loaded, for engine code that already
/// has the asset.
#[cfg(feature = "render")]
pub fn sprite_mask_from_handle(sprite: Handle<Sprite>) -> SpriteMask {
    SpriteMask::from_handle(sprite)
}

#[cfg(feature = "render")]
pub fn sprite_mask_set_handle(mask: &mut SpriteMask, sprite: Handle<Sprite>) {
    mask.sprite = sprite;
}

#[cfg(feature = "render")]
pub fn check_set_alpha_cutoff(_current: &SpriteMask, cutoff: f32) -> Result<f32, SpriteMaskError> {
    if cutoff.is_finite() && (0.0..=1.0).contains(&cutoff) {
        Ok(cutoff)
    } else {
        Err(SpriteMaskError::AlphaCutoffOutOfRange)
    }
}

#[cfg(feature = "render")]
pub fn apply_set_alpha_cutoff(target: &mut SpriteMask, cutoff: f32) {
    target.alpha_cutoff = cutoff;
}

#[cfg(feature = "render")]
pub fn check_set_draw_mode(
    _current: &SpriteRenderer,
    mode: SpriteDrawMode,
) -> Result<SpriteDrawMode, SpriteRendererError> {
    Ok(mode)
}

#[cfg(feature = "render")]
pub fn apply_set_draw_mode(target: &mut SpriteRenderer, mode: SpriteDrawMode) {
    target.draw_mode = mode;
}

#[cfg(feature = "render")]
pub fn check_set_size(_current: &SpriteRenderer, size: Vec2) -> Result<Vec2, SpriteRendererError> {
    if size.is_finite() && size.x >= 0.0 && size.y >= 0.0 {
        Ok(size)
    } else {
        Err(SpriteRendererError::InvalidSize)
    }
}

#[cfg(feature = "render")]
pub fn apply_set_size(target: &mut SpriteRenderer, size: Vec2) {
    target.size = size.to_script();
}

#[cfg(feature = "render")]
pub fn check_set_filter_mode(
    _current: &SpriteRenderer,
    mode: Option<FilterMode>,
) -> Result<Option<FilterMode>, SpriteRendererError> {
    Ok(mode)
}

#[cfg(feature = "render")]
pub fn apply_set_filter_mode(target: &mut SpriteRenderer, mode: Option<FilterMode>) {
    target.filter_mode = mode;
}

#[cfg(feature = "render")]
pub fn check_set_scroll_factor(_current: &ParallaxLayer, factor: Vec2) -> Result<Vec2, ParallaxLayerError> {
    if factor.is_finite() {
        Ok(factor)
    } else {
        Err(ParallaxLayerError::ScrollFactorOutOfRange)
    }
}

#[cfg(feature = "render")]
pub fn apply_set_scroll_factor(target: &mut ParallaxLayer, factor: Vec2) {
    target.scroll_factor = factor.to_script();
}

#[cfg(feature = "render")]
pub fn check_set_repeat_size(_current: &ParallaxLayer, size: Vec2) -> Result<Vec2, ParallaxLayerError> {
    if size.is_finite() && size.x >= 0.0 && size.y >= 0.0 {
        Ok(size)
    } else {
        Err(ParallaxLayerError::RepeatSizeOutOfRange)
    }
}

#[cfg(feature = "render")]
pub fn apply_set_repeat_size(target: &mut ParallaxLayer, size: Vec2) {
    target.repeat_size = size.to_script();
}

#[cfg(feature = "render")]
pub fn check_set_autoscroll(_current: &ParallaxLayer, velocity: Vec2) -> Result<Vec2, ParallaxLayerError> {
    if velocity.is_finite() {
        Ok(velocity)
    } else {
        Err(ParallaxLayerError::AutoscrollOutOfRange)
    }
}

#[cfg(feature = "render")]
pub fn apply_set_autoscroll(target: &mut ParallaxLayer, velocity: Vec2) {
    target.autoscroll = velocity.to_script();
}

#[cfg(feature = "render")]
pub fn check_set_clock(_current: &ParallaxLayer, clock: &str) -> Result<ClockId, ParallaxLayerError> {
    ClockId::new(clock).map_err(|_| ParallaxLayerError::InvalidClock)
}

#[cfg(feature = "render")]
pub fn apply_set_clock(target: &mut ParallaxLayer, clock: ClockId) {
    target.clock = clock;
}

#[cfg(feature = "render")]
pub const fn parallax_layer_clock_id(layer: &ParallaxLayer) -> ClockId {
    layer.clock
}
