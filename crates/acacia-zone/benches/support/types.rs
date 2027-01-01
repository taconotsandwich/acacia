use acacia_ecs::World;

use super::zone_api::engine::install_zones;
use super::zone_api::{ZoneOverride, ZoneOverrideRegistry, ZoneType};
use acacia_core::{SettingOverride, SettingRange, Vector3};

#[derive(Debug, Clone, PartialEq, Default, acacia_derive::ZoneOverride)]
#[zone_override(type_name = "acacia.zone.tests.Fog", resolve_mode = Ordered)]
pub struct Fog {
    #[zone_field(blend = Lerp)]
    pub density: SettingOverride<f32>,
    #[zone_field(blend = Lerp)]
    pub color: SettingOverride<Vector3>,
    #[zone_field(blend = Step)]
    pub enabled: SettingOverride<bool>,
}

#[derive(Debug, Clone, PartialEq, Default, acacia_derive::ZoneOverride)]
#[zone_override(type_name = "acacia.zone.tests.Wind", resolve_mode = Ordered)]
pub struct Wind {
    #[zone_field(blend = Lerp)]
    pub speed: SettingOverride<f32>,
}

#[derive(Debug, Clone, PartialEq, Default, acacia_derive::ZoneOverride)]
#[zone_override(type_name = "acacia.zone.bench.Bloom", resolve_mode = Ordered)]
pub struct RenderBloom {
    #[zone_field(blend = Step)]
    pub enabled: SettingOverride<bool>,
    #[zone_field(blend = Lerp, range = SettingRange { min: Some(0.0), max: Some(1000.0) })]
    pub threshold: SettingOverride<f32>,
    #[zone_field(blend = Lerp, range = SettingRange { min: Some(0.0), max: Some(1000.0) })]
    pub intensity: SettingOverride<f32>,
    #[zone_field(blend = Lerp, range = SettingRange { min: Some(0.0), max: Some(1.0) })]
    pub scatter: SettingOverride<f32>,
}

#[derive(Debug, Clone, PartialEq, Default, acacia_derive::ZoneOverride)]
#[zone_override(type_name = "acacia.zone.bench.ColorGrading", resolve_mode = Ordered)]
pub struct RenderColorGrading {
    #[zone_field(blend = Step)]
    pub enabled: SettingOverride<bool>,
    #[zone_field(blend = Lerp, units = "stops", range = SettingRange { min: Some(-10.0), max: Some(10.0) })]
    pub post_exposure: SettingOverride<f32>,
    #[zone_field(blend = Lerp, range = SettingRange { min: Some(0.0), max: Some(4.0) })]
    pub contrast: SettingOverride<f32>,
    #[zone_field(blend = Lerp, range = SettingRange { min: Some(0.0), max: Some(4.0) })]
    pub saturation: SettingOverride<f32>,
    #[zone_field(blend = Lerp, range = SettingRange { min: Some(-1.0), max: Some(1.0) })]
    pub temperature: SettingOverride<f32>,
    #[zone_field(blend = Lerp, range = SettingRange { min: Some(-1.0), max: Some(1.0) })]
    pub tint: SettingOverride<f32>,
}

#[derive(Debug, Clone, PartialEq, Default, acacia_derive::ZoneOverride)]
#[zone_override(type_name = "acacia.zone.bench.Tonemap", resolve_mode = Ordered)]
pub struct RenderTonemap {
    #[zone_field(blend = Lerp)]
    pub contrast: SettingOverride<f32>,
}

#[derive(Debug, Clone, PartialEq, Default, acacia_derive::ZoneOverride)]
#[zone_override(type_name = "acacia.zone.bench.DepthOfField", resolve_mode = Ordered)]
pub struct RenderDepthOfField {
    #[zone_field(blend = Step)]
    pub enabled: SettingOverride<bool>,
    #[zone_field(blend = Lerp, range = SettingRange { min: Some(0.0), max: Some(1000.0) })]
    pub max_blur_radius: SettingOverride<f32>,
}

