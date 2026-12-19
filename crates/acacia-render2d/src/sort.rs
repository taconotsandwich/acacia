//! Sort-related marker components and sprite sort-key derivation.
//!
//! The sprite batcher derives sort keys from these markers, and the parallax
//! system (`parallax.rs`) turns `ParallaxLayer` into a `ParallaxOffset` that
//! the sprite feature applies when it emits instances.

use acacia_core::{Entity, Resource, SettingSchema};
use acacia_ecs::{Component, World};
use acacia_render::AcaciaRendererConfig;
use acacia_render::config::settings::{f32_field, setting_f32, settings_block};
use glam::Vec2;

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

/// Parallax scrolling: the `PreRender` system in `2d/sprite` offsets the
/// entity's `WorldTransform2D.position` by `(camera_position * scroll_factor)`
/// to simulate depth via differential scroll speeds.
///
/// This first-slice implementation only differentially scrolls the layer; it
/// does not yet tile/wrap when the camera leaves the layer's authored bounds.
/// A `repeat` field will return alongside the wrap-mode and instance-
/// duplication logic in a later slice.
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
    /// Multiplier on camera movement. `1.0` moves with the camera (no
    /// parallax); `0.0` is fixed (background card); `< 1.0` appears farther
    /// (background); `> 1.0` appears closer (foreground foliage).
    #[node_component(rename = "Scroll", group = crate::sort_serde::ParallaxScrollKeys)]
    pub scroll_factor: Vec2,
}

impl Default for ParallaxLayer {
    fn default() -> Self {
        Self {
            scroll_factor: Vec2::ONE,
        }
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
    let translucent = matches!(
        atlas.alpha_mode,
        SpriteAlphaEncoding::Premultiplied | SpriteAlphaEncoding::Straight
    ) && (renderer.color.a < 1.0 - f32::EPSILON);
    encode(
        renderer.sort_layer,
        translucent,
        renderer.order_in_layer,
        sort_depth(world, entity, position),
        atlas_index,
        0, // tag reserved
    )
}

/// The schema of a 2D renderer's settings: the angle of its isometric
/// projection, in degrees from the x axis.
pub(crate) fn renderer_settings_schema() -> SettingSchema {
    SettingSchema::new(
        "AcaciaRenderer2DAsset".to_owned(),
        vec![f32_field("isometric_angle", 45.0, Some(0.0), Some(90.0))],
    )
    .expect("2D renderer settings schema")
}

/// Apply the sort settings of `config`, a 2D renderer: the isometric
/// projection of the angle it sets. A renderer that sets none leaves the
/// world's projection as it is.
pub fn apply_sort_settings(world: &mut World, config: &AcaciaRendererConfig) {
    let settings = settings_block(&std::sync::Arc::new(renderer_settings_schema()), &config.settings);
    let angle = settings.and_then(|settings| {
        let set = settings.get("isometric_angle").is_ok_and(|value| value.overrides);
        Ok(if set {
            Some(setting_f32(&settings, "isometric_angle")?)
        } else {
            None
        })
    });
    match angle {
        Ok(Some(angle)) => world.insert_resource(IsometricProjection::from_angle_degrees(angle)),
        Ok(None) => {}
        Err(error) => tracing::error!("2D renderer sort settings: {error}"),
    }
}

#[cfg(test)]
#[path = "tests/sort/mod.rs"]
mod tests;
