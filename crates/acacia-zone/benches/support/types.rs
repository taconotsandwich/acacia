use acacia_ecs::World;
use glam::Vec3;

use super::zone_api::{ZoneOverride, ZoneOverrideRegistry, ZoneRange, ZoneType, ZoneValue, Zones};

#[derive(Debug, Clone, PartialEq, Default, acacia_derive::ZoneOverride)]
#[zone_override(type_name = "acacia.zone.tests.Fog", resolve_mode = Ordered)]
pub struct Fog {
    #[zone_field(blend = Lerp)]
    pub density: ZoneValue<f32>,
    #[zone_field(blend = Lerp)]
    pub color: ZoneValue<Vec3>,
    #[zone_field(blend = Step)]
    pub enabled: ZoneValue<bool>,
}

#[derive(Debug, Clone, PartialEq, Default, acacia_derive::ZoneOverride)]
#[zone_override(type_name = "acacia.zone.tests.Wind", resolve_mode = Ordered)]
pub struct Wind {
    #[zone_field(blend = Lerp)]
    pub speed: ZoneValue<f32>,
}

#[derive(Debug, Clone, PartialEq, Default, acacia_derive::ZoneOverride)]
#[zone_override(type_name = "acacia.zone.bench.Bloom", resolve_mode = Ordered)]
pub struct RenderBloom {
    #[zone_field(blend = Step)]
    pub enabled: ZoneValue<bool>,
    #[zone_field(blend = Lerp, range = ZoneRange { min: Some(0.0), max: Some(1000.0) })]
    pub threshold: ZoneValue<f32>,
    #[zone_field(blend = Lerp, range = ZoneRange { min: Some(0.0), max: Some(1000.0) })]
    pub intensity: ZoneValue<f32>,
    #[zone_field(blend = Lerp, range = ZoneRange { min: Some(0.0), max: Some(1.0) })]
    pub scatter: ZoneValue<f32>,
}

#[derive(Debug, Clone, PartialEq, Default, acacia_derive::ZoneOverride)]
#[zone_override(type_name = "acacia.zone.bench.ColorGrading", resolve_mode = Ordered)]
pub struct RenderColorGrading {
    #[zone_field(blend = Step)]
    pub enabled: ZoneValue<bool>,
    #[zone_field(blend = Lerp, units = "stops", range = ZoneRange { min: Some(-10.0), max: Some(10.0) })]
    pub post_exposure: ZoneValue<f32>,
    #[zone_field(blend = Lerp, range = ZoneRange { min: Some(0.0), max: Some(4.0) })]
    pub contrast: ZoneValue<f32>,
    #[zone_field(blend = Lerp, range = ZoneRange { min: Some(0.0), max: Some(4.0) })]
    pub saturation: ZoneValue<f32>,
    #[zone_field(blend = Lerp, range = ZoneRange { min: Some(-1.0), max: Some(1.0) })]
    pub temperature: ZoneValue<f32>,
    #[zone_field(blend = Lerp, range = ZoneRange { min: Some(-1.0), max: Some(1.0) })]
    pub tint: ZoneValue<f32>,
}

#[derive(Debug, Clone, PartialEq, Default, acacia_derive::ZoneOverride)]
#[zone_override(type_name = "acacia.zone.bench.Tonemap", resolve_mode = Ordered)]
pub struct RenderTonemap {
    #[zone_field(blend = Lerp)]
    pub contrast: ZoneValue<f32>,
}

#[derive(Debug, Clone, PartialEq, Default, acacia_derive::ZoneOverride)]
#[zone_override(type_name = "acacia.zone.bench.DepthOfField", resolve_mode = Ordered)]
pub struct RenderDepthOfField {
    #[zone_field(blend = Step)]
    pub enabled: ZoneValue<bool>,
    #[zone_field(blend = Lerp, range = ZoneRange { min: Some(0.0), max: Some(1000.0) })]
    pub max_blur_radius: ZoneValue<f32>,
}

#[derive(Debug, Clone, PartialEq, Default, acacia_derive::ZoneOverride)]
#[zone_override(type_name = "acacia.zone.bench.MotionBlur", resolve_mode = Ordered)]
pub struct RenderMotionBlur {
    #[zone_field(blend = Step)]
    pub enabled: ZoneValue<bool>,
    #[zone_field(blend = Lerp, range = ZoneRange { min: Some(0.0), max: Some(1.0) })]
    pub amount: ZoneValue<f32>,
    #[zone_field(blend = Lerp, range = ZoneRange { min: Some(0.0), max: Some(1000.0) })]
    pub max_blur_radius: ZoneValue<f32>,
}

#[derive(Debug, Clone, PartialEq, Default, acacia_derive::ZoneOverride)]
#[zone_override(type_name = "acacia.zone.bench.ContactShadows", resolve_mode = Ordered)]
pub struct RenderContactShadow {
    #[zone_field(blend = Lerp, units = "world units", range = ZoneRange { min: Some(0.0), max: Some(1000.0) })]
    pub length: ZoneValue<f32>,
    #[zone_field(blend = Lerp, units = "world units", range = ZoneRange { min: Some(0.0), max: Some(1000.0) })]
    pub max_distance: ZoneValue<f32>,
    #[zone_field(blend = Lerp, units = "world units", range = ZoneRange { min: Some(0.0), max: Some(1000.0) })]
    pub thickness: ZoneValue<f32>,
}

