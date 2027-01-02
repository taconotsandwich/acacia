//! Sort-related marker components and sprite sort-key derivation.
//!
//! The sprite batcher derives sort keys from these markers, and the parallax
//! system (`parallax.rs`) turns `ParallaxLayer` into a `ParallaxOffset` that
//! the sprite feature applies when it emits instances.

use acacia_core::engine::ToGlam;
use acacia_core::{ClockId, Entity, Resource, SettingSchema, Vector2};
use acacia_ecs::{Component, World};
use acacia_render::AcaciaRendererConfig;
use acacia_render::config::settings::{enum_field, f32_field, setting_enum, setting_f32, settings_block};
use glam::Vec2;

use crate::camera2d::{PixelPerfectDefaults, pixel_snap_mode_from_raw, upscale_filter_from_raw};

use crate::renderer::SpriteRenderer;
use crate::sprite_asset::{SpriteAlphaEncoding, TextureAtlas};
use acacia_render::sort_key::encode;

/// Marker component: sort by `WorldTransform2D.position.y` within the entity's
/// sort layer. Under Acacia's `+Y up` convention, smaller y is "lower on
/// screen" and renders in front.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize, Component)]
pub struct YSort;

/// Marker component: sort by `position.x + position.y` (or a project-configured
/// projection) for isometric scenes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize, Component)]
pub struct IsometricSort;

/// Validation failure when configuring a [`ParallaxLayer`].
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, thiserror::Error)]
pub enum ParallaxLayerError {
    /// `scroll_factor` contains a non-finite component.
    #[error("parallax scroll_factor components must be finite")]
    ScrollFactorOutOfRange,
    /// `repeat_size` contains a non-finite or negative component.
    #[error("parallax repeat_size components must be finite and non-negative")]
    RepeatSizeOutOfRange,
    /// `autoscroll` contains a non-finite component.
    #[error("parallax autoscroll components must be finite")]
    AutoscrollOutOfRange,
    /// `clock` is empty, exceeds 64 UTF-8 bytes, or contains invalid characters or surrounding whitespace.
    #[error("parallax clock must be a valid non-empty clock name")]
    InvalidClock,
}

const fn default_parallax_scroll_factor() -> Vector2 {
    Vector2::ONE
}

/// 2D parallax scrolling, periodic view-filling repeat, and clock-driven
/// autoscroll for the [`SpriteRenderer`] on the same entity.
///
/// The parallax systems in [`crate::parallax`] compute a non-mutating sidecar
/// [`crate::parallax::ParallaxOffset`] of `camera_position * (1 - scroll_factor)`
/// plus any accumulated `autoscroll` phase:
/// - `1.0` (default) stays in its place in the world (no parallax).
/// - `0.0` stays in its place on the screen (pinned to the 2D camera).
/// - Values in `(0.0, 1.0)` scroll slower than the foreground as distant planes.
/// - Values above `1.0` scroll faster than the foreground as close planes.
///
/// When `repeat_size` is positive on an axis, `Camera2D` views automatically
/// wrap and duplicate the entity's sprite across the visible viewport (up to
/// [`crate::parallax::MAX_PARALLAX_COPIES`] copies centred on the sprite's
/// bounds). In `World3D` views there is no 2D camera viewport to tile across,
/// so a single copy is drawn; with both `repeat_size > 0` and non-zero
/// `autoscroll`, that copy drifts across one period and wraps back.
#[derive(
    Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize, Component, acacia_node::NodeComponent,
)]
#[node_component(
    key = "acacia.render2d.ParallaxLayer",
    icon = acacia_node::EditorIcons::SQUARE_2_STACK,
    category = Rendering,
    dimension = Requires2D
)]
#[component(enableable)]
pub struct ParallaxLayer {
    /// Camera scroll multiplier (`1.0` stays in its place in the world without
    /// parallax; `0.0` stays in its place on the screen).
    #[serde(default = "default_parallax_scroll_factor")]
    #[node_component(rename = "Scroll", group = crate::sort_serde::ParallaxScrollKeys)]
    pub(crate) scroll_factor: Vector2,
    /// Periodic repeat step in 2D world units (`0.0` disables repeating on that
    /// axis); under a pixel-snapped `Camera2D`, a period that is not a whole
    /// number of art pixels can leave a one-pixel gap or overlap between copies.
    #[serde(default)]
    #[node_component(rename = "RepeatSize", group = crate::sort_serde::ParallaxRepeatSizeKeys)]
    pub(crate) repeat_size: Vector2,
    #[serde(default)]
    #[node_component(rename = "Autoscroll", group = crate::sort_serde::ParallaxAutoscrollKeys)]
    pub(crate) autoscroll: Vector2,
    #[serde(default)]
    #[node_component(rename = "Clock", default = ClockId::GAME)]
    pub(crate) clock: ClockId,
}

