//! 2D lighting component types.
//!
//! Color is encoded in sRGB with no alpha, as on the 3D lights: the accessors
//! move the channels of a `Color` as they are, and the light upload decodes
//! them to linear light. Intensity is a linear multiplier with no unit implied
//! — games that want physically-based units should scale by the camera exposure
//! in a post-pass.

use acacia_app::SortLayer;
use acacia_core::{Color, TextureRef};
use acacia_ecs::Component;
use glam::{Vec2, Vec3};

use crate::engine;
use crate::error::Light2DError;

const DEFAULT_SPOT_INNER_ANGLE: f32 = 0.3491;
const DEFAULT_SPOT_OUTER_ANGLE: f32 = std::f32::consts::FRAC_PI_6;

const fn default_casts_shadows() -> bool {
    true
}

const fn default_shadow_strength() -> f32 {
    1.0
}

const fn default_spot_inner_angle() -> f32 {
    DEFAULT_SPOT_INNER_ANGLE
}

const fn default_spot_outer_angle() -> f32 {
    DEFAULT_SPOT_OUTER_ANGLE
}

/// Emits light in all directions from a single 2D point.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, Component, acacia_node::NodeComponent)]
#[node_component(
    key = "acacia.render2d.PointLight2D",
    icon = acacia_node::EditorIcons::LIGHT_BULB,
    category = Rendering,
    dimension = Requires2D
)]
#[component(enableable)]
pub struct PointLight2D {
    #[node_component(rename = "Color", group = crate::node_descriptors::lights::LightColorKeys)]
    pub(crate) color: Vec3,
    #[node_component(rename = "Intensity", default = 1.0)]
    pub(crate) intensity: f32,
    /// Attenuation cutoff distance in world units.
    #[node_component(rename = "Radius", default = 5.0)]
    pub(crate) radius: f32,
    /// Falloff exponent: 1.0 = linear, 2.0 = quadratic.
    #[node_component(rename = "Falloff", default = 1.0)]
    pub(crate) falloff: f32,
    /// Discrete attenuation band count: 0 = continuous smooth falloff,
    /// >= 1 = quantized into N discrete bands.
    #[serde(default)]
    #[node_component(rename = "FalloffBands", default = 0)]
    pub(crate) falloff_bands: u32,
    /// Ordered 4x4 Bayer dithering strength across band transitions (0..=1).
    #[serde(default)]
    #[node_component(rename = "Dither", default = 0.0)]
    pub(crate) dither: f32,
    /// Whether this light casts 2D shadows and takes one of the 16 shadow-map
    /// slots shared by point and spot lights. Turning this off frees the slot
    /// for other 2D lights.
    #[serde(default = "default_casts_shadows")]
    #[node_component(rename = "CastsShadows", default = true)]
    pub(crate) casts_shadows: bool,
    /// Shadow occlusion strength in 0..=1 (0 = no darkening, 1 = full shadow).
    /// Setting strength to 0 keeps the light's shadow-map slot so fading does
    /// not drop or reshuffle slots; set `casts_shadows` to `false` to free it.
    #[serde(default = "default_shadow_strength")]
    #[node_component(rename = "ShadowStrength", default = 1.0)]
    pub(crate) shadow_strength: f32,
    /// Angular shadow edge softness in 0..=1 (not a size in pixels or world
    /// units). The penumbra widens with distance from the light: 0 uses the
    /// single-sample hard edge and 1 is the widest, about 8 degrees to each
    /// side.
    #[serde(default)]
    #[node_component(rename = "ShadowSoftness", default = 0.0)]
    pub(crate) shadow_softness: f32,
    /// Sort layers this light affects. Empty lights every sort layer.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[node_component(
        rename = "TargetSortLayers",
        group = crate::node_descriptors::lights::TargetSortLayersField
    )]
    pub(crate) target_sort_layers: Vec<SortLayer>,
    /// Texture that shapes the light, or the nil reference for none.
    #[serde(skip)]
    #[node_component(rename = "Cookie", group = crate::node_descriptors::lights::LightCookieField)]
    pub(crate) cookie: TextureRef,
}

impl Default for PointLight2D {
    fn default() -> Self {
        Self {
            color: Vec3::ONE,
            intensity: 1.0,
            radius: 5.0,
            falloff: 1.0,
            falloff_bands: 0,
            dither: 0.0,
            casts_shadows: true,
            shadow_strength: 1.0,
            shadow_softness: 0.0,
            target_sort_layers: Vec::new(),
            cookie: TextureRef::nil(),
        }
    }
}

impl PointLight2D {
    /// The color, encoded in sRGB; alpha reads 1.
    pub fn color(&self) -> Color {
        Color::new(self.color.x, self.color.y, self.color.z, 1.0)
    }

    /// Set the color; its alpha is ignored. Refuses a channel outside 0 to 1.
    pub fn set_color(&mut self, color: Color) -> Result<(), Light2DError> {
        let color = engine::check_set_point_light_2d_color(self, color)?;
        engine::apply_set_point_light_2d_color(self, color);
        Ok(())
    }

