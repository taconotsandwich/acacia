use acacia_app::RenderLayerMask;
use acacia_core::{Color, TextureRef};
use acacia_ecs::Component;
use glam::{Vec2, Vec3};

use crate::engine;
use crate::error::Light3DError;
use crate::serde_texture_ref;
use crate::shadow::ShadowBias;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum AtmosphereLight {
    #[default]
    None,
    Primary,
    Secondary,
}

/// How a 3D light participates in offline lighting bakes and runtime shading.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum LightBakeMode {
    /// Ignored by the lighting bake; shaded and shadowed at runtime.
    Realtime,
    /// Bounce light is baked; direct light and shadows run at runtime.
    #[default]
    Mixed,
    /// Both direct and bounce light are baked into lightmaps and probes;
    /// skipped by the runtime light buffer and shadow passes.
    Baked,
}

/// Directional light component. Represents an infinitely distant light source
/// with parallel rays (e.g., sunlight).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, Component)]
#[serde(default)]
#[component(enableable)]
pub struct DirectionalLight3D {
    pub(crate) atmosphere_light: AtmosphereLight,
    pub(crate) color: Vec3,
    /// Illuminance in lux.
    pub(crate) intensity: f32,
    pub(crate) use_color_temperature: bool,
    /// Black-body color temperature in kelvin (`1000..=20000`).
    pub(crate) color_temperature: f32,
    pub(crate) casts_shadows: bool,
    pub(crate) contact_shadows: bool,
    /// Apparent source diameter in radians.
    pub(crate) angular_diameter: f32,
    /// Requested shadow map edge length in pixels, within the renderer budget.
    pub(crate) shadow_resolution: u32,
    /// Optional per-light shadow bias overrides replacing the renderer's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) shadow_bias: Option<ShadowBias>,
    /// Render layers lit by this light (`RenderLayerMask` bits).
    pub(crate) layer_mask: u32,
    /// How this light participates in lighting bakes and runtime shading.
    pub(crate) bake_mode: LightBakeMode,
    /// Scale applied to this light in volumetric fog scattering.
    pub(crate) volumetric_intensity: f32,
    /// Optional 2D projection cookie tiled across the light's plane.
    #[serde(
        default,
        with = "serde_texture_ref",
        skip_serializing_if = "serde_texture_ref::is_omitted"
    )]
    pub(crate) cookie: TextureRef,
    /// World-space width and height in metres of one cookie tile.
    pub(crate) cookie_size: Vec2,
}

impl Default for DirectionalLight3D {
    fn default() -> Self {
        Self {
            atmosphere_light: AtmosphereLight::None,
            color: Vec3::ONE,
            intensity: 100_000.0,
            use_color_temperature: false,
            color_temperature: 6500.0,
            casts_shadows: true,
            contact_shadows: false,
            angular_diameter: 0.00925,
            shadow_resolution: 1024,
            shadow_bias: None,
            layer_mask: u32::MAX,
            bake_mode: LightBakeMode::Mixed,
            volumetric_intensity: 1.0,
            cookie: TextureRef::nil(),
            cookie_size: Vec2::splat(10.0),
        }
    }
}

impl DirectionalLight3D {
    pub fn atmosphere_light(&self) -> AtmosphereLight {
        self.atmosphere_light
    }

    pub fn set_atmosphere_light(&mut self, atmosphere_light: AtmosphereLight) {
        self.atmosphere_light = atmosphere_light;
    }

    #[must_use]
    pub fn with_atmosphere_light(mut self, atmosphere_light: AtmosphereLight) -> Self {
        self.atmosphere_light = atmosphere_light;
        self
    }

    /// The color, encoded in sRGB; alpha reads 1.
    pub fn color(&self) -> Color {
        Color::new(self.color.x, self.color.y, self.color.z, 1.0)
    }

    /// Set the color; its alpha is ignored. Refuses a channel outside 0 to 1.
    pub fn set_color(&mut self, color: Color) -> Result<(), Light3DError> {
        let color = engine::check_set_directional_light_3d_color(self, color)?;
        engine::apply_set_directional_light_3d_color(self, color);
        Ok(())
    }

    /// This light with the given color.
    pub fn with_color(mut self, color: Color) -> Result<Self, Light3DError> {
        self.set_color(color)?;
        Ok(self)
    }

    pub fn intensity(&self) -> f32 {
        self.intensity
    }

    /// Set the intensity in lux. Refuses a negative or non-finite value.
    pub fn set_intensity(&mut self, intensity: f32) -> Result<(), Light3DError> {
        let intensity = engine::check_set_directional_light_3d_intensity(self, intensity)?;
        engine::apply_set_directional_light_3d_intensity(self, intensity);
        Ok(())
    }