impl Default for ParallaxLayer {
    fn default() -> Self {
        Self {
            scroll_factor: Vector2::ONE,
            repeat_size: Vector2::ZERO,
            autoscroll: Vector2::ZERO,
            clock: ClockId::GAME,
        }
    }
}

impl ParallaxLayer {
    /// Camera movement multiplier (`(1.0, 1.0)` stays in its place in the world,
    /// `(0.0, 0.0)` stays in its place on the screen).
    #[inline]
    pub const fn scroll_factor(&self) -> Vector2 {
        self.scroll_factor
    }

    /// Set the camera movement multiplier. Both components must be finite.
    pub fn set_scroll_factor(&mut self, factor: Vector2) -> Result<(), ParallaxLayerError> {
        let valid = crate::engine::check_set_scroll_factor(self, factor.to_glam())?;
        crate::engine::apply_set_scroll_factor(self, valid);
        Ok(())
    }

    /// Builder form of [`ParallaxLayer::set_scroll_factor`].
    pub fn with_scroll_factor(mut self, factor: Vector2) -> Result<Self, ParallaxLayerError> {
        self.set_scroll_factor(factor)?;
        Ok(self)
    }

    /// Periodic repeat step in 2D world units (`0.0` disables repeating on that
    /// axis).
    ///
    /// In `Camera2D` views, positive axes automatically emit enough copies to
    /// cover the camera viewport. Under a pixel-snapped `Camera2D`, a
    /// `repeat_size` that is not a whole number of art pixels can leave a
    /// one-pixel gap or overlap between adjacent copies. In `World3D` views
    /// only one copy is drawn; when combined with non-zero
    /// [`ParallaxLayer::autoscroll`], that copy drifts one repeat period and
    /// jumps back.
    #[inline]
    pub const fn repeat_size(&self) -> Vector2 {
        self.repeat_size
    }

    /// Set the periodic repeat step in 2D world units. Both components must be
    /// finite and `>= 0.0` (`0.0` disables repeating on that axis).
    pub fn set_repeat_size(&mut self, size: Vector2) -> Result<(), ParallaxLayerError> {
        let valid = crate::engine::check_set_repeat_size(self, size.to_glam())?;
        crate::engine::apply_set_repeat_size(self, valid);
        Ok(())
    }

    /// Builder form of [`ParallaxLayer::set_repeat_size`].
    pub fn with_repeat_size(mut self, size: Vector2) -> Result<Self, ParallaxLayerError> {
        self.set_repeat_size(size)?;
        Ok(self)
    }

    /// Continuous drift velocity in 2D world units per second.
    #[inline]
    pub const fn autoscroll(&self) -> Vector2 {
        self.autoscroll
    }

    /// Set the continuous drift velocity in 2D world units per second. Both
    /// components must be finite.
    pub fn set_autoscroll(&mut self, velocity: Vector2) -> Result<(), ParallaxLayerError> {
        let valid = crate::engine::check_set_autoscroll(self, velocity.to_glam())?;
        crate::engine::apply_set_autoscroll(self, valid);
        Ok(())
    }

    /// Builder form of [`ParallaxLayer::set_autoscroll`].
    pub fn with_autoscroll(mut self, velocity: Vector2) -> Result<Self, ParallaxLayerError> {
        self.set_autoscroll(velocity)?;
        Ok(self)
    }

