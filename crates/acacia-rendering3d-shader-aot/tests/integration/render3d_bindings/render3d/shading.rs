//! The deferred lighting pass and forward PBR light a surface through the
//! same `shaders/pbr/shading` functions.

use super::*;
use acacia_core::Vector4;
use acacia_gpu::GpuBindGroupId;
use acacia_material::material::MATERIAL_FLAG_TRANSMISSION;
use acacia_material::{Environment, GpuLight3D, PbrMaterial, PbrPass, PbrVariantKey, SceneColorTarget};
use geometry::{SIZE, Target};

/// The model and material groups drawing `material` on the fixture triangle.
fn pbr_groups(fixture: &mut Fixture, material: &PbrMaterial) -> [GpuBindGroupId; 2] {
    let gpu = fixture.gpu.clone();
    let (_, model) = acacia_render3d::create_instance_records_binding(
        &gpu,
        &mut fixture.buffers,
        &mut fixture.groups,
        fixture.init.model_bg_layout,
        &[geometry::instance(0.0)],
    )
    .unwrap();
    let (_, material) = acacia_material::engine::pbr_create_bind_group(
        material,
        &gpu,
        &mut fixture.buffers,
        &mut fixture.groups,
        &fixture.textures,
        &fixture.samplers,
        fixture.init.pbr_material_bg_layout,
        fixture.init.white_fallback_texture,
        fixture.init.material_sampler,
    );
    [model, material]
}

/// The centre pixel of the fixture triangle drawn by `pipeline` with the
/// `scene` groups 0 and 1 and the model and material `groups`.
fn draw_pbr(
    fixture: &Fixture,
    pipeline: &api::RenderPipeline,
    [camera, lighting]: [&api::BindGroup; 2],
    [model, material]: [GpuBindGroupId; 2],
) -> [u8; 4] {
    let target = Target::new(&fixture.gpu);
    let groups = [
        camera,
        lighting,
        fixture.groups.get_group(model).unwrap(),
        fixture.groups.get_group(material).unwrap(),
    ];
    fixture
        .gpu
        .submit(fixture.encode(&target, pipeline, groups, 0..1))
        .unwrap();
    target.center(&fixture.gpu)
}

/// The camera group and the forward lighting group, which forward PBR
/// reads as groups 0 and 1.
fn forward_scene(fixture: &Fixture, sources: &LightingSources<'_>) -> (api::BindGroup, api::BindGroup) {
    let camera = fixture
        .init
        .camera_ub
        .transparent_bind_group(&fixture.gpu, &fixture.buffers, &fixture.groups)
        .unwrap();
    let lighting = fixture.lighting(fixture.init.pbr_pipeline.forward_lighting, sources);
    (camera, lighting)
}

/// Glass drawn blended reflects the same ambient light as glass drawn by the
/// transmissive pass: the half it transmits reflects none.
pub fn blended_glass_reflects_the_ambient_transmissive_glass_does(fixture: &mut Fixture) {
    let glass = PbrMaterial::default()
        .with_base_color(acacia_core::Color::WHITE)
        .with_metallic(0.0)
        .with_transmission(acacia_material::Transmission {
            factor: 0.5,
            ..Default::default()
        })
        .with_lobe_flags(MATERIAL_FLAG_TRANSMISSION);
    let groups = pbr_groups(fixture, &glass);
    let sky = crate::uniform_sky::uniform_sky(&fixture.gpu, 0.03);
    let sources = LightingSources {
        environment: Some(Environment {
            prefiltered: None,
            irradiance: Some(&sky.sh),
            reflection_probes: None,
        }),
        ..fixture.light_sources()
    };
    let (camera, lighting) = forward_scene(fixture, &sources);
    let blended = draw_pbr(
        fixture,
        &fixture
            .init
            .pbr_pipeline
            .builtin()
            .lookup(PbrVariantKey {
                pass: PbrPass::Transparent,
                crossfade: false,
                double_sided: false,
            })
            .expect("blended glass pipeline"),
        [&camera, &lighting],
        groups,
    );

    // A black scene behind the glass, so only the light it reflects shows.
    let gpu = &fixture.gpu;
    let pyramid = SceneColorTarget::new(gpu, &fixture.shaders, SIZE, SIZE).unwrap();
    let black = scene::sampled_texture(gpu, [0, 0, 0, 255]).create_view(&Default::default());
    let mut encoder = gpu.create_command_encoder(&api::CommandEncoderDescriptor {
        label: Some("black_scene_pyramid"),
    });
    {
        let mut pass = encoder.begin_compute_pass(&api::ComputePassDescriptor::default());
        pyramid.record_build(gpu, &mut pass, &black).unwrap();
    }
    gpu.submit(encoder.finish()).unwrap();
    let scene = pyramid
        .fragment_bind_group(
            gpu,
            &fixture.init.pbr_pipeline.scene_color_bg_layout,
            &fixture.init.camera_ub,
            &fixture.buffers,
            None,
        )
        .unwrap();
    let lighting = fixture.lighting(fixture.init.pbr_pipeline.transmissive_lighting, &sources);
    let transmissive = draw_pbr(
        fixture,
        &fixture
            .init
            .pbr_pipeline
            .builtin()
            .lookup(PbrVariantKey {
                pass: PbrPass::ForwardTransmissive,
                crossfade: false,
                double_sided: false,
            })
            .expect("transmissive glass pipeline"),
        [&scene, &lighting],
        groups,
    );

    assert!(transmissive[0] > 0, "the glass reflects the ambient: {transmissive:?}");
    assert_eq!(
        blended[..3],
        transmissive[..3],
        "blended glass {blended:?} reflects the ambient transmissive glass {transmissive:?} does"
    );
}

