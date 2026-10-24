use acacia_app::Time;
use acacia_ecs::World;
use acacia_render::camera::CurrentRenderCameraOutput;
use glam::Vec3;

use crate::atmosphere_luts::{atmosphere_lights, GpuSkyLight};
use crate::{Atmosphere, VolumetricClouds};

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub(super) struct GpuClouds {
    pub layer: [f32; 4],
    pub optics: [f32; 4],
    pub offset: [f32; 4],
    pub lights: [GpuSkyLight; 2],
}

const _: () = assert!(std::mem::size_of::<GpuClouds>() == 112);

impl GpuClouds {
    pub(super) fn for_view(
        world: &World,
        clouds: &VolumetricClouds,
        atmosphere: Option<&Atmosphere>,
    ) -> Self {
        let pre_exposure = world
            .get_resource::<CurrentRenderCameraOutput>()
            .map_or(1.0, |view| view.pre_exposure);
        let time = world
            .get_resource::<Time>()
            .map_or(0.0, |time| time.total_secs());
        let sea_level = atmosphere.map_or(0.0, |atmosphere| atmosphere.sea_level);
        let lights = atmosphere_lights(world, pre_exposure).map(|light| {
            let transmission = atmosphere.map_or(Vec3::ONE, |atmosphere| {
                let radius = atmosphere.planet_radius
                    + (clouds.bottom_altitude + clouds.thickness * 0.5) * 0.001;
                atmosphere
                    .medium()
                    .transmittance_to_top(radius, light.direction().y)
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