    /// Name of the `Time` clock domain driving [`ParallaxLayer::autoscroll`]
    /// (`"game"` by default).
    #[inline]
    pub fn clock(&self) -> &str {
        self.clock.as_str()
    }

    /// Set the `Time` clock domain driving [`ParallaxLayer::autoscroll`].
    pub fn set_clock(&mut self, clock: &str) -> Result<(), ParallaxLayerError> {
        let valid = crate::engine::check_set_clock(self, clock)?;
        crate::engine::apply_set_clock(self, valid);
        Ok(())
    }

    /// Builder form of [`ParallaxLayer::set_clock`].
    pub fn with_clock(mut self, clock: &str) -> Result<Self, ParallaxLayerError> {
        self.set_clock(clock)?;
        Ok(self)
    }
}

/// Project-configured projection axis used by `IsometricSort` to derive
/// per-entity sort keys.
///
/// The default axis is `Vec2::new(1.0, 1.0)`, which makes the sort formula
/// `position.x + position.y` — matching the pinned 2D conventions.
///
/// The angle is authored on `AcaciaRenderer2DAsset`; [`apply_sort_settings`]
/// installs the derived projection resource when that renderer is applied.
#[derive(Debug, Clone, Copy)]
pub struct IsometricProjection {
    pub axis: Vec2,
}

impl Default for IsometricProjection {
    fn default() -> Self {
        Self { axis: Vec2::ONE }
    }
}

impl Resource for IsometricProjection {}

impl IsometricProjection {
    /// Build a projection axis from an angle measured in degrees from the
    /// horizontal axis. `axis = (cos θ, sin θ)`.
    pub fn from_angle_degrees(angle_deg: f32) -> Self {
        let rad = angle_deg.to_radians();
        Self {
            axis: Vec2::new(rad.cos(), rad.sin()),
        }
    }

    /// Project a 2D world position onto the iso axis. Returns the scalar
    /// "depth along iso" used as the sort key in `AcaciaSpritesFeature`.
    pub fn project(&self, position: Vec2) -> f32 {
        position.x * self.axis.x + position.y * self.axis.y
    }
}

/// The depth `entity` sorts by after its sort layer and order, as Unity's
/// transparency sort axis does: `-y` of `position` under [`YSort`], the
/// negated [`IsometricProjection`] under [`IsometricSort`], and `0`
/// otherwise. A larger depth draws later, so under `+Y` up the lower of
/// two `YSort` sprites draws in front.
///
/// `position` is the entity's transform before any parallax offset, so a
/// parallax layer keeps its order as the camera moves.
pub fn sort_depth(world: &World, entity: Entity, position: Vec2) -> f32 {
    let ysort = world.get_component::<YSort>(entity).is_some();
    let isometric = world.get_component::<IsometricSort>(entity).is_some();
    if !ysort && !isometric {
        return 0.0;
    }
    if ysort {
        if isometric {
            tracing::error!("entity has both YSort and IsometricSort; preferring YSort");
        }
        return -position.y;
    }
    let projection = world
        .get_resource::<IsometricProjection>()
        .map(|projection| *projection)
        .unwrap_or_default();
    -projection.project(position)
}

/// The 2D pass's sort key for one sprite drawn from `atlas`: its sort layer
/// and order, the [`sort_depth`] of `position`, whether it draws
/// translucent, then `atlas_index`. The renderer orders its sprite draws by
/// this key and editor picking orders its hits by it, so both agree on
/// which sprite is on top.
pub fn sprite_sort_key(
    world: &World,
    entity: Entity,
    renderer: &SpriteRenderer,
    position: Vec2,
    atlas: &TextureAtlas,
    atlas_index: u32,
) -> u128 {
    if let Some(grouped) = crate::sorting_group::grouped_sprite_sort_key(world, entity, renderer, position) {
        return grouped;
    }
    let translucent = matches!(
        atlas.alpha_mode,
        SpriteAlphaEncoding::Premultiplied | SpriteAlphaEncoding::Straight
    ) && (renderer.color.a() < 1.0 - f32::EPSILON);
    encode(
        renderer.sort_layer,
        translucent,
        renderer.sort_order,
        sort_depth(world, entity, position),
        atlas_index,
        0, // tag reserved
    )
}