    /// This light with the given intensity.
    pub fn with_intensity(mut self, intensity: f32) -> Result<Self, Light3DError> {
        self.set_intensity(intensity)?;
        Ok(self)
    }

    pub fn casts_shadows(&self) -> bool {
        self.casts_shadows
    }

    pub fn set_casts_shadows(&mut self, casts_shadows: bool) {
        self.casts_shadows = casts_shadows;
    }

    #[must_use]
    pub fn with_casts_shadows(mut self, casts_shadows: bool) -> Self {
        self.casts_shadows = casts_shadows;
        self
    }

    pub fn contact_shadows(&self) -> bool {
        self.contact_shadows
    }

    pub fn set_contact_shadows(&mut self, contact_shadows: bool) {
        self.contact_shadows = contact_shadows;
    }

    #[must_use]
    pub fn with_contact_shadows(mut self, contact_shadows: bool) -> Self {
        self.contact_shadows = contact_shadows;
        self
    }

    pub fn angular_diameter(&self) -> f32 {
        self.angular_diameter
    }

    /// Set the apparent source diameter in radians. Refuses a value outside 0 to PI.
    pub fn set_angular_diameter(&mut self, angular_diameter: f32) -> Result<(), Light3DError> {
        let angular_diameter = engine::check_set_directional_light_3d_angular_diameter(self, angular_diameter)?;
        engine::apply_set_directional_light_3d_angular_diameter(self, angular_diameter);
        Ok(())
    }

    /// This light with the given source diameter.
    pub fn with_angular_diameter(mut self, angular_diameter: f32) -> Result<Self, Light3DError> {
        self.set_angular_diameter(angular_diameter)?;
        Ok(self)
    }

    pub fn shadow_resolution(&self) -> u32 {
        self.shadow_resolution
    }

    /// Set the requested shadow map edge length in pixels. Refuses 0.
    pub fn set_shadow_resolution(&mut self, shadow_resolution: u32) -> Result<(), Light3DError> {
        let shadow_resolution = engine::check_set_directional_light_3d_shadow_resolution(self, shadow_resolution)?;
        engine::apply_set_directional_light_3d_shadow_resolution(self, shadow_resolution);
        Ok(())
    }

    /// This light with the given shadow map edge length.
    pub fn with_shadow_resolution(mut self, shadow_resolution: u32) -> Result<Self, Light3DError> {
        self.set_shadow_resolution(shadow_resolution)?;
        Ok(self)
    }

    pub fn use_color_temperature(&self) -> bool {
        self.use_color_temperature
    }

    pub fn set_use_color_temperature(&mut self, use_color_temperature: bool) {
        self.use_color_temperature = use_color_temperature;
    }

    #[must_use]
    pub fn with_use_color_temperature(mut self, use_color_temperature: bool) -> Self {
        self.use_color_temperature = use_color_temperature;
        self
    }

    pub fn color_temperature(&self) -> f32 {
        self.color_temperature
    }

    /// Set the black-body color temperature in kelvin. Refuses a value outside 1000 to 20000.
    pub fn set_color_temperature(&mut self, color_temperature: f32) -> Result<(), Light3DError> {
        let color_temperature = engine::check_set_directional_light_3d_color_temperature(self, color_temperature)?;
        engine::apply_set_directional_light_3d_color_temperature(self, color_temperature);
        Ok(())
    }

    /// This light with the given color temperature.
    pub fn with_color_temperature(mut self, color_temperature: f32) -> Result<Self, Light3DError> {
        self.set_color_temperature(color_temperature)?;
        Ok(self)
    }

    pub fn shadow_bias(&self) -> Option<ShadowBias> {
        self.shadow_bias
    }

    /// Set optional per-light shadow bias overrides. Refuses negative or non-finite values.
    pub fn set_shadow_bias(&mut self, shadow_bias: Option<ShadowBias>) -> Result<(), Light3DError> {
        let shadow_bias = engine::check_set_directional_light_3d_shadow_bias(self, shadow_bias)?;
        engine::apply_set_directional_light_3d_shadow_bias(self, shadow_bias);
        Ok(())
    }

    /// This light with the given shadow bias override.
    pub fn with_shadow_bias(mut self, shadow_bias: Option<ShadowBias>) -> Result<Self, Light3DError> {
        self.set_shadow_bias(shadow_bias)?;
        Ok(self)
    }

    pub fn volumetric_intensity(&self) -> f32 {
        self.volumetric_intensity
    }

