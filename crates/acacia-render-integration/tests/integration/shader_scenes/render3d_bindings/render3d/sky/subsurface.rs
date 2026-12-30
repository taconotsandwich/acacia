//! Actual scene rendering through the authored per-output subsurface pass.
use super::surface::SurfaceScene;

use acacia_app::App;
use acacia_core::MaterialPipelineKind;
use acacia_gpu::GpuDevice;
use acacia_image::ImageFormat;
use acacia_light3d::AtmosphereLight;
use acacia_material::{AcaciaSubsurfaceFeature, MaterialStore, PbrMaterial};
use acacia_render::{AcaciaRenderer, RenderingPath};
use glam::Vec3;

use acacia_shader_test_support::loaded;

fn setup(app: &mut App, enabled: bool, distance: f32) {
    let profile = loaded(acacia_material::engine::diffusion_profile_from_data(
        acacia_material::engine::DiffusionProfileData {
            scatter_color: Vec3::new(1.0, 0.4, 0.15),
            scatter_distance: distance,
            ..Default::default()
        },
    ));
    // A change in incident irradiance, rather than in albedo: the gather must
    // spread the former and apply the destination's albedo only afterwards.
    let pixels: Vec<u8> = (0..64)
        .flat_map(|x| {
            if x < 32 {
                [128, 128, 255, 255]
            } else {
                [218, 128, 218, 255]
            }
        })
        .collect();
    let normal = loaded(acacia_image::engine::texture_new(
        64,
        1,
        ImageFormat::Rgba8,
        pixels,
        Vec::new(),
    ));
    let ids: Vec<_> = app.world.resource::<MaterialStore>().iter().map(|(id, _)| id).collect();
    for id in ids {
        if let Some(material) = app.world.resource_mut::<MaterialStore>().get_mut::<PbrMaterial>(id) {
            let mut subsurface = material.subsurface();
            subsurface.profile = Some(profile.clone());
            material.set_subsurface(subsurface);
            material.set_normal_texture(Some(normal.clone()));
            material.set_roughness(1.0);
        }
    }
    let mut pipeline = app.world.resource_mut::<AcaciaRenderer>();
    pipeline.shape_for(Some(RenderingPath::Deferred));
    if enabled {
        pipeline.add_feature(Box::new(AcaciaSubsurfaceFeature::new()));
    }
}

pub fn diffusion_spreads_incident_light(gpu: &GpuDevice) {
    let shaders = super::physical::library(gpu);
    for samples in [1, 4] {
        let scene = SurfaceScene {
            samples,
            scale: 1.0,
            forward: false,
            transmission: 0.0,
            kind: MaterialPipelineKind::Pbr,
            altitude: 0.0,
            role: AtmosphereLight::None,
            base_color: [0.5, 0.5, 0.5, 1.0],
        };
        let narrow = scene.render_pixels(gpu, &shaders, false, |app| setup(app, true, 0.000001));
        let wide = scene.render_pixels(gpu, &shaders, false, |app| setup(app, true, 0.2));
        assert_eq!(narrow.len(), 32 * 32 * 4);
        assert_eq!(wide.len(), narrow.len());
        let columns: Vec<f32> = (12..20)
            .map(|x| (12..20).map(|y| f32::from(narrow[(y * 32 + x) * 4])).sum::<f32>() / 8.0)
            .collect();
        let darkest = columns.iter().copied().fold(f32::INFINITY, f32::min);
        let brightest = columns.iter().copied().fold(0.0, f32::max);
        eprintln!("SSS fixture interior {samples}x: {columns:?}");
        assert!(
            darkest > 20.0 && brightest - darkest >= 5.0,
            "fixture setup must show a lit interior face and normal-induced irradiance contrast before testing diffusion: {columns:?}"
        );
        let changed = narrow
            .as_chunks::<4>()
            .0
            .iter()
            .zip(wide.as_chunks::<4>().0.iter())
            .filter(|(a, b)| a[..3] != b[..3])
            .count();
        let total: u32 = narrow.iter().zip(&wide).map(|(a, b)| u32::from(a.abs_diff(*b))).sum();
        eprintln!("SSS {samples}x: profile-dependent pixels={changed}, total difference={total}");
        assert!(
            changed >= 16 && total >= 100,
            "a physically wider profile must spread incident light across the normal boundary; changed={changed}, difference={total}"
        );
    }
}
