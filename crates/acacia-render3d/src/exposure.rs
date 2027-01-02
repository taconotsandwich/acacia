//! A 3D camera's exposure: the settings a camera authors, the mode it
//! resolves to, and the EV100 automatic exposure adapts it to.

use std::collections::HashMap;

use acacia_api_desc as desc;
use acacia_app::Time;
use acacia_binary::{Table, Value};
use acacia_core::Entity;
use acacia_ecs::{Active, Resource, World};
use acacia_node::node_component::{field_error, group_key};
use acacia_node::{DescriptorField, DescriptorFieldGroup, NodeError};
use acacia_render::camera::ExposureMode;
use acacia_render::settings::AcaciaRenderPipelineAsset;

use crate::camera3d::{Camera3D, Camera3DError, shutter_frame_interval};

mod zone;

pub use zone::{ExposureOverride, camera_3d_zone_query};

/// Bright outdoor daylight exposure, chosen to correctly render the default
/// 100,000 lux directional light. Node files written before exposure existed
/// also decode to this value when they have no `ExposureEv100` key.
const DEFAULT_EV100: f32 = 15.0;

/// The darkest and brightest EV100 automatic exposure goes to by default:
/// from a moonlit night to sunlit snow.
const DEFAULT_MIN_EV100: f32 = -4.0;
const DEFAULT_MAX_EV100: f32 = 18.0;

/// How fast automatic exposure follows a scene that gets brighter, and one
/// that gets darker, by default: the eye adapts to light faster than to the
/// dark.
const DEFAULT_DARK_TO_LIGHT_SPEED: f32 = 3.0;
const DEFAULT_LIGHT_TO_DARK_SPEED: f32 = 1.0;

/// The share of the darkest and of the brightest points automatic exposure
/// leaves out of its average by default, in percent.
const DEFAULT_LOW_PERCENT: f32 = 10.0;
const DEFAULT_HIGH_PERCENT: f32 = 90.0;

/// The stops between a scene's average log2 luminance and the EV100 that
/// exposes it at middle grey: a reflected-light meter's calibration constant
/// of 12.5 at ISO 100 gives EV100 = log2(L * 100 / 12.5) = log2(L) + 3.
const METER_STOPS: f32 = 3.0;

/// The longest step automatic exposure adapts by in one frame, in seconds, so
/// a frame that took long, a load hitch say, does not jump the exposure.
const MAX_ADAPTATION_STEP: f32 = 1.0 / 30.0;

/// The node file name of the mode a camera leaves to the project.
const PROJECT_DEFAULT: &str = "ProjectDefault";

/// Which part of the view automatic exposure meters.
#[non_exhaustive]
#[repr(u8)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ExposureMetering {
    /// Every point of the view counts the same.
    #[default]
    Average,
    /// A point counts more the nearer it is to the middle of the view.
    CenterWeighted,
    /// Only the points in a small circle in the middle of the view count.
    Spot,
}

impl ExposureMetering {
    /// Every metering, in the order a node file and the shader count them.
    pub const ALL: &'static [Self] = &[Self::Average, Self::CenterWeighted, Self::Spot];

    /// The name a node file stores the metering as.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Average => "Average",
            Self::CenterWeighted => "CenterWeighted",
            Self::Spot => "Spot",
        }
    }
}

impl DescriptorField for ExposureMetering {
    fn descriptor_field_type() -> desc::FieldType {
        desc::enum_field_type!(Self::ALL.iter().map(|metering| metering.name().to_string()).collect())
    }

    fn descriptor_default() -> Self {
        Self::Average
    }

    fn encode_field(&self) -> Value {
        Value::String(self.name().to_string())
    }

    fn decode_field(component: &str, field: &str, value: &Value) -> Result<Self, NodeError> {
        let Some(text) = value.as_str() else {
            return Err(field_error(component, field, "must be a string"));
        };
        Self::ALL
            .iter()
            .copied()
            .find(|metering| metering.name() == text)
            .ok_or_else(|| field_error(component, field, format!("has invalid value '{text}'")))
    }
}