    /// Set the volumetric fog scattering multiplier. Refuses negative or non-finite values.
    pub fn set_volumetric_intensity(&mut self, volumetric_intensity: f32) -> Result<(), Light3DError> {
        let volumetric_intensity =
            engine::check_set_directional_light_3d_volumetric_intensity(self, volumetric_intensity)?;
        engine::apply_set_directional_light_3d_volumetric_intensity(self, volumetric_intensity);
        Ok(())
    }

    /// This light with the given volumetric fog scattering multiplier.
    pub fn with_volumetric_intensity(mut self, volumetric_intensity: f32) -> Result<Self, Light3DError> {
        self.set_volumetric_intensity(volumetric_intensity)?;
        Ok(self)
    }

    /// Render layers lit by this light.
    pub fn layer_mask(&self) -> RenderLayerMask {
        RenderLayerMask::new(self.layer_mask)
    }

    /// Set the render layers lit by this light.
    pub fn set_layer_mask(&mut self, layer_mask: RenderLayerMask) {
        self.layer_mask = layer_mask.value();
    }

    /// This light with the given render layers.
    #[must_use]
    pub fn with_layer_mask(mut self, layer_mask: RenderLayerMask) -> Self {
        self.layer_mask = layer_mask.value();
        self
    }

    /// How this light participates in lighting bakes and runtime shading.
    pub fn bake_mode(&self) -> LightBakeMode {
        self.bake_mode
    }

    /// This light with the given bake mode.
    #[must_use]
    pub fn with_bake_mode(mut self, bake_mode: LightBakeMode) -> Self {
        self.bake_mode = bake_mode;
        self
    }

    pub fn cookie(&self) -> TextureRef {
        self.cookie
    }

    pub fn set_cookie(&mut self, cookie: TextureRef) {
        engine::apply_set_directional_light_3d_cookie(self, cookie);
    }

    #[must_use]
    pub fn with_cookie(mut self, cookie: TextureRef) -> Self {
        self.set_cookie(cookie);
        self
    }

    pub fn cookie_size(&self) -> Vec2 {
        self.cookie_size
    }

    /// Set the cookie tile size in metres. Refuses non-finite or non-positive axes.
    pub fn set_cookie_size(&mut self, cookie_size: Vec2) -> Result<(), Light3DError> {
        let cookie_size = engine::check_set_directional_light_3d_cookie_size(self, cookie_size)?;
        engine::apply_set_directional_light_3d_cookie_size(self, cookie_size);
        Ok(())
    }

    pub fn with_cookie_size(mut self, cookie_size: Vec2) -> Result<Self, Light3DError> {
        self.set_cookie_size(cookie_size)?;
        Ok(self)
    }
}

/// Point light component. Emits light in all directions from a single point.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, Component)]
#[serde(default)]
#[component(enableable)]
pub struct PointLight3D {
    pub(crate) color: Vec3,
    /// Luminous power in lumens.
    pub(crate) intensity: f32,
    pub(crate) use_color_temperature: bool,
    /// Black-body color temperature in kelvin (`1000..=20000`).
    pub(crate) color_temperature: f32,
    /// Attenuation cutoff distance.
    pub(crate) range: f32,
    pub(crate) casts_shadows: bool,
    pub(crate) contact_shadows: bool,
    /// Physical emitter radius in metres.
    pub(crate) source_radius: f32,
    /// Requested shadow map edge length in pixels, within the renderer budget.
    pub(crate) shadow_resolution: u32,
    /// Optional per-light shadow bias overrides replacing the renderer's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) shadow_bias: Option<ShadowBias>,
    /// Render layers lit by this light (`RenderLayerMask` bits).
    pub(crate) layer_mask: u32,
    /// How this light participates in lighting bakes and runtime shading.
    pub(crate) bake_mode: LightBakeMode,
    /// Scale applied to this light in volumetric fog scattering.
    pub(crate) volumetric_intensity: f32,
    /// Optional 2D equirectangular (lat-long) projection cookie.
    #[serde(
        default,
        with = "serde_texture_ref",
        skip_serializing_if = "serde_texture_ref::is_omitted"
    )]
    pub(crate) cookie: TextureRef,
    /// Optional baked IES photometric profile texture (theta 0 along local -Y).
    #[serde(
        default,
        with = "serde_texture_ref",
        skip_serializing_if = "serde_texture_ref::is_omitted"
    )]
    pub(crate) ies_profile: TextureRef,
}