    /// This light with the given color.
    pub fn with_color(mut self, color: Color) -> Result<Self, Light2DError> {
        self.set_color(color)?;
        Ok(self)
    }

    pub fn intensity(&self) -> f32 {
        self.intensity
    }

    /// Set the intensity. Refuses a negative or non-finite value.
    pub fn set_intensity(&mut self, intensity: f32) -> Result<(), Light2DError> {
        let intensity = engine::check_set_point_light_2d_intensity(self, intensity)?;
        engine::apply_set_point_light_2d_intensity(self, intensity);
        Ok(())
    }

    /// This light with the given intensity.
    pub fn with_intensity(mut self, intensity: f32) -> Result<Self, Light2DError> {
        self.set_intensity(intensity)?;
        Ok(self)
    }

    pub fn radius(&self) -> f32 {
        self.radius
    }

    /// Set the radius in world units. Refuses anything but a finite value
    /// above 0.
    pub fn set_radius(&mut self, radius: f32) -> Result<(), Light2DError> {
        let radius = engine::check_set_point_light_2d_radius(self, radius)?;
        engine::apply_set_point_light_2d_radius(self, radius);
        Ok(())
    }

    /// This light with the given radius.
    pub fn with_radius(mut self, radius: f32) -> Result<Self, Light2DError> {
        self.set_radius(radius)?;
        Ok(self)
    }

    pub fn falloff(&self) -> f32 {
        self.falloff
    }

    /// Set the falloff exponent. Refuses anything but a finite value above 0.
    pub fn set_falloff(&mut self, falloff: f32) -> Result<(), Light2DError> {
        let falloff = engine::check_set_point_light_2d_falloff(self, falloff)?;
        engine::apply_set_point_light_2d_falloff(self, falloff);
        Ok(())
    }

    /// This light with the given falloff.
    pub fn with_falloff(mut self, falloff: f32) -> Result<Self, Light2DError> {
        self.set_falloff(falloff)?;
        Ok(self)
    }

    pub fn falloff_bands(&self) -> u32 {
        self.falloff_bands
    }

    /// Set the number of discrete attenuation bands (0 = continuous falloff).
    pub fn set_falloff_bands(&mut self, falloff_bands: u32) {
        let falloff_bands = engine::check_set_point_light_2d_falloff_bands(self, falloff_bands);
        engine::apply_set_point_light_2d_falloff_bands(self, falloff_bands);
    }

    /// This light with the given discrete attenuation band count.
    #[must_use]
    pub fn with_falloff_bands(mut self, falloff_bands: u32) -> Self {
        self.set_falloff_bands(falloff_bands);
        self
    }

    pub fn dither(&self) -> f32 {
        self.dither
    }

    /// Set the 4x4 ordered dithering strength across band transitions. Refuses
    /// a value outside 0 to 1 or non-finite.
    pub fn set_dither(&mut self, dither: f32) -> Result<(), Light2DError> {
        let dither = engine::check_set_point_light_2d_dither(self, dither)?;
        engine::apply_set_point_light_2d_dither(self, dither);
        Ok(())
    }

    /// This light with the given 4x4 ordered dithering strength.
    pub fn with_dither(mut self, dither: f32) -> Result<Self, Light2DError> {
        self.set_dither(dither)?;
        Ok(self)
    }

    /// Whether this light casts 2D shadows and takes one of the 16 shadow-map
    /// slots shared by point and spot lights. Turning this off frees the slot
    /// for other 2D lights.
    pub fn casts_shadows(&self) -> bool {
        self.casts_shadows
    }

    /// Set whether this light casts 2D shadows. Point and spot lights share
    /// the 16 shadow-map slots; turning this off frees the slot for other 2D
    /// lights.
    pub fn set_casts_shadows(&mut self, casts_shadows: bool) {
        let casts_shadows = engine::check_set_point_light_2d_casts_shadows(self, casts_shadows);
        engine::apply_set_point_light_2d_casts_shadows(self, casts_shadows);
    }

    /// This light with shadow casting enabled or disabled.
    #[must_use]
    pub fn with_casts_shadows(mut self, casts_shadows: bool) -> Self {
        self.set_casts_shadows(casts_shadows);
        self
    }

    /// Shadow occlusion strength in 0..=1 (0 = no darkening, 1 = full shadow).
    /// Strength 0 keeps the light's shadow-map slot; turn `casts_shadows` off
    /// to free it.
    pub fn shadow_strength(&self) -> f32 {
        self.shadow_strength
    }

    /// Set the shadow occlusion strength in 0..=1. Strength 0 keeps the
    /// light's shadow-map slot; turn `casts_shadows` off to free it. Refuses a
    /// value outside 0 to 1 or non-finite.
    pub fn set_shadow_strength(&mut self, shadow_strength: f32) -> Result<(), Light2DError> {
        let shadow_strength = engine::check_set_point_light_2d_shadow_strength(self, shadow_strength)?;
        engine::apply_set_point_light_2d_shadow_strength(self, shadow_strength);
        Ok(())
    }