/// How a [`Camera3D`] exposes its image.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct ExposureSettings {
    /// Where the exposure value comes from. `None` leaves it to the project's
    /// default exposure mode.
    pub mode: Option<ExposureMode>,
    /// Photometric exposure value at ISO 100, used in Fixed mode and by an
    /// Automatic camera until it has measured its view. A value of 15.0
    /// suits full daylight, while roughly 3 suits a lit interior; this
    /// approximately 12-stop gap is why exposure is authored per camera.
    pub ev100: f32,
    /// Artistic exposure compensation, in stops, applied in every mode.
    pub compensation: f32,
    /// The darkest EV100 automatic exposure goes to.
    pub min_ev100: f32,
    /// The brightest EV100 automatic exposure goes to.
    pub max_ev100: f32,
    /// How fast automatic exposure follows a scene that gets brighter: the
    /// share of the way it closes each second is `1 - e^-speed`.
    pub dark_to_light_speed: f32,
    /// How fast automatic exposure follows a scene that gets darker.
    pub light_to_dark_speed: f32,
    /// Which part of the view automatic exposure meters.
    pub metering: ExposureMetering,
    /// The share of the darkest points automatic exposure leaves out of the
    /// average it exposes for, in percent.
    pub low_percent: f32,
    /// The share of the points, counted from the darkest, that automatic
    /// exposure averages up to, in percent; the brighter rest is left out.
    pub high_percent: f32,
}

impl ExposureSettings {
    /// These settings with another [`mode`](Self::mode).
    #[must_use]
    pub const fn with_mode(mut self, mode: Option<ExposureMode>) -> Self {
        self.mode = mode;
        self
    }

    /// These settings with another [`ev100`](Self::ev100).
    #[must_use]
    pub const fn with_ev100(mut self, ev100: f32) -> Self {
        self.ev100 = ev100;
        self
    }

    /// These settings with another [`compensation`](Self::compensation).
    #[must_use]
    pub const fn with_compensation(mut self, compensation: f32) -> Self {
        self.compensation = compensation;
        self
    }

    /// These settings with another [`min_ev100`](Self::min_ev100).
    #[must_use]
    pub const fn with_min_ev100(mut self, min_ev100: f32) -> Self {
        self.min_ev100 = min_ev100;
        self
    }

    /// These settings with another [`max_ev100`](Self::max_ev100).
    #[must_use]
    pub const fn with_max_ev100(mut self, max_ev100: f32) -> Self {
        self.max_ev100 = max_ev100;
        self
    }

    /// These settings with another [`dark_to_light_speed`](Self::dark_to_light_speed).
    #[must_use]
    pub const fn with_dark_to_light_speed(mut self, dark_to_light_speed: f32) -> Self {
        self.dark_to_light_speed = dark_to_light_speed;
        self
    }

    /// These settings with another [`light_to_dark_speed`](Self::light_to_dark_speed).
    #[must_use]
    pub const fn with_light_to_dark_speed(mut self, light_to_dark_speed: f32) -> Self {
        self.light_to_dark_speed = light_to_dark_speed;
        self
    }

    /// These settings with another [`metering`](Self::metering).
    #[must_use]
    pub const fn with_metering(mut self, metering: ExposureMetering) -> Self {
        self.metering = metering;
        self
    }

    /// These settings with another [`low_percent`](Self::low_percent).
    #[must_use]
    pub const fn with_low_percent(mut self, low_percent: f32) -> Self {
        self.low_percent = low_percent;
        self
    }

    /// These settings with another [`high_percent`](Self::high_percent).
    #[must_use]
    pub const fn with_high_percent(mut self, high_percent: f32) -> Self {
        self.high_percent = high_percent;
        self
    }

    /// The settings, when a camera can carry them: finite values, speeds that
    /// are not negative and percentages in 0..=100.
    pub(crate) fn checked(self) -> Result<Self, Camera3DError> {
        if ![self.ev100, self.compensation, self.min_ev100, self.max_ev100]
            .iter()
            .all(|value| value.is_finite())
        {
            return Err(Camera3DError::ExposureValueOutOfRange);
        }
        if ![self.dark_to_light_speed, self.light_to_dark_speed]
            .iter()
            .all(|speed| speed.is_finite() && *speed >= 0.0)
        {
            return Err(Camera3DError::ExposureSpeedOutOfRange);
        }
        if ![self.low_percent, self.high_percent]
            .iter()
            .all(|percent| (0.0..=100.0).contains(percent))
        {
            return Err(Camera3DError::ExposurePercentOutOfRange);
        }
        Ok(self)
    }