impl Default for PointLight3D {
    fn default() -> Self {
        Self {
            color: Vec3::ONE,
            intensity: 800.0,
            use_color_temperature: false,
            color_temperature: 6500.0,
            range: 20.0,
            casts_shadows: true,
            contact_shadows: false,
            source_radius: 0.0,
            shadow_resolution: 1024,
            shadow_bias: None,
            layer_mask: u32::MAX,
            bake_mode: LightBakeMode::Mixed,
            volumetric_intensity: 1.0,
            cookie: TextureRef::nil(),
            ies_profile: TextureRef::nil(),
        }
    }
}

impl PointLight3D {
    /// The color, encoded in sRGB; alpha reads 1.
    pub fn color(&self) -> Color {
        Color::new(self.color.x, self.color.y, self.color.z, 1.0)
    }

    /// Set the color; its alpha is ignored. Refuses a channel outside 0 to 1.
    pub fn set_color(&mut self, color: Color) -> Result<(), Light3DError> {
        let color = engine::check_set_point_light_3d_color(self, color)?;
        engine::apply_set_point_light_3d_color(self, color);
        Ok(())
    }

    /// This light with the given color.
    pub fn with_color(mut self, color: Color) -> Result<Self, Light3DError> {
        self.set_color(color)?;
        Ok(self)
    }

    pub fn intensity(&self) -> f32 {
        self.intensity
    }

    /// Set the intensity in lumens. Refuses a negative or non-finite value.
    pub fn set_intensity(&mut self, intensity: f32) -> Result<(), Light3DError> {
        let intensity = engine::check_set_point_light_3d_intensity(self, intensity)?;
        engine::apply_set_point_light_3d_intensity(self, intensity);
        Ok(())
    }

    /// This light with the given intensity.
    pub fn with_intensity(mut self, intensity: f32) -> Result<Self, Light3DError> {
        self.set_intensity(intensity)?;
        Ok(self)
    }

    pub fn range(&self) -> f32 {
        self.range
    }

    /// Set the range. Refuses anything but a finite value above 0.
    pub fn set_range(&mut self, range: f32) -> Result<(), Light3DError> {
        let range = engine::check_set_point_light_3d_range(self, range)?;
        engine::apply_set_point_light_3d_range(self, range);
        Ok(())
    }

    /// This light with the given range.
    pub fn with_range(mut self, range: f32) -> Result<Self, Light3DError> {
        self.set_range(range)?;
        Ok(self)
    }

    /// Whether this point light casts shadows.
    ///
    /// Point, rect, and disc lights share a budget of 8 shadow-casting cubes
    /// (`MAX_POINT_SHADOWS`) allocated in packed light order (`PointLight3D`,
    /// `RectLight`, `DiscLight`). Lights past the limit stay lit without a
    /// shadow.
    pub fn casts_shadows(&self) -> bool {
        self.casts_shadows
    }

    /// Enable or disable shadows for this point light.
    ///
    /// Point, rect, and disc lights share a budget of 8 shadow-casting cubes;
    /// lights past the limit stay lit without a shadow.
    pub fn set_casts_shadows(&mut self, casts_shadows: bool) {
        self.casts_shadows = casts_shadows;
    }

    /// This point light with shadow casting enabled or disabled.
    ///
    /// Point, rect, and disc lights share a budget of 8 shadow-casting cubes;
    /// lights past the limit stay lit without a shadow.
    #[must_use]
    pub fn with_casts_shadows(mut self, casts_shadows: bool) -> Self {
        self.casts_shadows = casts_shadows;
        self
    }

    pub fn contact_shadows(&self) -> bool {
        self.contact_shadows
    }

    pub fn set_contact_shadows(&mut self, contact_shadows: bool) {
        self.contact_shadows = contact_shadows;
    }

    #[must_use]
    pub fn with_contact_shadows(mut self, contact_shadows: bool) -> Self {
        self.contact_shadows = contact_shadows;
        self
    }

    pub fn source_radius(&self) -> f32 {
        self.source_radius
    }

    /// Set the emitter radius in metres. Refuses a negative or non-finite value.
    pub fn set_source_radius(&mut self, source_radius: f32) -> Result<(), Light3DError> {
        let source_radius = engine::check_set_point_light_3d_source_radius(self, source_radius)?;
        engine::apply_set_point_light_3d_source_radius(self, source_radius);
        Ok(())
    }

    /// This light with the given emitter radius.
    pub fn with_source_radius(mut self, source_radius: f32) -> Result<Self, Light3DError> {
        self.set_source_radius(source_radius)?;
        Ok(self)
    }

    pub fn shadow_resolution(&self) -> u32 {
        self.shadow_resolution
    }