    /// This light with the given shadow occlusion strength.
    pub fn with_shadow_strength(mut self, shadow_strength: f32) -> Result<Self, Light2DError> {
        self.set_shadow_strength(shadow_strength)?;
        Ok(self)
    }

    /// Angular shadow edge softness in 0..=1 (not a size in pixels or world
    /// units). The edge widens with distance from the light: 0 is the hard
    /// single-sample edge and 1 is the widest, about 8 degrees to each side.
    pub fn shadow_softness(&self) -> f32 {
        self.shadow_softness
    }

    /// Set the angular shadow edge softness in 0..=1 (not a size in pixels or
    /// world units). The edge widens with distance from the light: 0 is the
    /// hard edge and 1 is the widest, about 8 degrees to each side. Refuses a
    /// value outside 0 to 1 or non-finite.
    pub fn set_shadow_softness(&mut self, shadow_softness: f32) -> Result<(), Light2DError> {
        let shadow_softness = engine::check_set_point_light_2d_shadow_softness(self, shadow_softness)?;
        engine::apply_set_point_light_2d_shadow_softness(self, shadow_softness);
        Ok(())
    }

    /// This light with the given angular shadow edge softness.
    pub fn with_shadow_softness(mut self, shadow_softness: f32) -> Result<Self, Light2DError> {
        self.set_shadow_softness(shadow_softness)?;
        Ok(self)
    }

    /// Sort layers this light affects, stored sorted by ascending index and
    /// deduplicated. An empty slice lights every sort layer.
    ///
    /// Custom sprite shaders mask the lit normal/layer attachment, so their
    /// pixels keep the sort layer of any lit pixel drawn beneath them and
    /// fall back to sort layer 0 only over empty background.
    pub fn target_sort_layers(&self) -> &[SortLayer] {
        &self.target_sort_layers
    }

    /// Restrict this light to the given sort layers (or every layer when
    /// empty). Layers are stored sorted by ascending index and deduplicated.
    ///
    /// Custom sprite shaders mask the lit normal/layer attachment, so their
    /// pixels keep the sort layer of any lit pixel drawn beneath them and
    /// fall back to sort layer 0 only over empty background.
    pub fn set_target_sort_layers(&mut self, layers: Vec<SortLayer>) {
        let layers = engine::check_set_point_light_2d_target_sort_layers(self, layers);
        engine::apply_set_point_light_2d_target_sort_layers(self, layers);
    }

    /// This light restricted to the given sort layers (or every layer when
    /// empty).
    ///
    /// Custom sprite shaders mask the lit normal/layer attachment, so their
    /// pixels keep the sort layer of any lit pixel drawn beneath them and
    /// fall back to sort layer 0 only over empty background.
    #[must_use]
    pub fn with_target_sort_layers(mut self, layers: Vec<SortLayer>) -> Self {
        self.set_target_sort_layers(layers);
        self
    }

    /// The texture that shapes this light, or the nil reference for none.
    pub fn cookie(&self) -> TextureRef {
        self.cookie
    }

    /// Set the texture that shapes this light. Its color times its alpha
    /// scales the light over the square the radius spans around the light,
    /// and the square turns with the node. The nil reference clears it. Any
    /// reference is taken: one that names no live texture shapes nothing.
    pub fn set_cookie(&mut self, cookie: TextureRef) {
        engine::apply_set_point_light_2d_cookie(self, cookie);
    }

    /// This light with the given cookie texture.
    #[must_use]
    pub fn with_cookie(mut self, cookie: TextureRef) -> Self {
        self.set_cookie(cookie);
        self
    }
}