/// The G-buffer of a surface facing the camera: albedo (0.8, 0.6, 0.4)
/// with the dielectric F0 of 0.04 (51 = 255 * sqrt(0.04)), normal +Z, full
/// occlusion, metallic 64/255, roughness 128/255 and no emission. The depth
/// buffer under it holds NDC depth 0.5.
const GBUFFER: [[u8; 4]; 4] = [[204, 153, 102, 51], [0, 0, 255, 255], [64, 128, 0, 255], [0, 0, 0, 0]];

/// A directional, a point and a spot light, none shadowed. The deferred pass
/// rebuilds the sampled pixel's position mirrored in y from where forward
/// rasterizes it, so the point and spot lights sit straight above the pixel
/// and the directional light has no y component: both positions then see
/// the same light directions and distances.
fn three_lights() -> [GpuLight3D; 3] {
    let light = |position_range, direction_type, spot_angles| {
        GpuLight3D {
            position_range,
            direction_type,
            color_intensity: [1.0, 0.9, 0.8, 0.5],
            spot_angles,
            shape: [0.0; 4],
            params: [0; 4],
            extra: GpuLight3D::DEFAULT_EXTRA,
        }
        .without_shadow()
    };
    [
        light([0.0; 4], [-0.4, 0.0, -1.0, 0.0], [0.0; 4]),
        light([0.0, 0.0, 1.5, 10.0], [0.0, 0.0, 0.0, 1.0], [0.0; 4]),
        light([0.0, 0.0, 2.0, 10.0], [0.0, 0.0, -1.0, 2.0], [0.95, 0.85, 0.0, 0.0]),
    ]
}

/// Upload `lights` as the scene's lights.
fn upload(fixture: &mut Fixture, lights: &[GpuLight3D]) {
    let mut uploads = acacia_gpu::FrameUploadBatch::new();
    fixture
        .init
        .light_buffer
        .upload_lights(&mut uploads, &fixture.buffers, lights);
    uploads.submit(&fixture.gpu).unwrap();
}

/// The model and material groups of the surface [`GBUFFER`] holds.
fn surface_groups(fixture: &mut Fixture) -> [GpuBindGroupId; 2] {
    let surface = PbrMaterial::default()
        .with_base_color(acacia_core::Color::from_linear(Vector4::new(0.8, 0.6, 0.4, 1.0)))
        .with_metallic(64.0 / 255.0)
        .with_roughness(128.0 / 255.0);
    pbr_groups(fixture, &surface)
}

/// The centre pixels the deferred pass and forward PBR, drawing the
/// surface `groups` hold, shade with the lighting `sources`.
fn shade(fixture: &Fixture, groups: [GpuBindGroupId; 2], sources: &LightingSources<'_>) -> [[u8; 4]; 2] {
    let deferred = deferred::lit_pixel(fixture, GBUFFER, sources);
    let camera = fixture.groups.get_group(fixture.init.camera_ub.bind_group).unwrap();
    let pipelines = &fixture.init.pbr_pipeline;
    let lighting = fixture.lighting(pipelines.opaque_lighting, sources);
    let forward = draw_pbr(
        fixture,
        &pipelines
            .builtin()
            .lookup(PbrVariantKey {
                pass: PbrPass::ForwardOpaque,
                crossfade: false,
                double_sided: false,
            })
            .expect("forward opaque shading pipeline"),
        [camera, &lighting],
        groups,
    );
    [deferred, forward]
}

fn near(a: [u8; 4], b: [u8; 4]) -> bool {
    a.iter().zip(b).all(|(&a, b)| a.abs_diff(b) <= 1)
}

/// The surface of [`GBUFFER`] under [`three_lights`] shades to the same
/// pixel deferred and forward, within one step of rounding, with no sky.
pub fn deferred_and_forward_pbr_light_a_surface_alike(fixture: &mut Fixture) {
    upload(fixture, &three_lights());
    let groups = surface_groups(fixture);
    let [deferred, forward] = shade(fixture, groups, &fixture.light_sources());
    assert!(
        near(deferred, [112, 80, 51, 255]),
        "the deferred pass shades the surface {deferred:?}"
    );
    assert!(
        near(forward, deferred),
        "forward PBR shades the surface {forward:?} as the deferred pass does {deferred:?}"
    );
}

/// The deferred pass and forward PBR shade the lights the pixel's cluster
/// lists and no other: a cluster listing all of [`three_lights`] shades as
/// the unclustered lights do, one listing the directional light as that
/// light alone, and an empty one as no light.
pub fn deferred_and_forward_pbr_shade_the_lights_their_cluster_lists(fixture: &mut Fixture) {
    let groups = surface_groups(fixture);
    let lights = three_lights();
    for listed in [&[0, 1, 2][..], &[0], &[]] {
        let alone: Vec<_> = listed.iter().map(|&index| lights[index as usize]).collect();
        upload(fixture, &alone);
        let want = shade(fixture, groups, &fixture.light_sources());
        upload(fixture, &lights);
        let clusters = clusters::Clusters::listing(&fixture.gpu, listed);
        let got = shade(fixture, groups, &clusters.sources(fixture));
        for (path, (got, want)) in ["deferred", "forward"].into_iter().zip(got.into_iter().zip(want)) {
            assert!(
                near(got, want),
                "{path} shades the lights {listed:?} its cluster lists to {got:?}, want {want:?}"
            );
        }
    }
}