    /// Set the requested shadow map edge length in pixels. Refuses 0.
    pub fn set_shadow_resolution(&mut self, shadow_resolution: u32) -> Result<(), Light3DError> {
        let shadow_resolution = engine::check_set_point_light_3d_shadow_resolution(self, shadow_resolution)?;
        engine::apply_set_point_light_3d_shadow_resolution(self, shadow_resolution);
        Ok(())
    }

    /// This light with the given shadow map edge length.
    pub fn with_shadow_resolution(mut self, shadow_resolution: u32) -> Result<Self, Light3DError> {
        self.set_shadow_resolution(shadow_resolution)?;
        Ok(self)
    }

    pub fn use_color_temperature(&self) -> bool {
        self.use_color_temperature
    }

    pub fn set_use_color_temperature(&mut self, use_color_temperature: bool) {
        self.use_color_temperature = use_color_temperature;
    }

    #[must_use]
    pub fn with_use_color_temperature(mut self, use_color_temperature: bool) -> Self {
        self.use_color_temperature = use_color_temperature;
        self
    }

    pub fn color_temperature(&self) -> f32 {
        self.color_temperature
    }

    /// Set the black-body color temperature in kelvin. Refuses a value outside 1000 to 20000.
    pub fn set_color_temperature(&mut self, color_temperature: f32) -> Result<(), Light3DError> {
        let color_temperature = engine::check_set_point_light_3d_color_temperature(self, color_temperature)?;
        engine::apply_set_point_light_3d_color_temperature(self, color_temperature);
        Ok(())
    }

    /// This light with the given color temperature.
    pub fn with_color_temperature(mut self, color_temperature: f32) -> Result<Self, Light3DError> {
        self.set_color_temperature(color_temperature)?;
        Ok(self)
    }

    pub fn shadow_bias(&self) -> Option<ShadowBias> {
        self.shadow_bias
    }

    /// Set optional per-light shadow bias overrides. Refuses negative or non-finite values.
    pub fn set_shadow_bias(&mut self, shadow_bias: Option<ShadowBias>) -> Result<(), Light3DError> {
        let shadow_bias = engine::check_set_point_light_3d_shadow_bias(self, shadow_bias)?;
        engine::apply_set_point_light_3d_shadow_bias(self, shadow_bias);
        Ok(())
    }

    /// This light with the given shadow bias override.
    pub fn with_shadow_bias(mut self, shadow_bias: Option<ShadowBias>) -> Result<Self, Light3DError> {
        self.set_shadow_bias(shadow_bias)?;
        Ok(self)
    }

    pub fn volumetric_intensity(&self) -> f32 {
        self.volumetric_intensity
    }

    /// Set the volumetric fog scattering multiplier. Refuses negative or non-finite values.
    pub fn set_volumetric_intensity(&mut self, volumetric_intensity: f32) -> Result<(), Light3DError> {
        let volumetric_intensity = engine::check_set_point_light_3d_volumetric_intensity(self, volumetric_intensity)?;
        engine::apply_set_point_light_3d_volumetric_intensity(self, volumetric_intensity);
        Ok(())
    }

    /// This light with the given volumetric fog scattering multiplier.
    pub fn with_volumetric_intensity(mut self, volumetric_intensity: f32) -> Result<Self, Light3DError> {
        self.set_volumetric_intensity(volumetric_intensity)?;
        Ok(self)
    }

    /// Render layers lit by this light.
    pub fn layer_mask(&self) -> RenderLayerMask {
        RenderLayerMask::new(self.layer_mask)
    }

    /// Set the render layers lit by this light.
    pub fn set_layer_mask(&mut self, layer_mask: RenderLayerMask) {
        self.layer_mask = layer_mask.value();
    }

    /// This light with the given render layers.
    #[must_use]
    pub fn with_layer_mask(mut self, layer_mask: RenderLayerMask) -> Self {
        self.layer_mask = layer_mask.value();
        self
    }

    /// How this light participates in lighting bakes and runtime shading.
    pub fn bake_mode(&self) -> LightBakeMode {
        self.bake_mode
    }

    /// This light with the given bake mode.
    #[must_use]
    pub fn with_bake_mode(mut self, bake_mode: LightBakeMode) -> Self {
        self.bake_mode = bake_mode;
        self
    }

    pub fn cookie(&self) -> TextureRef {
        self.cookie
    }

    pub fn set_cookie(&mut self, cookie: TextureRef) {
        engine::apply_set_point_light_3d_cookie(self, cookie);
    }

    #[must_use]
    pub fn with_cookie(mut self, cookie: TextureRef) -> Self {
        self.set_cookie(cookie);
        self
    }

