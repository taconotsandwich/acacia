//! Sort-related marker components and the project-level sort layer list.
//!
//! The sprite batcher derives sort keys from these markers, and the parallax
//! system (`parallax.rs`) turns `ParallaxLayer` into a `ParallaxOffset` that
//! the sprite feature applies when it emits instances.

use acacia_core::{Entity, Resource};
use acacia_ecs::{Component, World};
use acacia_render::PipelineConfig;
use glam::Vec2;

use crate::renderer::SpriteRenderer;
use crate::sort_key::encode;
use crate::sprite_asset::{AlphaMode, TextureAtlas};

/// Marker component: sort by `GlobalTransform2D.position.y` within the entity's
/// sort layer. Under Acacia's `+Y up` convention, smaller y is "lower on
/// screen" and renders in front.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize, Component,
)]
pub struct YSort;

/// Marker component: sort by `position.x + position.y` (or a project-configured
/// projection) for isometric scenes.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize, Component,
)]
pub struct IsometricSort;

/// Parallax scrolling: the `PreRender` system in `2d/sprite` offsets the
/// entity's `GlobalTransform2D.position` by `(camera_position * scroll_factor)`
/// to simulate depth via differential scroll speeds.
///
/// This first-slice implementation only differentially scrolls the layer; it
/// does not yet tile/wrap when the camera leaves the layer's authored bounds.
/// A `repeat` field will return alongside the wrap-mode and instance-
/// duplication logic in a later slice.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    serde::Serialize,
    serde::Deserialize,
    Component,
    acacia_node::NodeComponent,
)]
#[node_component(
    key = "acacia.render2d.ParallaxLayer",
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

/// Project-wide ordered list of sort layer names. Index 0 maps to the first
/// name; sprites store a `sort_layer: u8` that indexes this list.
///
/// Default: `["Default", "UI"]` (matches the pinned 2D conventions).
#[derive(Debug, Clone)]
pub struct SortLayers(pub Vec<String>);

impl SortLayers {
    /// Return the project defaults.
    pub fn defaults() -> Self {
        Self(vec!["Default".to_string(), "UI".to_string()])
    }

    /// Look up the layer name for a given index. Returns `None` if the index
    /// is out of range.
    pub fn name(&self, index: u8) -> Option<&str> {
        self.0.get(index as usize).map(String::as_str)
    }

    /// Primary name → index lookup. Returns `None` if `name` is not configured.
    pub fn index_of(&self, name: &str) -> Option<u8> {
        self.0
            .iter()
            .position(|n| n == name)
            .and_then(|i| u8::try_from(i).ok())
    }

    /// Name → index lookup that returns an explicit error on miss. Use this
    /// when the caller wants compile-time `?` propagation rather than silent
    /// fallback.
    pub fn try_index_of(&self, name: &str) -> Result<u8, UnknownSortLayer> {
        self.index_of(name).ok_or_else(|| UnknownSortLayer {
            name: name.to_string(),
        })
    }

    /// Name → index lookup with silent-fallback opt-in: on miss, logs an
    /// error and returns `0` (the `Default` layer). Use this when the caller
    /// explicitly wants miss-tolerance; the typo-silently-routes-to-zero
    /// behavior is now opt-in, not default.
    pub fn lookup_or_warn(&self, name: &str) -> u8 {
        match self.index_of(name) {
            Some(i) => i,
            None => {
                tracing::error!(
                    layer = name,
                    "SortLayers::lookup_or_warn: unknown layer name; falling back to layer 0"
                );
                0
            }
        }
    }

    /// Number of configured layers.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// Error returned by `SortLayers::try_index_of` when the requested name is
/// not in the configured layer list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownSortLayer {
    pub name: String,
}

impl std::fmt::Display for UnknownSortLayer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "unknown sort layer: '{}'", self.name)
    }
}

impl std::error::Error for UnknownSortLayer {}

impl Default for SortLayers {
    fn default() -> Self {
        Self::defaults()
    }
}

impl Resource for SortLayers {}

/// Project-configured projection axis used by `IsometricSort` to derive
/// per-entity sort keys.
///
/// The default axis is `Vec2::new(1.0, 1.0)`, which makes the sort formula
/// `position.x + position.y` — matching the pinned 2D conventions.
///
/// The angle is authored on `AcaciaRendererAsset2D`; [`apply_sort_settings`]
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
    /// "depth along iso" used as the sort key in `RenderFeature2D`.
    pub fn project(&self, position: Vec2) -> f32 {
        position.x * self.axis.x + position.y * self.axis.y
    }
}

/// Project-configured scale applied to the world-space depth of `YSort` /
/// `IsometricSort` entities (see [`sort_depth`]).
///
/// Authored as `y_sort_scale` on `AcaciaRendererAsset2D` and installed by
/// [`apply_sort_settings`] when that renderer is applied.
#[derive(Debug, Clone, Copy)]
pub struct YSortScale(pub f32);

impl Default for YSortScale {
    fn default() -> Self {
        Self(1.0)
    }
}

impl Resource for YSortScale {}

/// The depth `entity` sorts by after its sort layer and order, as Unity's
/// transparency sort axis does: `-y` of `position` under [`YSort`], the
/// negated [`IsometricProjection`] under [`IsometricSort`], each times
/// [`YSortScale`], and `0` otherwise. A larger depth draws later, so under
/// `+Y` up the lower of two `YSort` sprites draws in front.
///
/// `position` is the entity's transform before any parallax offset, so a
/// parallax layer keeps its order as the camera moves.
pub fn sort_depth(world: &World, entity: Entity, position: Vec2) -> f32 {
    let ysort = world.get_component::<YSort>(entity).is_some();
    let isometric = world.get_component::<IsometricSort>(entity).is_some();
    if !ysort && !isometric {
        return 0.0;
    }
    let scale = world
        .get_resource::<YSortScale>()
        .map(|scale| *scale)
        .unwrap_or_default()
        .0;
    if ysort {
        if isometric {
            tracing::error!("entity has both YSort and IsometricSort; preferring YSort");
        }
        return -position.y * scale;
    }
    let projection = world
        .get_resource::<IsometricProjection>()
        .map(|projection| *projection)
        .unwrap_or_default();
    -projection.project(position) * scale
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
        AlphaMode::Premultiplied | AlphaMode::Straight
    ) && (renderer.color[3] < 1.0 - f32::EPSILON);
    encode(
        renderer.sort_layer,
        translucent,
        renderer.order_in_layer,
        sort_depth(world, entity, position),
        atlas_index,
        0, // tag reserved
    )
}

/// Apply the sort settings carried by a compiled 2D renderer asset.
pub fn apply_sort_settings(world: &mut World, config: &PipelineConfig) {
    if let Some(scale) = config.y_sort_scale {
        world.insert_resource(YSortScale(scale));
    }
    if let Some(angle) = config.isometric_angle {
        world.insert_resource(IsometricProjection::from_angle_degrees(angle));
    }
}

#[cfg(test)]
#[path = "tests/sort/mod.rs"]
mod tests;