#[derive(Debug, Clone, PartialEq, Default, acacia_derive::ZoneOverride)]
#[zone_override(type_name = "acacia.zone.bench.MotionBlur", resolve_mode = Ordered)]
pub struct RenderMotionBlur {
    #[zone_field(blend = Step)]
    pub enabled: SettingOverride<bool>,
    #[zone_field(blend = Lerp, range = SettingRange { min: Some(0.0), max: Some(1.0) })]
    pub amount: SettingOverride<f32>,
    #[zone_field(blend = Lerp, range = SettingRange { min: Some(0.0), max: Some(1000.0) })]
    pub max_blur_radius: SettingOverride<f32>,
}

#[derive(Debug, Clone, PartialEq, Default, acacia_derive::ZoneOverride)]
#[zone_override(type_name = "acacia.zone.bench.ContactShadow", resolve_mode = Ordered)]
pub struct RenderContactShadow {
    #[zone_field(blend = Lerp, units = "world units", range = SettingRange { min: Some(0.0), max: Some(1000.0) })]
    pub length: SettingOverride<f32>,
    #[zone_field(blend = Lerp, units = "world units", range = SettingRange { min: Some(0.0), max: Some(1000.0) })]
    pub max_distance: SettingOverride<f32>,
    #[zone_field(blend = Lerp, units = "world units", range = SettingRange { min: Some(0.0), max: Some(1000.0) })]
    pub thickness: SettingOverride<f32>,
}

#[derive(Debug, Clone, PartialEq, Default, acacia_derive::ZoneOverride)]
#[zone_override(type_name = "acacia.zone.bench.Exposure", resolve_mode = Ordered)]
pub struct RenderExposure {
    #[zone_field(blend = Lerp, units = "EV100")]
    pub ev100: SettingOverride<f32>,
    #[zone_field(blend = Lerp, units = "stops")]
    pub compensation: SettingOverride<f32>,
    #[zone_field(blend = Lerp, units = "EV100")]
    pub min_ev100: SettingOverride<f32>,
    #[zone_field(blend = Lerp, units = "EV100")]
    pub max_ev100: SettingOverride<f32>,
}

#[derive(Debug, Clone, PartialEq, Default, acacia_derive::ZoneOverride)]
#[zone_override(type_name = "acacia.zone.bench.Atmosphere", resolve_mode = Ordered)]
pub struct RenderAtmosphere {
    #[zone_field(blend = Step)]
    pub enabled: SettingOverride<bool>,
    #[zone_field(blend = Lerp, units = "m")]
    pub sea_level: SettingOverride<f32>,
    #[zone_field(blend = Lerp, units = "km", range = SettingRange { min: Some(0.0), max: Some(1.0e6) })]
    pub planet_radius: SettingOverride<f32>,
    #[zone_field(blend = Lerp, units = "km", range = SettingRange { min: Some(0.0), max: Some(1.0e5) })]
    pub thickness: SettingOverride<f32>,
    #[zone_field(blend = Lerp, range = SettingRange { min: Some(0.0), max: Some(100.0) })]
    pub haze: SettingOverride<f32>,
    #[zone_field(blend = Lerp)]
    pub rayleigh: SettingOverride<Vector3>,
    #[zone_field(blend = Lerp)]
    pub mie: SettingOverride<Vector3>,
    #[zone_field(blend = Lerp)]
    pub ozone: SettingOverride<Vector3>,
    #[zone_field(blend = Lerp)]
    pub ground_albedo: SettingOverride<Vector3>,
}

#[derive(Debug, Clone, PartialEq, Default, acacia_derive::ZoneOverride)]
#[zone_override(type_name = "acacia.zone.bench.VolumetricClouds", resolve_mode = Ordered)]
pub struct RenderCloudCoverage {
    #[zone_field(blend = Lerp, range = SettingRange { min: Some(0.0), max: Some(1.0) })]
    pub coverage: SettingOverride<f32>,
}