    pub fn ies_profile(&self) -> TextureRef {
        self.ies_profile
    }

    pub fn set_ies_profile(&mut self, ies_profile: TextureRef) {
        engine::apply_set_point_light_3d_ies_profile(self, ies_profile);
    }

    #[must_use]
    pub fn with_ies_profile(mut self, ies_profile: TextureRef) -> Self {
        self.set_ies_profile(ies_profile);
        self
    }
}

/// Spot light component. Emits light in a cone from a single point.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, Component)]
#[serde(default)]
#[component(enableable)]
pub struct SpotLight3D {
    pub(crate) color: Vec3,
    /// Luminous power in lumens.
    pub(crate) intensity: f32,
    pub(crate) use_color_temperature: bool,
    /// Black-body color temperature in kelvin (`1000..=20000`).
    pub(crate) color_temperature: f32,
    /// Attenuation cutoff distance.
    pub(crate) range: f32,
    /// Inner cone angle in radians (full intensity within this cone).
    pub(crate) inner_angle: f32,
    /// Outer cone angle in radians (light fades to zero at this cone).
    pub(crate) outer_angle: f32,
    pub(crate) casts_shadows: bool,
    pub(crate) contact_shadows: bool,
    /// Physical emitter radius in metres.
    pub(crate) source_radius: f32,
    /// Requested shadow map edge length in pixels, within the renderer budget.
    pub(crate) shadow_resolution: u32,
    /// Optional per-light shadow bias overrides replacing the renderer's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) shadow_bias: Option<ShadowBias>,
    /// Render layers lit by this light (`RenderLayerMask` bits).
    pub(crate) layer_mask: u32,
    /// How this light participates in lighting bakes and runtime shading.
    pub(crate) bake_mode: LightBakeMode,
    /// Scale applied to this light in volumetric fog scattering.
    pub(crate) volumetric_intensity: f32,
    /// Optional 2D cookie projected across the spot cone.
    #[serde(
        default,
        with = "serde_texture_ref",
        skip_serializing_if = "serde_texture_ref::is_omitted"
    )]
    pub(crate) cookie: TextureRef,
    /// Optional baked IES photometric profile texture (theta 0 along local +Z).
    #[serde(
        default,
        with = "serde_texture_ref",
        skip_serializing_if = "serde_texture_ref::is_omitted"
    )]
    pub(crate) ies_profile: TextureRef,
}

impl Default for SpotLight3D {
    fn default() -> Self {
        Self {
            color: Vec3::ONE,
            intensity: 800.0,
            use_color_temperature: false,
            color_temperature: 6500.0,
            range: 30.0,
            inner_angle: 0.3491,
            outer_angle: std::f32::consts::FRAC_PI_6,
            casts_shadows: true,
            contact_shadows: false,
            source_radius: 0.0,
            shadow_resolution: 1024,
            shadow_bias: None,
            layer_mask: u32::MAX,
            bake_mode: LightBakeMode::Mixed,
            volumetric_intensity: 1.0,
            cookie: TextureRef::nil(),
            ies_profile: TextureRef::nil(),
        }
    }
}

impl SpotLight3D {
    /// The color, encoded in sRGB; alpha reads 1.
    pub fn color(&self) -> Color {
        Color::new(self.color.x, self.color.y, self.color.z, 1.0)
    }

    /// Set the color; its alpha is ignored. Refuses a channel outside 0 to 1.
    pub fn set_color(&mut self, color: Color) -> Result<(), Light3DError> {
        let color = engine::check_set_spot_light_3d_color(self, color)?;
        engine::apply_set_spot_light_3d_color(self, color);
        Ok(())
    }

    /// This light with the given color.
    pub fn with_color(mut self, color: Color) -> Result<Self, Light3DError> {
        self.set_color(color)?;
        Ok(self)
    }

    pub fn intensity(&self) -> f32 {
        self.intensity
    }

    /// Set the intensity in lumens. Refuses a negative or non-finite value.
    pub fn set_intensity(&mut self, intensity: f32) -> Result<(), Light3DError> {
        let intensity = engine::check_set_spot_light_3d_intensity(self, intensity)?;
        engine::apply_set_spot_light_3d_intensity(self, intensity);
        Ok(())
    }

    /// This light with the given intensity.
    pub fn with_intensity(mut self, intensity: f32) -> Result<Self, Light3DError> {
        self.set_intensity(intensity)?;
        Ok(self)
    }

    pub fn range(&self) -> f32 {
        self.range
    }