/// Emits light in a 2D cone from a single point.
///
/// The cone aims along the entity's `WorldTransform2D::right()` direction
/// (the local `+X` axis at rotation `0`). Only the world rotation aims the
/// light; negative scale does not mirror its direction.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, Component, acacia_node::NodeComponent)]
#[node_component(
    key = "acacia.render2d.SpotLight2D",
    icon = acacia_node::EditorIcons::LIGHT_BULB,
    category = Rendering,
    dimension = Requires2D
)]
#[component(enableable)]
pub struct SpotLight2D {
    #[node_component(rename = "Color", group = crate::node_descriptors::lights::LightColorKeys)]
    pub(crate) color: Vec3,
    #[node_component(rename = "Intensity", default = 1.0)]
    pub(crate) intensity: f32,
    /// Attenuation cutoff distance in world units.
    #[node_component(rename = "Radius", default = 5.0)]
    pub(crate) radius: f32,
    /// Falloff exponent: 1.0 = linear, 2.0 = quadratic.
    #[node_component(rename = "Falloff", default = 1.0)]
    pub(crate) falloff: f32,
    /// Inner cone half-angle in radians (0..=PI, <= `outer_angle`), measured
    /// from the facing axis (`WorldTransform2D::right()`, local `+X`) to the
    /// cone edge so PI/6 is a cone 60 degrees wide. Full intensity inside this
    /// cone.
    #[serde(default = "default_spot_inner_angle")]
    #[node_component(
        rename = "InnerAngle",
        default = DEFAULT_SPOT_INNER_ANGLE,
        tooltip = "Inner cone half-angle in radians (0..=PI), measured from the facing axis (+X) \
                   to the edge; an angle of PI/6 is a cone 60 degrees wide."
    )]
    pub(crate) inner_angle: f32,
    /// Outer cone half-angle in radians (0..=PI, >= `inner_angle`), measured
    /// from the facing axis (`WorldTransform2D::right()`, local `+X`) to the
    /// cone edge so PI/6 is a cone 60 degrees wide. Light reaches zero at this
    /// angle.
    #[serde(default = "default_spot_outer_angle")]
    #[node_component(
        rename = "OuterAngle",
        default = DEFAULT_SPOT_OUTER_ANGLE,
        tooltip = "Outer cone half-angle in radians (0..=PI), measured from the facing axis (+X) \
                   to the edge; an outer angle of PI/6 is a cone 60 degrees wide."
    )]
    pub(crate) outer_angle: f32,
    /// Discrete attenuation band count: 0 = continuous smooth falloff,
    /// >= 1 = quantized into N discrete bands.
    #[serde(default)]
    #[node_component(rename = "FalloffBands", default = 0)]
    pub(crate) falloff_bands: u32,
    /// Ordered 4x4 Bayer dithering strength across band transitions (0..=1).
    #[serde(default)]
    #[node_component(rename = "Dither", default = 0.0)]
    pub(crate) dither: f32,
    /// Whether this light casts 2D shadows and takes one of the 16 shadow-map
    /// slots shared by point and spot lights. Turning this off frees the slot
    /// for other 2D lights.
    #[serde(default = "default_casts_shadows")]
    #[node_component(rename = "CastsShadows", default = true)]
    pub(crate) casts_shadows: bool,
    /// Shadow occlusion strength in 0..=1 (0 = no darkening, 1 = full shadow).
    /// Setting strength to 0 keeps the light's shadow-map slot so fading does
    /// not drop or reshuffle slots; set `casts_shadows` to `false` to free it.
    #[serde(default = "default_shadow_strength")]
    #[node_component(rename = "ShadowStrength", default = 1.0)]
    pub(crate) shadow_strength: f32,
    /// Angular shadow edge softness in 0..=1 (not a size in pixels or world
    /// units). The penumbra widens with distance from the light: 0 uses the
    /// single-sample hard edge and 1 is the widest, about 8 degrees to each
    /// side.
    #[serde(default)]
    #[node_component(rename = "ShadowSoftness", default = 0.0)]
    pub(crate) shadow_softness: f32,
    /// Sort layers this light affects. Empty lights every sort layer.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[node_component(
        rename = "TargetSortLayers",
        group = crate::node_descriptors::lights::TargetSortLayersField
    )]
    pub(crate) target_sort_layers: Vec<SortLayer>,
    /// Texture that shapes the light, or the nil reference for none.
    #[serde(skip)]
    #[node_component(rename = "Cookie", group = crate::node_descriptors::lights::LightCookieField)]
    pub(crate) cookie: TextureRef,
}

impl Default for SpotLight2D {
    fn default() -> Self {
        Self {
            color: Vec3::ONE,
            intensity: 1.0,
            radius: 5.0,
            falloff: 1.0,
            inner_angle: DEFAULT_SPOT_INNER_ANGLE,
            outer_angle: DEFAULT_SPOT_OUTER_ANGLE,
            falloff_bands: 0,
            dither: 0.0,
            casts_shadows: true,
            shadow_strength: 1.0,
            shadow_softness: 0.0,
            target_sort_layers: Vec::new(),
            cookie: TextureRef::nil(),
        }
    }
}

impl SpotLight2D {
    /// The color, encoded in sRGB; alpha reads 1.
    pub fn color(&self) -> Color {
        Color::new(self.color.x, self.color.y, self.color.z, 1.0)
    }

    /// Set the color; its alpha is ignored. Refuses a channel outside 0 to 1.
    pub fn set_color(&mut self, color: Color) -> Result<(), Light2DError> {
        let color = engine::check_set_spot_light_2d_color(self, color)?;
        engine::apply_set_spot_light_2d_color(self, color);
        Ok(())
    }

    /// This light with the given color.
    pub fn with_color(mut self, color: Color) -> Result<Self, Light2DError> {
        self.set_color(color)?;
        Ok(self)
    }

    pub fn intensity(&self) -> f32 {
        self.intensity
    }

    /// Set the intensity. Refuses a negative or non-finite value.
    pub fn set_intensity(&mut self, intensity: f32) -> Result<(), Light2DError> {
        let intensity = engine::check_set_spot_light_2d_intensity(self, intensity)?;
        engine::apply_set_spot_light_2d_intensity(self, intensity);
        Ok(())
    }

    /// This light with the given intensity.
    pub fn with_intensity(mut self, intensity: f32) -> Result<Self, Light2DError> {
        self.set_intensity(intensity)?;
        Ok(self)
    }

    pub fn radius(&self) -> f32 {
        self.radius
    }