/// The schema of a 2D renderer's settings: isometric projection angle,
/// project-wide pixels per world unit, and default pixel-perfect snap mode and
/// upscale filter.
pub(crate) fn renderer_settings_schema() -> SettingSchema {
    SettingSchema::new(
        "acacia.render.renderer2d".to_owned(),
        vec![
            f32_field("isometric_angle", 45.0, Some(0.0), Some(90.0)),
            f32_field(
                "pixels_per_unit",
                crate::units::DEFAULT_PIXELS_PER_UNIT,
                Some(f32::MIN_POSITIVE),
                None,
            ),
            enum_field("pixel_snap_mode", 0, &["None", "Transform", "Vertex"]),
            enum_field("upscale_filter", 0, &["Nearest", "SharpBilinear", "Linear"]),
        ],
    )
    .expect("2D renderer settings schema")
}

/// Apply the 2D renderer settings of `config`: the isometric projection angle,
/// project-wide `PixelsPerUnit`, and default `PixelSnapMode` /
/// `PixelUpscaleFilter` it sets. Settings left unset keep the world's existing
/// resources unchanged.
pub fn apply_sort_settings(world: &mut World, config: &AcaciaRendererConfig) {
    let settings = settings_block(&std::sync::Arc::new(renderer_settings_schema()), &config.settings);
    let settings = match settings {
        Ok(settings) => settings,
        Err(error) => {
            tracing::error!("2D renderer sort settings: {error}");
            return;
        }
    };
    if settings.get("isometric_angle").is_ok_and(|value| value.overrides) {
        match setting_f32(&settings, "isometric_angle") {
            Ok(angle) => world.insert_resource(IsometricProjection::from_angle_degrees(angle)),
            Err(error) => tracing::error!("2D renderer sort settings: {error}"),
        }
    }
    if settings.get("pixels_per_unit").is_ok_and(|value| value.overrides) {
        match setting_f32(&settings, "pixels_per_unit") {
            Ok(ppu) => match crate::units::PixelsPerUnit::try_new(ppu) {
                Some(next) => {
                    if world
                        .get_resource::<crate::units::PixelsPerUnit>()
                        .is_none_or(|current| *current != next)
                    {
                        world.insert_resource(next);
                    }
                }
                None => tracing::error!("2D renderer sort settings: invalid pixels_per_unit {ppu}"),
            },
            Err(error) => tracing::error!("2D renderer sort settings: {error}"),
        }
    }
    let snap_override = if settings.get("pixel_snap_mode").is_ok_and(|value| value.overrides) {
        match setting_enum(&settings, "pixel_snap_mode") {
            Ok(raw) => match u8::try_from(raw).ok().and_then(pixel_snap_mode_from_raw) {
                Some(mode) => Some(mode),
                None => {
                    tracing::error!("2D renderer sort settings: invalid pixel_snap_mode {raw}");
                    None
                }
            },
            Err(error) => {
                tracing::error!("2D renderer sort settings: {error}");
                None
            }
        }
    } else {
        None
    };
    let filter_override = if settings.get("upscale_filter").is_ok_and(|value| value.overrides) {
        match setting_enum(&settings, "upscale_filter") {
            Ok(raw) => match u8::try_from(raw).ok().and_then(upscale_filter_from_raw) {
                Some(filter) => Some(filter),
                None => {
                    tracing::error!("2D renderer sort settings: invalid upscale_filter {raw}");
                    None
                }
            },
            Err(error) => {
                tracing::error!("2D renderer sort settings: {error}");
                None
            }
        }
    } else {
        None
    };
    if snap_override.is_some() || filter_override.is_some() {
        let current = world.get_resource::<PixelPerfectDefaults>().as_deref().copied();
        let mut next = current.unwrap_or_default();
        if let Some(mode) = snap_override {
            next.pixel_snap_mode = mode;
        }
        if let Some(filter) = filter_override {
            next.upscale_filter = filter;
        }
        if current != Some(next) {
            world.insert_resource(next);
        }
    }
}

#[cfg(test)]
#[path = "tests/sort/mod.rs"]
mod tests;
