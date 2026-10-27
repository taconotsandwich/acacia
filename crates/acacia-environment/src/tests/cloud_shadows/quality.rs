use super::*;
use crate::cloud_noise_upload::CloudNoiseState;
use crate::cloud_render::inputs::CloudInputs;
use acacia_gpu::api::*;
use acacia_shader::{ShaderVariantSet, VariantKey};
use acacia_shader_aot::{build_shader_library, ShaderBackend};
use std::collections::BTreeSet;

const REFERENCE: ShaderVariantSet = ShaderVariantSet {
    name: "cloud_shadow_direct_reference",
    root_path: "tests/cloud_shadow_direct_reference.wgsl",
    root_source: r#"
#import "../shaders/clouds/march.wgsl"
@group(0) @binding(0) var<storage, read> points: array<vec4<f32>>;
@group(0) @binding(1) var<storage, read_write> results: array<f32>;
@group(0) @binding(2) var<uniform> direction: vec4<f32>;
@compute @workgroup_size(1, 1, 1)
fn cs_main(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= arrayLength(&points) { return; }
    results[id.x] = exp(-cloud_light_optical_depth(points[id.x].xyz, direction.xyz));
}
"#,
    includes: &[
        (
            "shaders/clouds/march.wgsl",
            include_str!("../../../../../shaders/clouds/march.wgsl"),
        ),
        (
            "shaders/sky/atmosphere.wgsl",
            include_str!("../../../../../shaders/sky/atmosphere.wgsl"),
        ),
        (
            "shaders/common/constants.wgsl",
            include_str!("../../../../../shaders/common/constants.wgsl"),
        ),
        (
            "shaders/common/sh_l2.wgsl",
            include_str!("../../../../../shaders/common/sh_l2.wgsl"),
        ),
    ],
    define_sets: &[&[]],
};

pub(super) fn direct(
    gpu: &GpuDevice,
    field: &CloudField,
    direction: Vec3,
    points: &[[f32; 4]],
) -> Vec<f32> {
    let backends = ShaderBackend::tool_backends_for_target_os(std::env::consts::OS);
    let library =
        build_shader_library(&[("cloud-direct-oracle", &[REFERENCE])], &backends).unwrap();
    let module = gpu
        .create_shader_module(&ShaderModuleDescriptor {
            label: Some("canonical cloud direct oracle"),
            package: library
                .package(&VariantKey::new(REFERENCE.name, BTreeSet::new()))
                .unwrap(),
        })
        .unwrap();
    let inputs = CloudInputs::new(gpu).unwrap();
    let cloud_group = inputs
        .snapshot(
            gpu,
            &field.key.params,
            field.noise.as_ref(),
            &field.weather,
            None,
        )
        .unwrap();
    let entries: Vec<_> = [true, false, true]
        .into_iter()
        .enumerate()
        .map(|(binding, read_only)| BindGroupLayoutEntry {
            binding: binding as u32,
            visibility: ShaderStages::COMPUTE,
            ty: BindingType::Buffer {
                ty: if binding == 2 {
                    BufferBindingType::Uniform
                } else {
                    BufferBindingType::Storage { read_only }
                },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        })
        .collect();
    let layout = gpu
        .create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("canonical cloud direct points"),
            entries: &entries,
        })
        .unwrap();
    let pipeline_layout = gpu
        .create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("canonical cloud direct oracle"),
            bind_group_layouts: &[Some(&layout), Some(&inputs.layout)],
            immediate_size: 0,
        })
        .unwrap();
    let pipeline = gpu
        .create_compute_pipeline(&ComputePipelineDescriptor {
            label: Some("canonical cloud direct oracle"),
            layout: Some(&pipeline_layout),
            module: &module,
            entry_point: Some("cs_main"),
            compilation_options: Default::default(),
            cache: None,
        })
        .unwrap();
    let positions = gpu
        .create_buffer_init(&BufferInitDescriptor {
            label: Some("canonical cloud direct points"),
            contents: bytemuck::cast_slice(points),
            usage: BufferUsages::STORAGE,
        })
        .unwrap();
    let output = gpu
        .create_buffer(&BufferDescriptor {
            label: Some("canonical cloud direct values"),
            size: (points.len() * 4) as u64,
            usage: BufferUsages::STORAGE | BufferUsages::COPY_SRC,
        })
        .unwrap();
    let direction = gpu
        .create_buffer_init(&BufferInitDescriptor {
            label: Some("canonical cloud direct direction"),
            contents: bytemuck::bytes_of(&direction.extend(0.0).to_array()),
            usage: BufferUsages::UNIFORM,
        })
        .unwrap();
    let group = gpu
        .create_bind_group(&BindGroupDescriptor {
            label: Some("canonical cloud direct points"),
            layout: &layout,
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: positions.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: output.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 2,
                    resource: direction.as_entire_binding(),
                },
            ],
        })
        .unwrap();
    let mut encoder = gpu.create_command_encoder(&Default::default());
    {
        let mut pass = encoder.begin_compute_pass(&Default::default());
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.set_bind_group(1, &cloud_group, &[]);
        pass.dispatch_workgroups(points.len() as u32, 1, 1);
    }
    let after = gpu.submit(encoder.finish()).unwrap();
    pollster::block_on(gpu.read_buffer(&output, 0..output.size(), Some(after)))
        .unwrap()
        .as_chunks::<4>()
        .0
        .iter()
        .map(|v| f32::from_ne_bytes(*v))
        .collect()
}

