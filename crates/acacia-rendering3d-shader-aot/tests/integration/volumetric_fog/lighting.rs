use super::*;
use acacia_light3d::{AtmosphereTransmittance, EnvironmentLighting, IblPrefilteredEnv};

pub(super) struct FogLightRole(pub u32);
impl Resource for FogLightRole {}

fn environment(gpu: &GpuDevice, coefficients: [[f32; 4]; 9]) -> EnvironmentLighting {
    EnvironmentLighting {
        cube: IblPrefilteredEnv::new_empty(gpu).unwrap(),
        sh: gpu
            .create_buffer_init(&BufferInitDescriptor {
                label: Some("fog_test_sky_sh"),
                contents: bytemuck::cast_slice(&coefficients),
                usage: BufferUsages::UNIFORM,
            })
            .unwrap(),
        version: 1,
    }
}

fn scene(light: [[f32; 4]; 4]) -> FogScene {
    FogScene {
        color: Vec3::ZERO,
        left_depth: 30.0,
        right_depth: 30.0,
        light,
    }
}

fn center(pixels: &[[f32; 4]]) -> Vec3 {
    Vec3::from_slice(&pixels[(SIZE * SIZE / 2 + SIZE / 2) as usize][..3])
}

fn scattering_integral() -> f32 {
    let extinction = (ABSORPTION + SCATTERING) * DENSITY;
    PRE_EXPOSURE * SCATTERING * DENSITY / extinction * (1.0 - (-extinction * 30.0).exp())
}

#[test]
fn fog_reads_sky_irradiance_and_clears_it_when_the_sky_disappears() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let shaders = shader_library(&gpu);
    // Recreate each sample count while retaining the device and its pipeline cache.
    for samples in [1, 1, 4, 4] {
        let mut dark = SUN;
        dark[2][3] = 0.0;
        let (mut app, pixels) = fog_app(&gpu, &shaders, samples, scene(dark), fog());
        let mut sh = [[0.0; 4]; 9];
        sh[0] = [0.8, 0.4, 0.2, 0.0];
        app.add_resource(environment(&gpu, sh));
        let actual = center(&run_frame(&gpu, &mut app, &pixels));
        let expected = Vec3::new(0.8, 0.4, 0.2) * scattering_integral();
        let error = (actual - expected).abs().max_element();
        eprintln!("fog sky {samples}x actual={actual:?} expected={expected:?} error={error}");
        assert!(error <= 0.0009, "sky radiance must reach the fog");
        app.world.remove_resource::<EnvironmentLighting>();
        assert_eq!(center(&run_frame(&gpu, &mut app, &pixels)), Vec3::ZERO);
    }
}

#[test]
fn fog_uses_the_current_atmosphere_light_transmission() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let shaders = shader_library(&gpu);
    for samples in [1, 4] {
        for role in [1, 2] {
            let (mut app, pixels) = fog_app(&gpu, &shaders, samples, scene(SUN), fog());
            app.add_resource(FogLightRole(role));
            for tint in [Vec3::new(0.8, 0.3, 0.1), Vec3::ONE, Vec3::ZERO] {
                let mut transmission = AtmosphereTransmittance::default();
                transmission.lights[(role - 1) as usize] = tint.extend(0.0).to_array();
                app.add_resource(transmission);
                let actual = center(&run_frame(&gpu, &mut app, &pixels));
                let expected = tint * (SUN_INTENSITY / (4.0 * PI) * scattering_integral());
                let error = (actual - expected).abs().max_element();
                eprintln!("fog sunlight {samples}x role={role} error={error}");
                assert!(
                    error <= 0.0009,
                    "sunlight must use the current view's transmission"
                );
            }
        }
    }
}

#[test]
fn fog_phase_tracks_the_light_direction_and_anisotropy() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let shaders = shader_library(&gpu);
    for samples in [1, 4] {
        for g in [-0.5_f32, 0.0, 0.5] {
            for sign in [-1.0_f32, 1.0] {
                let mut sun = SUN;
                sun[1] = [0.0, 0.0, -sign, 0.0];
                let config = fog();
                let (mut app, pixels) = fog_app(&gpu, &shaders, samples, scene(sun), config);
                app.world
                    .resource_mut::<acacia_render3d::VolumetricMedium>()
                    .anisotropy = g;
                let actual = center(&run_frame(&gpu, &mut app, &pixels)).x;
                let phase = (1.0 - g * g) / (4.0 * PI * (1.0 + g * g - 2.0 * g * sign).powf(1.5));
                let expected = SUN_INTENSITY * phase * scattering_integral();
                let error = (actual - expected).abs();
                eprintln!("fog phase {samples}x g={g} direction={sign} error={error}");
                assert!(error <= 0.007, "fog must scatter with the authored phase");
            }
        }
    }
}

#[test]
fn fog_convolves_directional_sky_irradiance_with_its_phase() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let shaders = shader_library(&gpu);
    let mut dark = SUN;
    dark[2][3] = 0.0;
    for g in [-0.5_f32, 0.0, 0.5] {
        let (mut app, pixels) = fog_app(&gpu, &shaders, 1, scene(dark), fog());
        app.world
            .resource_mut::<acacia_render3d::VolumetricMedium>()
            .anisotropy = g;
        let mut sh = [[0.0; 4]; 9];
        sh[0] = [0.8, 0.8, 0.8, 0.0];
        sh[3] = [0.2, 0.2, 0.2, 0.0];
        sh[6] = [0.05, 0.05, 0.05, 0.0];
        app.add_resource(environment(&gpu, sh));
        let actual = center(&run_frame(&gpu, &mut app, &pixels)).x;
        let expected = (0.8 + 0.2 * 1.5 * g + 0.05 * 2.0 * 4.0 * g * g) * scattering_integral();
        let error = (actual - expected).abs();
        eprintln!("fog SH phase g={g} actual={actual} expected={expected} error={error}");
        assert!(error <= 0.0009);
    }
}
