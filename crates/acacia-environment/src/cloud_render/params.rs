use acacia_app::Time;
use acacia_core::engine::ToGlam;
use acacia_ecs::World;
use glam::Vec3;

use crate::atmosphere_luts::{GpuSkyLight, atmosphere_lights};
use crate::{Atmosphere, VolumetricClouds};

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct GpuClouds {
    pub layer: [f32; 4],
    pub optics: [f32; 4],
    pub offset: [f32; 4],
    pub lights: [GpuSkyLight; 2],
}

const _: () = assert!(std::mem::size_of::<GpuClouds>() == 112);

impl GpuClouds {
    pub(crate) fn for_scene(
        world: &World,
        clouds: &VolumetricClouds,
        atmosphere: Option<&Atmosphere>,
        pre_exposure: f32,
    ) -> Self {
        let time = world.get_resource::<Time>().map_or(0.0, |time| time.elapsed_time());
        let sea_level = atmosphere.map_or(0.0, |atmosphere| atmosphere.sea_level);
        let lights = atmosphere_lights(world, pre_exposure).map(|light| {
            let transmission = atmosphere.map_or(Vec3::ONE, |atmosphere| {
                let radius = atmosphere.planet_radius + (clouds.bottom_altitude + clouds.thickness * 0.5) * 0.001;
                atmosphere
                    .medium()
                    .transmittance_to_top(radius, light.direction().y)
                    .to_glam()
            });
            GpuSkyLight::new(light.direction(), light.illuminance() * transmission)
        });
        Self {
            layer: [
                sea_level + clouds.bottom_altitude,
                clouds.thickness,
                clouds.coverage,
                clouds.cloud_type,
            ],
            optics: [clouds.extinction, clouds.scattering_albedo, 100_000.0, 64.0],
            offset: [
                (f64::from(clouds.wind.x) * time).rem_euclid(100_000.0) as f32,
                0.0,
                (f64::from(clouds.wind.y) * time).rem_euclid(100_000.0) as f32,
                pre_exposure,
            ],
            lights,
        }
    }
}