    /// Set the radius in world units. Refuses anything but a finite value
    /// above 0.
    pub fn set_radius(&mut self, radius: f32) -> Result<(), Light2DError> {
        let radius = engine::check_set_spot_light_2d_radius(self, radius)?;
        engine::apply_set_spot_light_2d_radius(self, radius);
        Ok(())
    }

    /// This light with the given radius.
    pub fn with_radius(mut self, radius: f32) -> Result<Self, Light2DError> {
        self.set_radius(radius)?;
        Ok(self)
    }

    pub fn falloff(&self) -> f32 {
        self.falloff
    }

    /// Set the falloff exponent. Refuses anything but a finite value above 0.
    pub fn set_falloff(&mut self, falloff: f32) -> Result<(), Light2DError> {
        let falloff = engine::check_set_spot_light_2d_falloff(self, falloff)?;
        engine::apply_set_spot_light_2d_falloff(self, falloff);
        Ok(())
    }

    /// This light with the given falloff.
    pub fn with_falloff(mut self, falloff: f32) -> Result<Self, Light2DError> {
        self.set_falloff(falloff)?;
        Ok(self)
    }

    /// Inner cone half-angle in radians (0..=PI), measured from the facing
    /// axis (`WorldTransform2D::right()`, local `+X`) to the cone edge so
    /// PI/6 is a cone 60 degrees wide.
    pub fn inner_angle(&self) -> f32 {
        self.inner_angle
    }

    /// Set the inner cone half-angle in radians (measured from the facing
    /// axis `+X` to the cone edge, so PI/6 is a cone 60 degrees wide).
    /// Refuses a value outside `0..=PI`, non-finite, or above `outer_angle`.
    pub fn set_inner_angle(&mut self, inner_angle: f32) -> Result<(), Light2DError> {
        let inner_angle = engine::check_set_spot_light_2d_inner_angle(self, inner_angle)?;
        engine::apply_set_spot_light_2d_inner_angle(self, inner_angle);
        Ok(())
    }

    /// This light with the given inner cone half-angle in radians.
    pub fn with_inner_angle(mut self, inner_angle: f32) -> Result<Self, Light2DError> {
        self.set_inner_angle(inner_angle)?;
        Ok(self)
    }

    /// Outer cone half-angle in radians (0..=PI), measured from the facing
    /// axis (`WorldTransform2D::right()`, local `+X`) to the cone edge so an
    /// outer angle of PI/6 is a cone 60 degrees wide.
    pub fn outer_angle(&self) -> f32 {
        self.outer_angle
    }

    /// Set the outer cone half-angle in radians (measured from the facing
    /// axis `+X` to the cone edge, so an outer angle of PI/6 is a cone 60
    /// degrees wide). Refuses a value outside `0..=PI`, non-finite, or below
    /// `inner_angle`.
    pub fn set_outer_angle(&mut self, outer_angle: f32) -> Result<(), Light2DError> {
        let outer_angle = engine::check_set_spot_light_2d_outer_angle(self, outer_angle)?;
        engine::apply_set_spot_light_2d_outer_angle(self, outer_angle);
        Ok(())
    }

    /// This light with the given outer cone half-angle in radians.
    pub fn with_outer_angle(mut self, outer_angle: f32) -> Result<Self, Light2DError> {
        self.set_outer_angle(outer_angle)?;
        Ok(self)
    }

    pub fn falloff_bands(&self) -> u32 {
        self.falloff_bands
    }

    /// Set the number of discrete attenuation bands (0 = continuous falloff).
    pub fn set_falloff_bands(&mut self, falloff_bands: u32) {
        let falloff_bands = engine::check_set_spot_light_2d_falloff_bands(self, falloff_bands);
        engine::apply_set_spot_light_2d_falloff_bands(self, falloff_bands);
    }

    /// This light with the given discrete attenuation band count.
    #[must_use]
    pub fn with_falloff_bands(mut self, falloff_bands: u32) -> Self {
        self.set_falloff_bands(falloff_bands);
        self
    }

    pub fn dither(&self) -> f32 {
        self.dither
    }

    /// Set the 4x4 ordered dithering strength across band transitions. Refuses
    /// a value outside 0 to 1 or non-finite.
    pub fn set_dither(&mut self, dither: f32) -> Result<(), Light2DError> {
        let dither = engine::check_set_spot_light_2d_dither(self, dither)?;
        engine::apply_set_spot_light_2d_dither(self, dither);
        Ok(())
    }

    /// This light with the given 4x4 ordered dithering strength.
    pub fn with_dither(mut self, dither: f32) -> Result<Self, Light2DError> {
        self.set_dither(dither)?;
        Ok(self)
    }

    /// Whether this light casts 2D shadows and takes one of the 16 shadow-map
    /// slots shared by point and spot lights. Turning this off frees the slot
    /// for other 2D lights.
    pub fn casts_shadows(&self) -> bool {
        self.casts_shadows
    }

    /// Set whether this light casts 2D shadows. Point and spot lights share
    /// the 16 shadow-map slots; turning this off frees the slot for other 2D
    /// lights.
    pub fn set_casts_shadows(&mut self, casts_shadows: bool) {
        let casts_shadows = engine::check_set_spot_light_2d_casts_shadows(self, casts_shadows);
        engine::apply_set_spot_light_2d_casts_shadows(self, casts_shadows);
    }