#[derive(Debug, Clone, PartialEq, Default, acacia_derive::ZoneOverride)]
#[zone_override(type_name = "acacia.zone.bench.Exposure", resolve_mode = Ordered)]
pub struct RenderExposure {
    #[zone_field(blend = Lerp, units = "EV100")]
    pub ev100: ZoneValue<f32>,
    #[zone_field(blend = Lerp, units = "stops")]
    pub compensation: ZoneValue<f32>,
    #[zone_field(blend = Lerp, units = "EV100")]
    pub min_ev100: ZoneValue<f32>,
    #[zone_field(blend = Lerp, units = "EV100")]
    pub max_ev100: ZoneValue<f32>,
}

#[derive(Debug, Clone, PartialEq, Default, acacia_derive::ZoneOverride)]
#[zone_override(type_name = "acacia.zone.bench.Atmosphere", resolve_mode = Ordered)]
pub struct RenderAtmosphere {
    #[zone_field(blend = Step)]
    pub enabled: ZoneValue<bool>,
    #[zone_field(blend = Lerp, units = "m")]
    pub sea_level: ZoneValue<f32>,
    #[zone_field(blend = Lerp, units = "km", range = ZoneRange { min: Some(0.0), max: Some(1.0e6) })]
    pub planet_radius: ZoneValue<f32>,
    #[zone_field(blend = Lerp, units = "km", range = ZoneRange { min: Some(0.0), max: Some(1.0e5) })]
    pub thickness: ZoneValue<f32>,
    #[zone_field(blend = Lerp, range = ZoneRange { min: Some(0.0), max: Some(100.0) })]
    pub haze: ZoneValue<f32>,
    #[zone_field(blend = Lerp)]
    pub rayleigh: ZoneValue<Vec3>,
    #[zone_field(blend = Lerp)]
    pub mie: ZoneValue<Vec3>,
    #[zone_field(blend = Lerp)]
    pub ozone: ZoneValue<Vec3>,
    #[zone_field(blend = Lerp)]
    pub ground_albedo: ZoneValue<Vec3>,
}

#[derive(Debug, Clone, PartialEq, Default, acacia_derive::ZoneOverride)]
#[zone_override(type_name = "acacia.zone.bench.VolumetricClouds", resolve_mode = Ordered)]
pub struct RenderCloudCoverage {
    #[zone_field(blend = Lerp, range = ZoneRange { min: Some(0.0), max: Some(1.0) })]
    pub coverage: ZoneValue<f32>,
}

#[derive(Debug, Clone, PartialEq, Default, acacia_derive::ZoneOverride)]
#[zone_override(type_name = "acacia.zone.bench.AudioSend", resolve_mode = Normalized)]
pub struct AudioSend {
    #[zone_field(blend = Step, name_scope = "audio.bus")]
    pub bus: ZoneValue<String>,
    #[zone_field(blend = Lerp, range = ZoneRange { min: Some(0.0), max: Some(1.0) })]
    pub level: ZoneValue<f32>,
    #[zone_field(blend = Step)]
    pub listener_mask: ZoneValue<u32>,
    #[zone_field(blend = Lerp, units = "s", range = ZoneRange { min: Some(0.0), max: Some(10.0) })]
    pub fade_seconds: ZoneValue<f32>,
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
        density: ZoneValue::inherit(0.0),
        color: ZoneValue::inherit(Vec3::ZERO),
        enabled: ZoneValue::inherit(false),
    }
}

pub fn fog(density: f32) -> Fog {
    Fog {
        density: ZoneValue::set(density),
        color: ZoneValue::set(Vec3::splat(density)),
        enabled: ZoneValue::set(true),
    }
}

pub fn audio_base() -> AudioSend {
    AudioSend {
        bus: ZoneValue::inherit("master".to_owned()),
        level: ZoneValue::inherit(0.0),
        listener_mask: ZoneValue::inherit(1),
        fade_seconds: ZoneValue::inherit(0.1),
    }
}

pub fn install_basic_world() -> World {
    let mut world = World::new();
    Zones::install(&mut world);
    let registry = world.resource::<ZoneOverrideRegistry>();
    let batch = registry.begin_registration("zone-tests").unwrap();
    batch.register::<Fog>().unwrap();
    batch.register::<Wind>().unwrap();
    batch.commit().unwrap();
    drop(registry);
    world
}

pub fn install_full_world() -> (World, BenchBindings) {
    let mut world = World::new();
    Zones::install(&mut world);
    let registry = world.resource::<ZoneOverrideRegistry>().clone();
    let batch = registry.begin_registration("zone-bench").unwrap();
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
    world
        .resource::<ZoneOverrideRegistry>()
        .bind(&T::schema().type_name)
        .unwrap()
        .try_into()
        .unwrap()
}
