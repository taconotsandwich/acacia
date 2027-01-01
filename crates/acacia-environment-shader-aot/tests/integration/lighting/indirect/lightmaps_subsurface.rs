use acacia_core::engine::ToScript;
use std::{path::Path, sync::Arc};

use acacia_gpu::GpuDevice;
use acacia_image::{ImageFormat, Texture};
use acacia_light3d::{LightmapData, ProbeVolumeSample};
use acacia_loader::Handle;
use acacia_material::{AcaciaSubsurfaceFeature, DiffusionProfile, PbrMaterial};
use acacia_mesh::primitives::cube_mesh;
use acacia_node::NodeInstanceSource;
use acacia_render::{AcaciaRenderer, RenderingPath};
use acacia_render3d::{GlobalIllumination, MeshFilter, MeshRenderer};
use acacia_shader::ShaderLibrary;
use glam::Vec3;

use crate::lighting::direct::scene::{LitScene, configs, shader_library};
use acacia_shader_test_support::loaded;

const EDGE: usize = 256;

fn emission_texture() -> Handle<Texture> {
    loaded(acacia_image::engine::texture_new(
        EDGE as u32,
        1,
        ImageFormat::Rgba8,
        (0..EDGE)
            .flat_map(|x| {
                if x < EDGE / 2 {
                    [255, 0, 0, 255]
                } else {
                    [0, 0, 255, 255]
                }
            })
            .collect(),
        Vec::new(),
    ))
}

fn setup(gpu: &GpuDevice, shaders: &Arc<ShaderLibrary>, samples: u32) -> (LitScene, Vec<Handle<LightmapData>>) {
    let config = configs()
        .find(|config| config.path == RenderingPath::Deferred && config.samples == samples && config.scale == 1.0)
        .unwrap();
    let mut scene = LitScene::new(gpu, shaders, config);
    scene.without_temporal_accumulation();
    let wall = scene.wall_entity();
    let mut mesh = cube_mesh();
    let uvs = acacia_mesh::engine::uvs(&mesh).to_vec();
    let uv_sets = acacia_mesh::engine::uv_sets_mut(&mut mesh);
    uv_sets.resize_with(2, Vec::new);
    uv_sets[1] = uvs;
    acacia_render3d::engine::mesh_filter_set_handle(
        &mut scene.world_mut().get_component_mut::<MeshFilter>(wall).unwrap(),
        loaded(mesh),
    );
    let source_path = "project://assets/lightmap-scattering.acacianode";
    let node = "5ae60aa1-774d-4588-9ffc-b48ae1ac7307".parse().unwrap();
    let key = LightmapData::baked_path(Path::new(source_path), node)
        .to_string_lossy()
        .into_owned();
    let values: Vec<_> = (0..EDGE)
        .map(|x| ProbeVolumeSample {
            l0: if x < EDGE / 2 {
                Vec3::new(0.8, 0.2, 0.1)
            } else {
                Vec3::new(0.1, 0.2, 0.8)
            },
            l1: [Vec3::ZERO; 3],
            validity: 1.0,
            sky_visibility: [0.0; 4],
        })
        .collect();
    let data = acacia_light3d::engine::lightmap_data_from_samples([EDGE as u32, 1], &values).unwrap();
    let (_, handles) = super::reflection_assets::packed_assets::<LightmapData>(
        &mut scene,
        source_path,
        &[key],
        &[data.encode().unwrap()],
        23,
    );
    assert_eq!(handles[0].get().as_deref(), Some(&data));
    NodeInstanceSource::register(scene.world_mut());
    scene.world_mut().add_component(
        wall,
        NodeInstanceSource {
            asset_id: None,
            source_path: source_path.into(),
            source_node: node,
            instance_root: wall,
        },
    );
    scene
        .world_mut()
        .resource_mut::<AcaciaRenderer>()
        .add_feature(Box::new(AcaciaSubsurfaceFeature::new()));
    (scene, handles)
}

fn render(
    scene: &mut LitScene,
    albedo: Vec3,
    mask: f32,
    profile: &Handle<DiffusionProfile>,
    emission: &Handle<Texture>,
    baked: bool,
    authored_emission: bool,
) -> (Vec<Vec3>, f32) {
    let wall = scene.wall_entity();
    acacia_render3d::engine::set_mesh_renderer_global_illumination(
        &mut scene.world_mut().get_component_mut::<MeshRenderer>(wall).unwrap(),
        if baked {
            GlobalIllumination::Lightmap
        } else {
            GlobalIllumination::ProbeVolumes
        },
    );
    scene.paint(
        PbrMaterial::default()
            .with_base_color(acacia_core::Color::from_linear(albedo.extend(1.0).to_script()))
            .with_metallic(0.0)
            .with_roughness(1.0)
            .with_subsurface(acacia_material::Subsurface {
                profile: Some(profile.clone()),
                mask,
                ..Default::default()
            })
            .with_emissive_color([1.0; 3])
            .with_emissive_strength(if authored_emission { 0.3 } else { 0.0 })
            .with_emissive_texture(Some(emission.clone())),
    );
    let frame = scene.render();
    let pixels = (0..frame.height)
        .flat_map(|y| (0..frame.width).map(move |x| (x, y)))
        .map(|(x, y)| frame.pixel(x, y))
        .collect();
    (pixels, frame.pre_exposure)
}