    /// This light with shadow casting enabled or disabled.
    #[must_use]
    pub fn with_casts_shadows(mut self, casts_shadows: bool) -> Self {
        self.set_casts_shadows(casts_shadows);
        self
    }

    /// Shadow occlusion strength in 0..=1 (0 = no darkening, 1 = full shadow).
    /// Strength 0 keeps the light's shadow-map slot; turn `casts_shadows` off
    /// to free it.
    pub fn shadow_strength(&self) -> f32 {
        self.shadow_strength
    }

    /// Set the shadow occlusion strength in 0..=1. Strength 0 keeps the
    /// light's shadow-map slot; turn `casts_shadows` off to free it. Refuses a
    /// value outside 0 to 1 or non-finite.
    pub fn set_shadow_strength(&mut self, shadow_strength: f32) -> Result<(), Light2DError> {
        let shadow_strength = engine::check_set_spot_light_2d_shadow_strength(self, shadow_strength)?;
        engine::apply_set_spot_light_2d_shadow_strength(self, shadow_strength);
        Ok(())
    }

    /// This light with the given shadow occlusion strength.
    pub fn with_shadow_strength(mut self, shadow_strength: f32) -> Result<Self, Light2DError> {
        self.set_shadow_strength(shadow_strength)?;
        Ok(self)
    }

    /// Angular shadow edge softness in 0..=1 (not a size in pixels or world
    /// units). The edge widens with distance from the light: 0 is the hard
    /// single-sample edge and 1 is the widest, about 8 degrees to each side.
    pub fn shadow_softness(&self) -> f32 {
        self.shadow_softness
    }

    /// Set the angular shadow edge softness in 0..=1 (not a size in pixels or
    /// world units). The edge widens with distance from the light: 0 is the
    /// hard edge and 1 is the widest, about 8 degrees to each side. Refuses a
    /// value outside 0 to 1 or non-finite.
    pub fn set_shadow_softness(&mut self, shadow_softness: f32) -> Result<(), Light2DError> {
        let shadow_softness = engine::check_set_spot_light_2d_shadow_softness(self, shadow_softness)?;
        engine::apply_set_spot_light_2d_shadow_softness(self, shadow_softness);
        Ok(())
    }

    /// This light with the given angular shadow edge softness.
    pub fn with_shadow_softness(mut self, shadow_softness: f32) -> Result<Self, Light2DError> {
        self.set_shadow_softness(shadow_softness)?;
        Ok(self)
    }

    /// Sort layers this light affects, stored sorted by ascending index and
    /// deduplicated. An empty slice lights every sort layer.
    ///
    /// Custom sprite shaders mask the lit normal/layer attachment, so their
    /// pixels keep the sort layer of any lit pixel drawn beneath them and
    /// fall back to sort layer 0 only over empty background.
    pub fn target_sort_layers(&self) -> &[SortLayer] {
        &self.target_sort_layers
    }

    /// Restrict this light to the given sort layers (or every layer when
    /// empty). Layers are stored sorted by ascending index and deduplicated.
    ///
    /// Custom sprite shaders mask the lit normal/layer attachment, so their
    /// pixels keep the sort layer of any lit pixel drawn beneath them and
    /// fall back to sort layer 0 only over empty background.
    pub fn set_target_sort_layers(&mut self, layers: Vec<SortLayer>) {
        let layers = engine::check_set_spot_light_2d_target_sort_layers(self, layers);
        engine::apply_set_spot_light_2d_target_sort_layers(self, layers);
    }

    /// This light restricted to the given sort layers (or every layer when
    /// empty).
    ///
    /// Custom sprite shaders mask the lit normal/layer attachment, so their
    /// pixels keep the sort layer of any lit pixel drawn beneath them and
    /// fall back to sort layer 0 only over empty background.
    #[must_use]
    pub fn with_target_sort_layers(mut self, layers: Vec<SortLayer>) -> Self {
        self.set_target_sort_layers(layers);
        self
    }

    /// The texture that shapes this light, or the nil reference for none.
    pub fn cookie(&self) -> TextureRef {
        self.cookie
    }

    /// Set the texture that shapes this light. Its color times its alpha
    /// scales the light over the square the radius spans around the light,
    /// and the square turns with the node. The nil reference clears it. Any
    /// reference is taken: one that names no live texture shapes nothing.
    pub fn set_cookie(&mut self, cookie: TextureRef) {
        engine::apply_set_spot_light_2d_cookie(self, cookie);
    }

    /// This light with the given cookie texture.
    #[must_use]
    pub fn with_cookie(mut self, cookie: TextureRef) -> Self {
        self.set_cookie(cookie);
        self
    }
}

