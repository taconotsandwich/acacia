use acacia_gpu::{api::BufferInitDescriptor, BufferUsages, GpuDevice};
use acacia_light3d::{EnvironmentLighting, IblBrdfLut, IblPrefilteredEnv};
use acacia_material::PbrMaterial;
use glam::Vec3;

use crate::lighting::direct::scene::{configs, shader_library, LitScene};

fn check_sky(gpu: &GpuDevice) {
    let shaders = shader_library(gpu);
    for config in configs() {
        let mut scene = LitScene::new(gpu, &shaders, config);
        scene.paint(PbrMaterial::default());
        let dark = scene.render();
        assert!(
            dark.pixel(dark.width / 2, dark.height / 2).max_element() < 0.0001,
            "{config}: an unlit scene must have no ambient light"
        );
        scene
            .world_mut()
            .insert_resource(IblBrdfLut::new(gpu, &shaders).unwrap());
        let mut coefficients = [[0.0f32; 4]; 9];
        coefficients[0] = [2.0, 3.0, 4.0, 0.0];
        coefficients[3] = [0.5, -0.5, 1.0, 0.0];
        coefficients[6] = [0.25, 0.5, -0.5, 0.0];
        let environment = EnvironmentLighting {
            cube: IblPrefilteredEnv::new_empty(gpu).unwrap(),
            sh: gpu
                .create_buffer_init(&BufferInitDescriptor {
                    label: Some("sky irradiance fixture"),
                    contents: bytemuck::cast_slice(&coefficients),
                    usage: BufferUsages::UNIFORM,
                })
                .unwrap(),
            version: 1,
        };
        scene.world_mut().insert_resource(environment);
        let frame = scene.render();
        // At the wall's +Z normal: c0 + c3 + 2*c6, already irradiance/pi.
        // The almost normal-incidence dielectric Fresnel is 0.04.
        let expected = Vec3::new(3.0, 3.5, 4.0) * 0.96 * frame.pre_exposure;
        let got = frame.pixel(frame.width / 2, frame.height / 2);
        assert!(
            (got - expected).abs().max_element() < 0.012,
            "{config}: folded sky SH got {got:?}, expected {expected:?}"
        );
        scene.world_mut().remove_resource::<EnvironmentLighting>();
        let removed = scene.render();
        assert!(
            removed
                .pixel(removed.width / 2, removed.height / 2)
                .max_element()
                < 0.0001,
            "{config}: removing the sky must remove its irradiance"
        );
    }
}

#[test]
fn sky_sh_lights_both_paths_and_absence_is_dark() {
    if let Some(gpu) = acacia_gpu_test_support::linked_gpu() {
        check_sky(&gpu);
    }
    if let Some(gpu) = crate::render3d_bindings::render3d::portable_gpu() {
        check_sky(&gpu);
    }
}