fn max_error(a: &[Vec3], b: &[Vec3]) -> f32 {
    assert!(!a.is_empty() && a.len() == b.len());
    a.iter()
        .zip(b)
        .map(|(a, b)| (*a - *b).abs().max_element())
        .fold(0.0, f32::max)
}

fn check(gpu: &GpuDevice, role: &str) {
    let shaders = shader_library(gpu);
    for samples in [1, 4] {
        let (mut scene, _handles) = setup(gpu, &shaders, samples);
        let profile = |distance| {
            loaded(acacia_material::engine::diffusion_profile_from_data(
                acacia_material::engine::DiffusionProfileData {
                    scatter_color: Vec3::new(1.0, 0.4, 0.15),
                    scatter_distance: distance,
                    ..Default::default()
                },
            ))
        };
        let narrow = profile(0.000001);
        let wide = profile(0.3);
        let emission = emission_texture();
        let albedo = Vec3::new(0.5, 0.7, 0.2);
        let mut full_baked = None;
        for mask in [0.0, 1.0, 0.35] {
            let (baked_narrow, _) = render(&mut scene, albedo, mask, &narrow, &emission, true, false);
            let (baked_wide, _) = render(&mut scene, albedo, mask, &wide, &emission, true, false);
            let (emitted_narrow, _) = render(&mut scene, albedo, mask, &narrow, &emission, false, true);
            let (emitted_wide, _) = render(&mut scene, albedo, mask, &wide, &emission, false, true);
            let (combined, exposure) = render(&mut scene, albedo, mask, &wide, &emission, true, true);
            assert!(baked_narrow.iter().any(|value| value.max_element() > 0.03));
            let red = emitted_narrow.iter().map(|value| value.x).fold(0.0, f32::max);
            let blue = emitted_narrow.iter().map(|value| value.z).fold(0.0, f32::max);
            assert!(red > 0.1 && blue > 0.1, "authored emission pattern must be visible");
            assert!(
                max_error(&emitted_narrow, &emitted_wide) < 0.005,
                "{role} {samples}x mask{mask}: authored emission must remain sharp"
            );
            let sum: Vec<_> = baked_wide.iter().zip(&emitted_wide).map(|(a, b)| *a + *b).collect();
            assert!(
                max_error(&combined, &sum) < 0.012,
                "{role} {samples}x mask{mask}: baked diffuse and sharp emission combine once"
            );
            let change = max_error(&baked_narrow, &baked_wide);
            if mask == 0.0 {
                assert!(change < 0.005);
            }
            if mask == 1.0 {
                assert!(
                    change > 0.02,
                    "{role} {samples}x: baked incident step must actually scatter: {change}"
                );
                full_baked = Some((baked_narrow.clone(), baked_wide.clone()));
                scene.set_exposure(2.0);
                let (quarter, quarter_exposure) = render(&mut scene, albedo, mask, &wide, &emission, true, true);
                assert!((quarter_exposure / exposure - 0.25).abs() < 0.0001);
                let expected: Vec<_> = combined.iter().map(|value| *value * 0.25).collect();
                assert!(max_error(&quarter, &expected) < 0.012);
                scene.set_exposure(0.0);
            }
            if mask == 0.35 {
                let (sharp, scattered) = full_baked.as_ref().unwrap();
                let expected: Vec<_> = sharp
                    .iter()
                    .zip(scattered)
                    .map(|(a, b)| *a * 0.65 + *b * 0.35)
                    .collect();
                assert!(
                    max_error(&baked_wide, &expected) < 0.012,
                    "{role} {samples}x: fractional mask must not apply albedo/mask twice"
                );
            }
            println!("li41-sss {role} {samples}x mask{mask}: visibleB/visibleE, E-sharp and E+B decomposition reached");
        }
        let (black_baked, _) = render(&mut scene, Vec3::ZERO, 1.0, &wide, &emission, true, false);
        assert!(black_baked.iter().all(|value| value.max_element() < 0.0001));
        let (emitted, _) = render(&mut scene, Vec3::ZERO, 1.0, &wide, &emission, false, true);
        let (combined, _) = render(&mut scene, Vec3::ZERO, 1.0, &wide, &emission, true, true);
        assert!(max_error(&emitted, &combined) < 0.005);
        println!("li41-sss {role} {samples}x: zero-albedo and exposure-once controls reached");
    }
}

#[test]
fn lightmap_diffuse_scatters_while_authored_emission_stays_sharp() {
    if let Some(gpu) = acacia_gpu_test_support::linked_gpu() {
        check(&gpu, "native");
    }
    if let Some(gpu) = acacia_shader_test_support::portable_gpu() {
        check(&gpu, "portable");
    }
}
