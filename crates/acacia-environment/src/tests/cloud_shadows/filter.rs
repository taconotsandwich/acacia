use std::collections::BTreeSet;

use acacia_gpu::{api::*, GpuDevice};
use acacia_light3d::GpuCloudShadow;
use acacia_shader::{ShaderVariantSet, VariantKey};
use acacia_shader_aot::{build_shader_library, ShaderBackend};

const PROBE: ShaderVariantSet = ShaderVariantSet {
    name: "cloud_shadow_filter_probe",
    root_path: "tests/cloud_shadow_filter_probe.wgsl",
    root_source: r#"
#import "../shaders/pbr/shading/cloud_shadow.wgsl"
@group(0) @binding(0) var<storage, read> points: array<vec4<f32>>;
@group(0) @binding(1) var<storage, read_write> results: array<vec2<f32>>;
@compute @workgroup_size(1, 1, 1)
fn cs_main(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= arrayLength(&points) { return; }
    results[id.x] = vec2<f32>(
        cloud_shadow_visibility(0u, points[id.x].xyz),
        cloud_shadow_visibility(1u, points[id.x].xyz),
    );
}
"#,
    includes: &[
        (
            "shaders/pbr/shading/cloud_shadow.wgsl",
            include_str!("../../../../../shaders/pbr/shading/cloud_shadow.wgsl"),
        ),
        (
            "shaders/light/cloud_shadow_types.wgsl",
            include_str!("../../../../../shaders/light/cloud_shadow_types.wgsl"),
        ),
    ],
    define_sets: &[&[]],
};

fn buffer_entry(binding: u32, ty: BufferBindingType) -> BindGroupLayoutEntry {
    BindGroupLayoutEntry {
        binding,
        visibility: ShaderStages::COMPUTE,
        ty: BindingType::Buffer {
            ty,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

pub(super) fn sample(
    gpu: &GpuDevice,
    view: &TextureView,
    metadata: &GpuCloudShadow,
    points: &[[f32; 4]],
) -> Vec<[f32; 2]> {
    assert!(!points.is_empty());
    let backends = ShaderBackend::tool_backends_for_target_os(std::env::consts::OS);
    let library = build_shader_library(&[("cloud-shadow-probe", &[PROBE])], &backends).unwrap();
    let module = gpu
        .create_shader_module(&ShaderModuleDescriptor {
            label: Some("cloud shadow filter probe"),
            package: library
                .package(&VariantKey::new(PROBE.name, BTreeSet::new()))
                .unwrap(),
        })
        .unwrap();
    let inputs = gpu
        .create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("cloud shadow probe points"),
            entries: &[
                buffer_entry(0, BufferBindingType::Storage { read_only: true }),
                buffer_entry(1, BufferBindingType::Storage { read_only: false }),
            ],
        })
        .unwrap();
    let field = gpu
        .create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("cloud shadow probe field"),
            entries: &[
                BindGroupLayoutEntry {
                    binding: 13,
                    visibility: ShaderStages::COMPUTE,
                    ty: BindingType::Texture {
                        sample_type: TextureSampleType::Float { filterable: false },
                        view_dimension: TextureViewDimension::D3,
                        multisampled: false,
                    },
                    count: None,
                },
                buffer_entry(14, BufferBindingType::Uniform),
            ],
        })
        .unwrap();
    let layout = gpu
        .create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("cloud shadow filter probe"),
            bind_group_layouts: &[Some(&inputs), Some(&field)],
            immediate_size: 0,
        })
        .unwrap();
    let pipeline = gpu
        .create_compute_pipeline(&ComputePipelineDescriptor {
            label: Some("cloud shadow filter probe"),
            layout: Some(&layout),
            module: &module,
            entry_point: Some("cs_main"),
            compilation_options: Default::default(),
            cache: None,
        })
        .unwrap();
    let positions = gpu
        .create_buffer_init(&BufferInitDescriptor {
            label: Some("cloud shadow probe positions"),
            contents: bytemuck::cast_slice(points),
            usage: BufferUsages::STORAGE,
        })
        .unwrap();
    let output = gpu
        .create_buffer(&BufferDescriptor {
            label: Some("cloud shadow probe results"),
            size: (points.len() * 8) as u64,
            usage: BufferUsages::STORAGE | BufferUsages::COPY_SRC,
        })
        .unwrap();
    let parameters = gpu
        .create_buffer_init(&BufferInitDescriptor {
            label: Some("cloud shadow probe metadata"),
            contents: bytemuck::bytes_of(metadata),
            usage: BufferUsages::UNIFORM,
        })
        .unwrap();
    let inputs = gpu
        .create_bind_group(&BindGroupDescriptor {
            label: Some("cloud shadow probe points"),
            layout: &inputs,
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: positions.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: output.as_entire_binding(),
                },
            ],
        })
        .unwrap();
    let field = gpu
        .create_bind_group(&BindGroupDescriptor {
            label: Some("cloud shadow probe field"),
            layout: &field,
            entries: &[
                BindGroupEntry {
                    binding: 13,
                    resource: BindingResource::TextureView(view),
                },
                BindGroupEntry {
                    binding: 14,
                    resource: parameters.as_entire_binding(),
                },
            ],
        })
        .unwrap();
    let mut encoder = gpu.create_command_encoder(&Default::default());
    {
        let mut pass = encoder.begin_compute_pass(&Default::default());
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &inputs, &[]);
        pass.set_bind_group(1, &field, &[]);
        pass.dispatch_workgroups(points.len() as u32, 1, 1);
    }
    let submitted = gpu.submit(encoder.finish()).unwrap();
    let bytes =
        pollster::block_on(gpu.read_buffer(&output, 0..output.size(), Some(submitted))).unwrap();
    bytes
        .as_chunks::<8>()
        .0
        .iter()
        .map(|v| bytemuck::pod_read_unaligned(v))
        .collect()
}