    /// Set the range. Refuses anything but a finite value above 0.
    pub fn set_range(&mut self, range: f32) -> Result<(), Light3DError> {
        let range = engine::check_set_spot_light_3d_range(self, range)?;
        engine::apply_set_spot_light_3d_range(self, range);
        Ok(())
    }

    /// This light with the given range.
    pub fn with_range(mut self, range: f32) -> Result<Self, Light3DError> {
        self.set_range(range)?;
        Ok(self)
    }

    pub fn inner_angle(&self) -> f32 {
        self.inner_angle
    }

    /// Set the inner cone angle in radians. Refuses a value outside 0 to PI, or
    /// above the outer angle.
    pub fn set_inner_angle(&mut self, inner_angle: f32) -> Result<(), Light3DError> {
        let inner_angle = engine::check_set_spot_light_3d_inner_angle(self, inner_angle)?;
        engine::apply_set_spot_light_3d_inner_angle(self, inner_angle);
        Ok(())
    }

    /// This light with the given inner cone angle.
    pub fn with_inner_angle(mut self, inner_angle: f32) -> Result<Self, Light3DError> {
        self.set_inner_angle(inner_angle)?;
        Ok(self)
    }

    pub fn outer_angle(&self) -> f32 {
        self.outer_angle
    }

    /// Set the outer cone angle in radians. Refuses a value outside 0 to PI, or
    /// below the inner angle.
    pub fn set_outer_angle(&mut self, outer_angle: f32) -> Result<(), Light3DError> {
        let outer_angle = engine::check_set_spot_light_3d_outer_angle(self, outer_angle)?;
        engine::apply_set_spot_light_3d_outer_angle(self, outer_angle);
        Ok(())
    }

    /// This light with the given outer cone angle.
    pub fn with_outer_angle(mut self, outer_angle: f32) -> Result<Self, Light3DError> {
        self.set_outer_angle(outer_angle)?;
        Ok(self)
    }

    /// Whether this spot light casts shadows.
    ///
    /// Up to 16 spot lights (`MAX_SPOT_SHADOWS`) cast shadows simultaneously
    /// into `shadow_spot_array`. Spot lights past the limit stay lit without
    /// a shadow.
    pub fn casts_shadows(&self) -> bool {
        self.casts_shadows
    }

    /// Enable or disable shadows for this spot light.
    ///
    /// Up to 16 spot lights cast shadows simultaneously; spot lights past the
    /// limit stay lit without a shadow.
    pub fn set_casts_shadows(&mut self, casts_shadows: bool) {
        self.casts_shadows = casts_shadows;
    }

    /// This spot light with shadow casting enabled or disabled.
    ///
    /// Up to 16 spot lights cast shadows simultaneously; spot lights past the
    /// limit stay lit without a shadow.
    #[must_use]
    pub fn with_casts_shadows(mut self, casts_shadows: bool) -> Self {
        self.casts_shadows = casts_shadows;
        self
    }

    pub fn contact_shadows(&self) -> bool {
        self.contact_shadows
    }

    pub fn set_contact_shadows(&mut self, contact_shadows: bool) {
        self.contact_shadows = contact_shadows;
    }

    #[must_use]
    pub fn with_contact_shadows(mut self, contact_shadows: bool) -> Self {
        self.contact_shadows = contact_shadows;
        self
    }

    pub fn source_radius(&self) -> f32 {
        self.source_radius
    }

    /// Set the emitter radius in metres. Refuses a negative or non-finite value.
    pub fn set_source_radius(&mut self, source_radius: f32) -> Result<(), Light3DError> {
        let source_radius = engine::check_set_spot_light_3d_source_radius(self, source_radius)?;
        engine::apply_set_spot_light_3d_source_radius(self, source_radius);
        Ok(())
    }

    /// This light with the given emitter radius.
    pub fn with_source_radius(mut self, source_radius: f32) -> Result<Self, Light3DError> {
        self.set_source_radius(source_radius)?;
        Ok(self)
    }

    pub fn shadow_resolution(&self) -> u32 {
        self.shadow_resolution
    }

    /// Set the requested shadow map edge length in pixels. Refuses 0.
    pub fn set_shadow_resolution(&mut self, shadow_resolution: u32) -> Result<(), Light3DError> {
        let shadow_resolution = engine::check_set_spot_light_3d_shadow_resolution(self, shadow_resolution)?;
        engine::apply_set_spot_light_3d_shadow_resolution(self, shadow_resolution);
        Ok(())
    }

    /// This light with the given shadow map edge length.
    pub fn with_shadow_resolution(mut self, shadow_resolution: u32) -> Result<Self, Light3DError> {
        self.set_shadow_resolution(shadow_resolution)?;
        Ok(self)
    }

