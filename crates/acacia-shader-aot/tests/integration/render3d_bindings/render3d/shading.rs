//! The deferred lighting pass and forward PBR light a surface through the
//! same `shaders/pbr/shading` functions.

use super::*;
use acacia_gpu::BindGroupHandle;
use acacia_material::material::MATERIAL_FLAG_TRANSMISSION;
use acacia_material::{GpuLight3D, PbrMaterial, SceneColorTarget};
use geometry::{Target, SIZE};

/// The model and material groups drawing `material` on the fixture triangle.
fn pbr_groups(fixture: &mut Fixture, material: &PbrMaterial) -> [BindGroupHandle; 2] {
    let gpu = fixture.gpu.clone();
    let (_, model) = acacia_material::draw::create_model_bind_group(
        &gpu,
        &mut fixture.buffers,
        &mut fixture.groups,
        fixture.init.model_bg_layout,
        &glam::Mat4::IDENTITY,
        fixture.init.instance_gpu_buffer.buffer,
    );
    let (_, material) = material.create_bind_group(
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
    [model, material]: [BindGroupHandle; 2],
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
fn forward_scene(fixture: &Fixture) -> (&api::BindGroup, api::BindGroup) {
    let camera = fixture
        .groups
        .get_group(fixture.init.camera_ub.bind_group)
        .unwrap();
    let lighting = fixture.lighting(
        fixture.init.pbr_pipeline.forward_lighting,
        &fixture.light_sources(),
    );
    (camera, lighting)
}

/// Glass drawn blended reflects the same ambient light as glass drawn by the
/// transmissive pass: the half it transmits reflects none.
pub fn blended_glass_reflects_the_ambient_transmissive_glass_does(fixture: &mut Fixture) {
    let glass = PbrMaterial {
        base_color: [1.0; 4],
        metallic: 0.0,
        transmission: 0.5,
        lobe_flags: MATERIAL_FLAG_TRANSMISSION,
        ..Default::default()
    };
    let groups = pbr_groups(fixture, &glass);
    let (camera, lighting) = forward_scene(fixture);
    let blended = draw_pbr(
        fixture,
        fixture.init.pbr_pipeline.transparent_pipeline(false, false),
        [camera, &lighting],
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
            fixture.buffers.get(fixture.init.camera_ub.buffer).unwrap(),
        )
        .unwrap();
    let lighting = fixture.lighting(
        fixture.init.pbr_pipeline.transmissive_lighting,
        &fixture.light_sources(),
    );
    let transmissive = draw_pbr(
        fixture,
        fixture
            .init
            .pbr_pipeline
            .forward_transmissive_pipeline(false, false),
        [&scene, &lighting],
        groups,
    );

    assert!(
        transmissive[0] > 0,
        "the glass reflects the ambient: {transmissive:?}"
    );
    assert_eq!(
        blended[..3],
        transmissive[..3],
        "blended glass {blended:?} reflects the ambient transmissive glass {transmissive:?} does"
    );
}

/// The G-buffer of a surface facing the camera: albedo (0.8, 0.6, 0.4),
/// normal +Z, full occlusion, metallic 64/255, roughness 128/255 and no
/// emission. The depth buffer under it holds NDC depth 0.5.
const GBUFFER: [[u8; 4]; 4] = [
    [204, 153, 102, 255],
    [0, 0, 255, 255],
    [64, 128, 0, 255],
    [0, 0, 0, 0],
];

/// The NDC depth of the [`GBUFFER`] surface.
const DEPTH: f32 = 128.0 / 255.0;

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
        }
        .without_shadow()
    };
    [
        light([0.0; 4], [-0.4, 0.0, -1.0, 0.0], [0.0; 4]),
        light([0.0, 0.0, 1.5, 10.0], [0.0, 0.0, 0.0, 1.0], [0.0; 4]),
        light(
            [0.0, 0.0, 2.0, 10.0],
            [0.0, 0.0, -1.0, 2.0],
            [0.95, 0.85, 0.0, 0.0],
        ),
    ]
}

/// The surface of [`GBUFFER`] under [`three_lights`] shades to the same
/// pixel deferred and forward, within one step of rounding, and the deferred
/// pixel stays the one the pass gave before the shared include.
pub fn deferred_and_forward_pbr_light_a_surface_alike(fixture: &mut Fixture) {
    let mut uploads = acacia_gpu::FrameUploadBatch::new();
    fixture
        .init
        .light_buffer
        .upload_lights(&mut uploads, &fixture.buffers, &three_lights());
    uploads.submit(&fixture.gpu).unwrap();

    let deferred = deferred::lit_pixel(fixture, GBUFFER, DEPTH);
    let surface = PbrMaterial {
        base_color: [0.8, 0.6, 0.4, 1.0],
        metallic: 64.0 / 255.0,
        roughness: 128.0 / 255.0,
        ..Default::default()
    };
    let groups = pbr_groups(fixture, &surface);
    let (camera, lighting) = forward_scene(fixture);
    let forward = draw_pbr(
        fixture,
        fixture
            .init
            .pbr_pipeline
            .forward_opaque_pipeline(false, false),
        [camera, &lighting],
        groups,
    );

    let near = |a: [u8; 4], b: [u8; 4]| a.iter().zip(b).all(|(&a, b)| a.abs_diff(b) <= 1);
    assert!(
        near(deferred, [119, 84, 54, 255]),
        "the deferred pass shades the surface {deferred:?}"
    );
    assert!(
        near(forward, deferred),
        "forward PBR shades the surface {forward:?} as the deferred pass does {deferred:?}"
    );
}