fn qualify(gpu: &GpuDevice) {
    let size = Extent3d {
        width: 4,
        height: 4,
        depth_or_array_layers: 4,
    };
    let texture = gpu
        .create_texture(&TextureDescriptor {
            label: Some("cloud shadow interpolation fixture"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D3,
            format: TextureFormat::R32Float,
            usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
            view_formats: &[],
        })
        .unwrap();
    // Every neighboring field is opaque, so an out-of-tile load cannot pass.
    let mut values = [20.0_f32; 64];
    for z in 0..2 {
        for y in 0..2 {
            for x in 0..2 {
                values[(z * 4 + y) * 4 + x] =
                    0.1 + x as f32 * 0.1 + y as f32 * 0.2 + z as f32 * 0.3;
            }
        }
    }
    let upload = |values: &[f32; 64]| {
        gpu.write_texture(
            TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: Origin3d::default(),
                aspect: TextureAspect::All,
            },
            bytemuck::cast_slice(values),
            TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(16),
                rows_per_image: Some(4),
            },
            size,
        )
        .unwrap();
    };
    upload(&values);
    let view = texture.create_view(&Default::default());
    let metadata = GpuCloudShadow {
        world_min: [0.0; 4],
        world_scale: [0.5, 0.5, 0.5, 0.0],
        tile: [0, 0, 0, 2],
        state: [1, 0, 4, 0],
    };
    // Cell coordinates plus half a cell are world coordinates here.
    let points = [
        [0.5, 0.5, 0.5, 0.0],
        [1.5, 1.5, 1.5, 0.0],
        [0.75, 1.0, 1.25, 0.0],
        [0.0, 0.5, 0.5, 0.0],
        [2.0, 0.5, 0.5, 0.0],
        [0.0, 0.0, 0.0, 0.0],
        [-1.5, 0.5, 0.5, 0.0],
        [f32::NAN, 0.5, 0.5, 0.0],
        [f32::INFINITY, 0.5, 0.5, 0.0],
    ];
    // The field is affine optical depth; evaluate its analytic transmission.
    // Outside fractions retain the original one-half/one-eighth lit weights.
    let expected = [
        (-0.1_f32).exp(),
        (-0.7_f32).exp(),
        (-0.45_f32).exp(),
        0.5 + 0.5 * (-0.1_f32).exp(),
        0.5 + 0.5 * (-0.2_f32).exp(),
        0.875 + 0.125 * (-0.1_f32).exp(),
        1.0,
        1.0,
        1.0,
    ];
    let actual = sample(gpu, &view, &metadata, &points);
    assert_eq!(actual.len(), points.len());
    for (actual, expected) in actual.into_iter().zip(expected) {
        assert!(
            (actual[0] - expected).abs() < 0.00001,
            "{actual:?} versus {expected}"
        );
        assert_eq!(actual[1], 1.0, "another light's cookie stays neutral");
    }
    // Exact zero and saturated finite depth, including zero-weight taps:
    // neither log(0) nor 0*infinity participates in this representation.
    for (depth, expected) in [
        (0.0, [1.0_f32; 9]),
        (
            f32::MAX,
            [0.0_f32, 0.0, 0.0, 0.5, 0.5, 0.875, 1.0, 1.0, 1.0],
        ),
    ] {
        for index in [0, 1, 4, 5, 16, 17, 20, 21] {
            values[index] = depth;
        }
        upload(&values);
        let actual = sample(gpu, &view, &metadata, &points);
        assert_eq!(actual.len(), points.len());
        for (actual, expected) in actual.into_iter().zip(expected) {
            assert_eq!(actual, [expected, 1.0]);
        }
    }
    let mut invalid = [metadata; 4];
    invalid[0].state[0] = 0;
    invalid[1].state[2] = 3;
    invalid[2].tile[0] = 3;
    invalid[3].tile[3] = 1;
    for metadata in invalid {
        assert_eq!(
            sample(gpu, &view, &metadata, &points),
            vec![[1.0; 2]; points.len()]
        );
    }
}

#[test]
fn trilinear_filter_has_neutral_borders_and_never_reads_the_adjacent_field() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    qualify(&gpu);
}

#[test]
fn portable_trilinear_filter_has_neutral_borders_and_never_reads_the_adjacent_field() {
    let Some(gpu) = crate::gpu_tests::portable_gpu() else {
        return;
    };
    qualify(&gpu);
}
