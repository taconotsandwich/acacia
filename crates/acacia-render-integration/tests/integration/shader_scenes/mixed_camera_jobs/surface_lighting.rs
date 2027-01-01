use std::f32::consts::PI;

use acacia_app::App;
use acacia_ecs::engine::world_transform_3d;
#[cfg(feature = "acacia-environment3d")]
use acacia_environment::{EnvironmentPlugin, VolumetricFog};
use acacia_light3d::DirectionalLight3D;
#[cfg(feature = "acacia-environment3d")]
use acacia_post::{AcaciaVolumetricFeature, VolumetricConfig};
#[cfg(feature = "acacia-environment3d")]
use acacia_render::AcaciaRenderer;
#[cfg(feature = "acacia-environment3d")]
use glam::UVec3;
use glam::{Quat, Vec3};

use super::Extra;
use super::emissive::default_pre_exposure;

/// A sun shining along -z, onto the face of the box the camera sees, as bright
/// as the default exposure maps to white.
pub(super) fn sun(app: &mut App) {
    let sun = app.world.spawn();
    app.world.add_component(
        sun,
        DirectionalLight3D::default()
            .with_intensity(1.0 / default_pre_exposure())
            .unwrap()
            .with_casts_shadows(false),
    );
    app.world.add_component(
        sun,
        world_transform_3d(Vec3::ZERO, Quat::from_rotation_y(PI), Vec3::ONE),
    );
}

pub(super) const SUN: Extra = Extra {
    registries: &[],
    setup: sun,
};

#[cfg(feature = "acacia-environment3d")]
pub(super) const FOG: Extra = Extra {
    registries: &[],
    setup: |app| {
        app.add_plugin(EnvironmentPlugin);
        let entity = app.world.spawn();
        app.world.add_component(
            entity,
            VolumetricFog::default()
                .with_density(0.02)
                .unwrap()
                .with_anisotropy(0.3)
                .unwrap(),
        );
        let mut pipeline = app.world.resource_mut::<AcaciaRenderer>();
        pipeline.add_feature(Box::new(AcaciaVolumetricFeature::with_config(VolumetricConfig {
            grid_size: UVec3::new(16, 16, 32),
            ..Default::default()
        })));
    },
};