/// Emits light along a fixed direction across the whole scene.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, Component, acacia_node::NodeComponent)]
#[node_component(
    key = "acacia.render2d.DirectionalLight2D",
    icon = acacia_node::EditorIcons::SUN,
    category = Rendering,
    dimension = Requires2D
)]
#[component(enableable)]
pub struct DirectionalLight2D {
    #[node_component(rename = "Color", group = crate::node_descriptors::lights::LightColorKeys)]
    pub(crate) color: Vec3,
    #[node_component(rename = "Intensity", default = 1.0)]
    pub(crate) intensity: f32,
    /// Direction the light travels (not the direction it faces), of any length.
    #[node_component(
        rename = "Direction",
        group = crate::node_descriptors::lights::LightDirectionKeys
    )]
    pub(crate) direction: Vec2,
    /// Sort layers this light affects. Empty lights every sort layer.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[node_component(
        rename = "TargetSortLayers",
        group = crate::node_descriptors::lights::TargetSortLayersField
    )]
    pub(crate) target_sort_layers: Vec<SortLayer>,
}

impl Default for DirectionalLight2D {
    fn default() -> Self {
        Self {
            color: Vec3::ONE,
            intensity: 1.0,
            direction: Vec2::NEG_Y,
            target_sort_layers: Vec::new(),
        }
    }
}

impl DirectionalLight2D {
    /// The color, encoded in sRGB; alpha reads 1.
    pub fn color(&self) -> Color {
        Color::new(self.color.x, self.color.y, self.color.z, 1.0)
    }

    /// Set the color; its alpha is ignored. Refuses a channel outside 0 to 1.
    pub fn set_color(&mut self, color: Color) -> Result<(), Light2DError> {
        let color = engine::check_set_directional_light_2d_color(self, color)?;
        engine::apply_set_directional_light_2d_color(self, color);
        Ok(())
    }

    /// This light with the given color.
    pub fn with_color(mut self, color: Color) -> Result<Self, Light2DError> {
        self.set_color(color)?;
        Ok(self)
    }

    pub fn intensity(&self) -> f32 {
        self.intensity
    }

    /// Set the intensity. Refuses a negative or non-finite value.
    pub fn set_intensity(&mut self, intensity: f32) -> Result<(), Light2DError> {
        let intensity = engine::check_set_directional_light_2d_intensity(self, intensity)?;
        engine::apply_set_directional_light_2d_intensity(self, intensity);
        Ok(())
    }

    /// This light with the given intensity.
    pub fn with_intensity(mut self, intensity: f32) -> Result<Self, Light2DError> {
        self.set_intensity(intensity)?;
        Ok(self)
    }

    pub fn direction(&self) -> Vec2 {
        self.direction
    }

    /// Set the direction the light travels, of any length but 0. Refuses a
    /// zero or non-finite one.
    pub fn set_direction(&mut self, direction: Vec2) -> Result<(), Light2DError> {
        let direction = engine::check_set_directional_light_2d_direction(self, direction)?;
        engine::apply_set_directional_light_2d_direction(self, direction);
        Ok(())
    }

    /// This light with the given direction.
    pub fn with_direction(mut self, direction: Vec2) -> Result<Self, Light2DError> {
        self.set_direction(direction)?;
        Ok(self)
    }

    /// Sort layers this light affects, stored sorted by ascending index and
    /// deduplicated. An empty slice lights every sort layer.
    ///
    /// Custom sprite shaders mask the lit normal/layer attachment, so their
    /// pixels keep the sort layer of any lit pixel drawn beneath them and
    /// fall back to sort layer 0 only over empty background.
    pub fn target_sort_layers(&self) -> &[SortLayer] {
        &self.target_sort_layers
    }

    /// Restrict this light to the given sort layers (or every layer when
    /// empty). Layers are stored sorted by ascending index and deduplicated.
    ///
    /// Custom sprite shaders mask the lit normal/layer attachment, so their
    /// pixels keep the sort layer of any lit pixel drawn beneath them and
    /// fall back to sort layer 0 only over empty background.
    pub fn set_target_sort_layers(&mut self, layers: Vec<SortLayer>) {
        let layers = engine::check_set_directional_light_2d_target_sort_layers(self, layers);
        engine::apply_set_directional_light_2d_target_sort_layers(self, layers);
    }

    /// This light restricted to the given sort layers (or every layer when
    /// empty).
    ///
    /// Custom sprite shaders mask the lit normal/layer attachment, so their
    /// pixels keep the sort layer of any lit pixel drawn beneath them and
    /// fall back to sort layer 0 only over empty background.
    #[must_use]
    pub fn with_target_sort_layers(mut self, layers: Vec<SortLayer>) -> Self {
        self.set_target_sort_layers(layers);
        self
    }
}

/// Constant background light that applies uniformly to all lit sprites.
///
/// This is a per-entity component (not a global `Resource`) so that scenes
/// can have ambient light authored via the node editor alongside other entities.
/// The renderer picks up all live `AmbientLight` components each frame and
/// accumulates them.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, Component, acacia_node::NodeComponent)]
#[node_component(
    key = "acacia.render2d.AmbientLight",
    icon = acacia_node::EditorIcons::SUN,
    category = Rendering,
    dimension = Requires2D
)]
#[component(enableable)]
pub struct AmbientLight {
    #[node_component(rename = "Color", group = crate::node_descriptors::lights::LightColorKeys)]
    pub(crate) color: Vec3,
    #[node_component(rename = "Intensity", default = 1.0)]
    pub(crate) intensity: f32,
    /// Sort layers this light affects. Empty lights every sort layer.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[node_component(
        rename = "TargetSortLayers",
        group = crate::node_descriptors::lights::TargetSortLayersField
    )]
    pub(crate) target_sort_layers: Vec<SortLayer>,
}