    pub fn use_color_temperature(&self) -> bool {
        self.use_color_temperature
    }

    pub fn set_use_color_temperature(&mut self, use_color_temperature: bool) {
        self.use_color_temperature = use_color_temperature;
    }

    #[must_use]
    pub fn with_use_color_temperature(mut self, use_color_temperature: bool) -> Self {
        self.use_color_temperature = use_color_temperature;
        self
    }

    pub fn color_temperature(&self) -> f32 {
        self.color_temperature
    }

    /// Set the black-body color temperature in kelvin. Refuses a value outside 1000 to 20000.
    pub fn set_color_temperature(&mut self, color_temperature: f32) -> Result<(), Light3DError> {
        let color_temperature = engine::check_set_spot_light_3d_color_temperature(self, color_temperature)?;
        engine::apply_set_spot_light_3d_color_temperature(self, color_temperature);
        Ok(())
    }

    /// This light with the given color temperature.
    pub fn with_color_temperature(mut self, color_temperature: f32) -> Result<Self, Light3DError> {
        self.set_color_temperature(color_temperature)?;
        Ok(self)
    }

    pub fn shadow_bias(&self) -> Option<ShadowBias> {
        self.shadow_bias
    }

    /// Set optional per-light shadow bias overrides. Refuses negative or non-finite values.
    pub fn set_shadow_bias(&mut self, shadow_bias: Option<ShadowBias>) -> Result<(), Light3DError> {
        let shadow_bias = engine::check_set_spot_light_3d_shadow_bias(self, shadow_bias)?;
        engine::apply_set_spot_light_3d_shadow_bias(self, shadow_bias);
        Ok(())
    }

    /// This light with the given shadow bias override.
    pub fn with_shadow_bias(mut self, shadow_bias: Option<ShadowBias>) -> Result<Self, Light3DError> {
        self.set_shadow_bias(shadow_bias)?;
        Ok(self)
    }

    pub fn volumetric_intensity(&self) -> f32 {
        self.volumetric_intensity
    }

    /// Set the volumetric fog scattering multiplier. Refuses negative or non-finite values.
    pub fn set_volumetric_intensity(&mut self, volumetric_intensity: f32) -> Result<(), Light3DError> {
        let volumetric_intensity = engine::check_set_spot_light_3d_volumetric_intensity(self, volumetric_intensity)?;
        engine::apply_set_spot_light_3d_volumetric_intensity(self, volumetric_intensity);
        Ok(())
    }

    /// This light with the given volumetric fog scattering multiplier.
    pub fn with_volumetric_intensity(mut self, volumetric_intensity: f32) -> Result<Self, Light3DError> {
        self.set_volumetric_intensity(volumetric_intensity)?;
        Ok(self)
    }

    /// Render layers lit by this light.
    pub fn layer_mask(&self) -> RenderLayerMask {
        RenderLayerMask::new(self.layer_mask)
    }

    /// Set the render layers lit by this light.
    pub fn set_layer_mask(&mut self, layer_mask: RenderLayerMask) {
        self.layer_mask = layer_mask.value();
    }

    /// This light with the given render layers.
    #[must_use]
    pub fn with_layer_mask(mut self, layer_mask: RenderLayerMask) -> Self {
        self.layer_mask = layer_mask.value();
        self
    }

    /// How this light participates in lighting bakes and runtime shading.
    pub fn bake_mode(&self) -> LightBakeMode {
        self.bake_mode
    }

    /// This light with the given bake mode.
    #[must_use]
    pub fn with_bake_mode(mut self, bake_mode: LightBakeMode) -> Self {
        self.bake_mode = bake_mode;
        self
    }

    pub fn cookie(&self) -> TextureRef {
        self.cookie
    }

    pub fn set_cookie(&mut self, cookie: TextureRef) {
        engine::apply_set_spot_light_3d_cookie(self, cookie);
    }

    #[must_use]
    pub fn with_cookie(mut self, cookie: TextureRef) -> Self {
        self.set_cookie(cookie);
        self
    }

    pub fn ies_profile(&self) -> TextureRef {
        self.ies_profile
    }

    pub fn set_ies_profile(&mut self, ies_profile: TextureRef) {
        engine::apply_set_spot_light_3d_ies_profile(self, ies_profile);
    }

    #[must_use]
    pub fn with_ies_profile(mut self, ies_profile: TextureRef) -> Self {
        self.set_ies_profile(ies_profile);
        self
    }
}

#[cfg(test)]
#[path = "tests/components/mod.rs"]
mod tests;