    pub fn ev100_from_aperture_shutter_iso(aperture: f32, shutter_time: f32, iso: f32) -> f32 {
        (aperture * aperture / shutter_time * 100.0 / iso).log2()
    }

    /// The factor scene radiance is scaled by at exposure value `ev100`, with
    /// this compensation applied.
    pub fn exposure_multiplier_at(&self, ev100: f32) -> f32 {
        2.0_f32.powf(self.compensation) / (1.2 * 2.0_f32.powf(ev100))
    }

    /// The EV100 range automatic exposure keeps to, lowest first. A bound
    /// that is not a number takes its default.
    pub fn ev100_range(&self) -> (f32, f32) {
        let finite = |value: f32, default: f32| if value.is_finite() { value } else { default };
        let low = finite(self.min_ev100, DEFAULT_MIN_EV100);
        let high = finite(self.max_ev100, DEFAULT_MAX_EV100);
        (low.min(high), low.max(high))
    }

    /// The share of the darkest points left out of the metered average and
    /// the share averaged up to, as fractions of the points, lowest first.
    pub fn metered_fractions(&self) -> (f32, f32) {
        let fraction = |percent: f32, default: f32| {
            (if percent.is_finite() { percent } else { default }).clamp(0.0, 100.0) / 100.0
        };
        let low = fraction(self.low_percent, DEFAULT_LOW_PERCENT);
        let high = fraction(self.high_percent, DEFAULT_HIGH_PERCENT);
        (low.min(high), low.max(high))
    }

    /// The EV100 that exposes a view whose metered average log2 luminance,
    /// in cd/m², is `log2_luminance` at middle grey, within
    /// [`Self::ev100_range`].
    pub fn automatic_target_ev100(&self, log2_luminance: f32) -> f32 {
        let (low, high) = self.ev100_range();
        if log2_luminance.is_nan() {
            return low;
        }
        (log2_luminance + METER_STOPS).clamp(low, high)
    }

    /// The EV100 an Automatic camera at `current` reaches `dt` seconds on as
    /// it adapts to `target`: it closes `1 - e^(-dt * speed)` of the way, at
    /// the dark-to-light speed while the target is brighter. A camera that
    /// has not adapted yet starts at the target. `dt` counts up to
    /// [`MAX_ADAPTATION_STEP`].
    pub fn adapted_ev100(&self, current: Option<f32>, target: f32, dt: f32) -> f32 {
        let Some(current) = current.filter(|current| current.is_finite()) else {
            return target;
        };
        let speed = if target > current {
            self.dark_to_light_speed
        } else {
            self.light_to_dark_speed
        };
        let dt = if dt.is_finite() {
            dt.clamp(0.0, MAX_ADAPTATION_STEP)
        } else {
            0.0
        };
        let speed = if speed.is_finite() { speed.max(0.0) } else { 0.0 };
        current + (target - current) * (1.0 - (-dt * speed).exp())
    }
}

impl Default for ExposureSettings {
    fn default() -> Self {
        Self {
            mode: None,
            ev100: DEFAULT_EV100,
            compensation: 0.0,
            min_ev100: DEFAULT_MIN_EV100,
            max_ev100: DEFAULT_MAX_EV100,
            dark_to_light_speed: DEFAULT_DARK_TO_LIGHT_SPEED,
            light_to_dark_speed: DEFAULT_LIGHT_TO_DARK_SPEED,
            metering: ExposureMetering::Average,
            low_percent: DEFAULT_LOW_PERCENT,
            high_percent: DEFAULT_HIGH_PERCENT,
        }
    }
}

fn encode_mode(mode: Option<ExposureMode>) -> Value {
    Value::String(mode.map_or(PROJECT_DEFAULT, ExposureMode::name).to_string())
}

fn decode_mode(component: &str, key: &str, table: &Table) -> Result<Option<ExposureMode>, NodeError> {
    let Some(value) = table.get(key) else {
        return Ok(None);
    };
    let Some(text) = value.as_str() else {
        return Err(field_error(component, key, "must be a string"));
    };
    if text == PROJECT_DEFAULT {
        return Ok(None);
    }
    ExposureMode::from_name(text)
        .map(Some)
        .ok_or_else(|| field_error(component, key, format!("has invalid value '{text}'")))
}