impl Default for AmbientLight {
    fn default() -> Self {
        Self {
            color: Vec3::ONE,
            intensity: 1.0,
            target_sort_layers: Vec::new(),
        }
    }
}

impl AmbientLight {
    /// The color, encoded in sRGB; alpha reads 1.
    pub fn color(&self) -> Color {
        Color::new(self.color.x, self.color.y, self.color.z, 1.0)
    }

    /// Set the color; its alpha is ignored. Refuses a channel outside 0 to 1.
    pub fn set_color(&mut self, color: Color) -> Result<(), Light2DError> {
        let color = engine::check_set_ambient_light_color(self, color)?;
        engine::apply_set_ambient_light_color(self, color);
        Ok(())
    }

    /// This light with the given color.
    pub fn with_color(mut self, color: Color) -> Result<Self, Light2DError> {
        self.set_color(color)?;
        Ok(self)
    }

    pub fn intensity(&self) -> f32 {
        self.intensity
    }

    /// Set the intensity. Refuses a negative or non-finite value.
    pub fn set_intensity(&mut self, intensity: f32) -> Result<(), Light2DError> {
        let intensity = engine::check_set_ambient_light_intensity(self, intensity)?;
        engine::apply_set_ambient_light_intensity(self, intensity);
        Ok(())
    }

    /// This light with the given intensity.
    pub fn with_intensity(mut self, intensity: f32) -> Result<Self, Light2DError> {
        self.set_intensity(intensity)?;
        Ok(self)
    }

    /// Sort layers this light affects, stored sorted by ascending index and
    /// deduplicated. An empty slice lights every sort layer.
    ///
    /// Custom sprite shaders mask the lit normal/layer attachment, so their
    /// pixels keep the sort layer of any lit pixel drawn beneath them and
    /// fall back to sort layer 0 only over empty background.
    pub fn target_sort_layers(&self) -> &[SortLayer] {
        &self.target_sort_layers
    }

    /// Restrict this light to the given sort layers (or every layer when
    /// empty). Layers are stored sorted by ascending index and deduplicated.
    ///
    /// Custom sprite shaders mask the lit normal/layer attachment, so their
    /// pixels keep the sort layer of any lit pixel drawn beneath them and
    /// fall back to sort layer 0 only over empty background.
    pub fn set_target_sort_layers(&mut self, layers: Vec<SortLayer>) {
        let layers = engine::check_set_ambient_light_target_sort_layers(self, layers);
        engine::apply_set_ambient_light_target_sort_layers(self, layers);
    }

    /// This light restricted to the given sort layers (or every layer when
    /// empty).
    ///
    /// Custom sprite shaders mask the lit normal/layer attachment, so their
    /// pixels keep the sort layer of any lit pixel drawn beneath them and
    /// fall back to sort layer 0 only over empty background.
    #[must_use]
    pub fn with_target_sort_layers(mut self, layers: Vec<SortLayer>) -> Self {
        self.set_target_sort_layers(layers);
        self
    }
}

/// Closed polygon (in local space) that occludes point light rays.
///
/// Vertices wind consistently and form a closed polygon in local entity
/// space; the renderer transforms them to world space via `WorldTransform2D`
/// each frame. Concave polygons are supported — the shadow ray-cast operates
/// on all edges. An empty `shape` disables shadow casting without removing
/// the component.
#[derive(
    Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize, Component, acacia_node::NodeComponent,
)]
#[node_component(
    key = "acacia.render2d.ShadowCaster",
    icon = acacia_node::EditorIcons::MOON,
    category = Rendering,
    dimension = Requires2D
)]
#[component(enableable)]
pub struct ShadowCaster {
    #[node_component(
        rename = "Shape",
        group = crate::node_descriptors::shadow_caster::ShadowShapeKey
    )]
    pub(crate) shape: Vec<Vec2>,
}

impl ShadowCaster {
    pub fn shape(&self) -> &[Vec2] {
        &self.shape
    }

    /// Replace the polygon vertices. Refuses any non-finite point.
    pub fn set_shape(&mut self, shape: Vec<Vec2>) -> Result<(), Light2DError> {
        let shape = engine::check_set_shadow_caster_shape(self, shape)?;
        engine::apply_set_shadow_caster_shape(self, shape);
        Ok(())
    }

    /// This caster with the given polygon vertices.
    pub fn with_shape(mut self, shape: Vec<Vec2>) -> Result<Self, Light2DError> {
        self.set_shape(shape)?;
        Ok(self)
    }

    pub fn clear(&mut self) {
        self.shape.clear();
    }
}