pub(super) fn qualify(gpu: &GpuDevice) {
    let (mut app, camera, cloud, mut component) = fixture(gpu);
    component.coverage = 0.7;
    component.extinction = 0.001;
    component.scattering_albedo = 0.0;
    component.wind = glam::Vec2::ZERO;
    component.cast_shadows = true;
    app.world.insert(cloud, component);
    // Regenerate the actual procedural pair through the existing upload owner,
    // replacing the controlled constant-noise fixture's retained pair.
    app.world.resource_mut::<CloudNoiseState>().textures = None;
    let direction = Vec3::new(0.4, 0.8, 0.4).normalize();
    let sun = app.world.spawn();
    app.world.insert_resource(CloudShadowSun {
        entity: sun,
        direction,
    });
    app.world
        .insert_resource(FrameRenderViews(vec![receiver(camera)]));
    prepare_frame(&mut app.world).unwrap();
    let mut graph = RenderGraph::frame_scoped(64, 64);
    build_frame(&mut graph, &app.world);
    crate::gpu_tests::execute(&mut app, gpu, &mut graph, &mut TexturePool::new());
    let (field, metadata, view) = {
        let state = app.world.resource::<CloudShadows>();
        (
            state.fields[0].field.clone(),
            state.fields[0].metadata,
            state.volume.as_ref().unwrap().view.clone(),
        )
    };
    let minimum = Vec3::from_array(metadata.world_min[..3].try_into().unwrap());
    let scale = Vec3::from_array(metadata.world_scale[..3].try_into().unwrap());
    let mut points = Vec::new();
    // Fractional cells span below, inside and near the top of the layer;
    // different x/z phases cover both procedural base and detail noise.
    for x in [7.35, 23.7, 41.2, 56.65] {
        for y in [12.25, 31.4, 46.7, 53.3] {
            for z in [8.2, 28.55, 51.6] {
                points.push(
                    (minimum
                        + (Vec3::new(x, y, z) + Vec3::splat(0.5))
                            / (scale * metadata.tile[3] as f32))
                        .extend(0.0)
                        .to_array(),
                );
            }
        }
    }
    let reference = direct(gpu, &field, direction, &points);
    let cached = filter::sample(gpu, &view, &metadata, &points);
    assert_eq!(points.len(), 48);
    assert_eq!(reference.len(), 48);
    assert_eq!(cached.len(), 48);
    let mut worst = (0.0_f32, 0);
    let mut low = 1.0_f32;
    let mut high = 0.0_f32;
    for (index, (reference, cached)) in reference.iter().zip(&cached).enumerate() {
        assert!(reference.is_finite() && (0.0..=1.0).contains(reference));
        assert!(cached[0].is_finite() && (0.0..=1.0).contains(&cached[0]));
        low = low.min(*reference);
        high = high.max(*reference);
        let error = (reference - cached[0]).abs();
        if error > worst.0 {
            worst = (error, index);
        }
        assert_eq!(cached[1], 1.0);
    }
    assert!(
        high - low > 0.05,
        "procedural optical-depth positive range: {low}..{high}"
    );
    eprintln!("procedural cloud cache48 representative points: worst_abs={} at={:?} reference={} cached={} range={low}..{high}",
        worst.0, points[worst.1], reference[worst.1], cached[worst.1][0]);
    assert!(
        worst.0 <= 0.025,
        "procedural interpolation must meet the existing2.5% transmission bound"
    );
}