impl DescriptorFieldGroup for ExposureSettings {
    type Value = Self;

    fn group_fields(field: &str, _display: &str) -> Vec<desc::FieldDescriptor> {
        let number = |key: &str, _name: &str| {
            desc::field_descriptor!(
                format!("{field}{key}"),
                format!("{_display} {_name}"),
                desc::FieldType::F32,
            )
        };
        vec![
            desc::field_descriptor!(
                format!("{field}Mode"),
                format!("{_display} Mode"),
                desc::enum_field_type!(
                    std::iter::once(PROJECT_DEFAULT)
                        .chain(ExposureMode::ALL.iter().map(|mode| mode.name()))
                        .map(str::to_string)
                        .collect()
                ),
            ),
            number("Ev100", "EV100"),
            number("Compensation", "Compensation"),
            desc::field_descriptor!(
                format!("{field}Metering"),
                format!("{_display} Metering"),
                ExposureMetering::descriptor_field_type(),
            ),
            number("MinEv100", "Min EV100"),
            number("MaxEv100", "Max EV100"),
            number("LowPercent", "Low Percent"),
            number("HighPercent", "High Percent"),
            number("DarkToLightSpeed", "Dark To Light Speed"),
            number("LightToDarkSpeed", "Light To Dark Speed"),
        ]
    }

    fn encode_group(value: &Self, field: &str, table: &mut Table) {
        let mut insert = |key: &str, encoded: Value| {
            table.insert(format!("{field}{key}"), encoded);
        };
        insert("Mode", encode_mode(value.mode));
        insert("Ev100", value.ev100.encode_field());
        insert("Compensation", value.compensation.encode_field());
        insert("Metering", value.metering.encode_field());
        insert("MinEv100", value.min_ev100.encode_field());
        insert("MaxEv100", value.max_ev100.encode_field());
        insert("LowPercent", value.low_percent.encode_field());
        insert("HighPercent", value.high_percent.encode_field());
        insert("DarkToLightSpeed", value.dark_to_light_speed.encode_field());
        insert("LightToDarkSpeed", value.light_to_dark_speed.encode_field());
    }

    fn decode_group(component: &str, field: &str, table: &Table) -> Result<Self, NodeError> {
        let defaults = Self::default();
        let number = |key: &str, default: f32| group_key(component, &format!("{field}{key}"), table, default);
        Self {
            mode: decode_mode(component, &format!("{field}Mode"), table)?,
            ev100: number("Ev100", defaults.ev100)?,
            compensation: number("Compensation", defaults.compensation)?,
            metering: group_key(component, &format!("{field}Metering"), table, defaults.metering)?,
            min_ev100: number("MinEv100", defaults.min_ev100)?,
            max_ev100: number("MaxEv100", defaults.max_ev100)?,
            low_percent: number("LowPercent", defaults.low_percent)?,
            high_percent: number("HighPercent", defaults.high_percent)?,
            dark_to_light_speed: number("DarkToLightSpeed", defaults.dark_to_light_speed)?,
            light_to_dark_speed: number("LightToDarkSpeed", defaults.light_to_dark_speed)?,
        }
        .checked()
        .map_err(|error| field_error(component, field, error.to_string()))
    }
}

/// The EV100 each Automatic camera has adapted to so far.
#[derive(Debug, Default, Clone)]
pub struct AutomaticExposure {
    ev100: HashMap<Entity, f32>,
}

impl Resource for AutomaticExposure {}

impl AutomaticExposure {
    /// The EV100 `camera` has adapted to, once it has measured its view.
    pub fn ev100(&self, camera: Entity) -> Option<f32> {
        self.ev100.get(&camera).copied()
    }

    pub fn set(&mut self, camera: Entity, ev100: f32) {
        self.ev100.insert(camera, ev100);
    }
}

/// The exposure a 3D camera renders a frame at.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CameraExposure {
    /// The mode the camera resolved to: its own, else the project's default.
    pub mode: ExposureMode,
    /// The settings in effect for the camera this frame.
    pub settings: ExposureSettings,
    /// The exposure value the camera renders at.
    pub ev100: f32,
    /// The factor the camera scales scene light by before it reaches `hdr`.
    pub pre_exposure: f32,
}