#[derive(Debug, Clone, PartialEq, Default, acacia_derive::ZoneOverride)]
#[zone_override(type_name = "acacia.zone.bench.AudioSend", resolve_mode = Normalized)]
pub struct AudioSend {
    #[zone_field(blend = Step, name_scope = "audio.bus")]
    pub bus: SettingOverride<String>,
    #[zone_field(blend = Lerp, range = SettingRange { min: Some(0.0), max: Some(1.0) })]
    pub level: SettingOverride<f32>,
    #[zone_field(blend = Step)]
    pub listener_mask: SettingOverride<u32>,
    #[zone_field(blend = Lerp, units = "s", range = SettingRange { min: Some(0.0), max: Some(10.0) })]
    pub fade_seconds: SettingOverride<f32>,
}

#[derive(Clone)]
pub struct BenchBindings {
    pub fog: ZoneType<Fog>,
    pub bloom: ZoneType<RenderBloom>,
    pub color_grading: ZoneType<RenderColorGrading>,
    pub tonemap: ZoneType<RenderTonemap>,
    pub dof: ZoneType<RenderDepthOfField>,
    pub motion_blur: ZoneType<RenderMotionBlur>,
    pub contact_shadow: ZoneType<RenderContactShadow>,
    pub exposure: ZoneType<RenderExposure>,
    pub atmosphere: ZoneType<RenderAtmosphere>,
    pub clouds: ZoneType<RenderCloudCoverage>,
    pub audio: ZoneType<AudioSend>,
}

pub fn base() -> Fog {
    Fog {
        density: SettingOverride::inherit(0.0),
        color: SettingOverride::inherit(Vector3::ZERO),
        enabled: SettingOverride::inherit(false),
    }
}

pub fn fog(density: f32) -> Fog {
    Fog {
        density: SettingOverride::set(density),
        color: SettingOverride::set(Vector3::splat(density)),
        enabled: SettingOverride::set(true),
    }
}

pub fn audio_base() -> AudioSend {
    AudioSend {
        bus: SettingOverride::inherit("master".to_owned()),
        level: SettingOverride::inherit(0.0),
        listener_mask: SettingOverride::inherit(1),
        fade_seconds: SettingOverride::inherit(0.1),
    }
}

pub fn install_basic_world() -> World {
    let mut world = World::new();
    install_zones(&mut world);
    let registry = world.resource::<ZoneOverrideRegistry>();
    let batch = acacia_zone::engine::begin_zone_registration(&registry, "zone-tests").unwrap();
    batch.register::<Fog>().unwrap();
    batch.register::<Wind>().unwrap();
    batch.commit().unwrap();
    drop(registry);
    world
}

pub fn install_full_world() -> (World, BenchBindings) {
    let mut world = World::new();
    install_zones(&mut world);
    let registry = world.resource::<ZoneOverrideRegistry>().clone();
    let batch = acacia_zone::engine::begin_zone_registration(&registry, "zone-bench").unwrap();
    let bindings = BenchBindings {
        fog: batch.register::<Fog>().unwrap(),
        bloom: batch.register::<RenderBloom>().unwrap(),
        color_grading: batch.register::<RenderColorGrading>().unwrap(),
        tonemap: batch.register::<RenderTonemap>().unwrap(),
        dof: batch.register::<RenderDepthOfField>().unwrap(),
        motion_blur: batch.register::<RenderMotionBlur>().unwrap(),
        contact_shadow: batch.register::<RenderContactShadow>().unwrap(),
        exposure: batch.register::<RenderExposure>().unwrap(),
        atmosphere: batch.register::<RenderAtmosphere>().unwrap(),
        clouds: batch.register::<RenderCloudCoverage>().unwrap(),
        audio: batch.register::<AudioSend>().unwrap(),
    };
    batch.register::<Wind>().unwrap();
    batch.commit().unwrap();
    (world, bindings)
}

pub fn binding<T: ZoneOverride>(world: &World) -> ZoneType<T> {
    acacia_zone::engine::bind_zone_type(&world.resource::<ZoneOverrideRegistry>(), &T::schema().type_name)
        .unwrap()
        .try_into()
        .unwrap()
}