/// The mode the project's 3D cameras that set none expose in: Fixed in a
/// world without render pipeline settings.
pub fn project_exposure_mode(world: &World) -> ExposureMode {
    world
        .get_resource::<AcaciaRenderPipelineAsset>()
        .map_or(ExposureMode::Fixed, |settings| settings.default_camera3d_exposure_mode)
}

/// The mode `camera` exposes in: its own, else the project's default.
pub fn camera_3d_exposure_mode(world: &World, camera: &Camera3D) -> ExposureMode {
    camera.exposure.mode.unwrap_or_else(|| project_exposure_mode(world))
}

/// Adapt the EV100 of each active Automatic camera towards the log2 scene
/// luminance `metered` gives for it, at the speeds the settings in effect for
/// it give, its own with its zones blended in, over the frame the world's
/// clock measured. A world without a clock exposes for the measurement at
/// once. A camera whose views have measured nothing yet keeps what it adapted
/// to, and one that is not Automatic forgets it.
pub fn adapt_automatic_exposure(world: &mut World, mut metered: impl FnMut(Entity, &ExposureSettings) -> Option<f32>) {
    acacia_zone::engine::prepare_zones(world);
    let dt = world.get_resource::<Time>().map(|time| time.delta_time());
    let project = project_exposure_mode(world);
    let mut cameras = Vec::new();
    world.query_each::<(Entity, &Camera3D), Active, ()>(|(entity, camera)| {
        if camera.exposure.mode.unwrap_or(project) == ExposureMode::Automatic {
            cameras.push((entity, camera.clone()));
        }
    });
    let mut adapted = AutomaticExposure::default();
    {
        let previous = world.get_resource::<AutomaticExposure>();
        for (entity, camera) in cameras {
            let (query, _) = zone::camera_3d_zone_query(world, entity, &camera, None);
            let settings = camera.resolve_exposure(query.as_ref());
            let current = previous.as_ref().and_then(|previous| previous.ev100(entity));
            let ev100 = match (metered(entity, &settings), dt) {
                (Some(log2_luminance), Some(dt)) => {
                    let target = settings.automatic_target_ev100(log2_luminance);
                    settings.adapted_ev100(current, target, dt)
                }
                (Some(log2_luminance), None) => settings.automatic_target_ev100(log2_luminance),
                (None, _) => match current {
                    Some(current) => current,
                    None => continue,
                },
            };
            adapted.set(entity, ev100);
        }
    }
    world.insert_resource(adapted);
}

/// The exposure the camera `entity` renders this frame at, from the settings
/// in effect for it: its own, with its zones blended in. Fixed takes their
/// EV100; Physical takes the one the lens and shutter give, cut to the frame
/// the world's clock measured; Automatic takes the one the camera adapted to,
/// or their EV100 until it has measured its view.
pub fn camera_3d_exposure(world: &World, entity: Entity, camera: &Camera3D) -> CameraExposure {
    let (query, _) = zone::camera_3d_zone_query(world, entity, camera, None);
    camera_3d_exposure_for_query(world, entity, camera, query.as_ref())
}

/// Resolves exposure for `camera` using a precomputed zone query when the caller
/// has already evaluated the camera's zones for this frame.
pub fn camera_3d_exposure_for_query(
    world: &World,
    entity: Entity,
    camera: &Camera3D,
    query: Option<&acacia_zone::ZoneQuery>,
) -> CameraExposure {
    let mode = camera_3d_exposure_mode(world, camera);
    let settings = camera.resolve_exposure(query);
    let ev100 = match mode {
        ExposureMode::Physical => {
            camera.physical_ev100_internal(shutter_frame_interval(world.get_resource::<Time>().as_deref()))
        }
        ExposureMode::Automatic => world
            .get_resource::<AutomaticExposure>()
            .and_then(|automatic| automatic.ev100(entity)),
        _ => None,
    }
    .unwrap_or(settings.ev100);
    CameraExposure {
        mode,
        settings,
        ev100,
        pre_exposure: settings.exposure_multiplier_at(ev100),
    }
}

#[cfg(test)]
#[path = "tests/exposure/mod.rs"]
mod tests;
