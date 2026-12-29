//! The canonical array retains the original tables and sampling contracts.

use std::collections::BTreeSet;

use acacia_gpu::{BindGroupStore, GpuDevice, api};
use acacia_light3d::BRDF_LUT_SIZE;
use acacia_material::LightingGroup;
use acacia_shader::{ShaderLibrary, ShaderVariantSet, VariantKey};
use acacia_shader_aot::build_shader_library;

use crate::lighting::readback::texture_bytes;
use acacia_shader_test_support::shader_backend;

#[path = "../../../../../acacia-light3d/src/lighting_lookup/ltc.rs"]
mod fitted;

fn ltc_bytes() -> Vec<u8> {
    fitted::CHANNELS
        .iter()
        .flat_map(|part| part.iter())
        .flat_map(|value| value.to_le_bytes())
        .collect()
}
const POINTS: [[f32; 2]; 9] = [
    [-0.4, -0.2],
    [0.0, 0.0],
    [0.5 / 63.0, 0.5 / 63.0],
    [0.1234, 0.6789],
    [0.5, 0.5],
    [0.999, 0.001],
    [1.0, 1.0],
    [1.4, 1.2],
    [31.25 / 63.0, 52.75 / 63.0],
];
const PROBE: ShaderVariantSet = ShaderVariantSet {
    name: "lighting_lookup_probe",
    root_path: "tests/lighting_lookup_probe.wgsl",
    root_source: r#"
#import "../shaders/pbr/shading/lookup.wgsl"
@group(0) @binding(0) var<storage, read_write> values: array<vec4<f32>>;
@group(0) @binding(1) var<storage, read> points: array<vec2<f32>>;
@group(0) @binding(2) var original_ltc: texture_2d_array<f32>;
@group(0) @binding(3) var original_brdf: texture_2d<f32>;

@compute @workgroup_size(1, 1, 1)
fn cs_main(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= arrayLength(&points) { return; }
    let uv = points[id.x];
    let at = id.x * 6u;
    values[at] = textureSampleLevel(
        lighting_lookup, lighting_lookup_sampler,
        clamp(uv * 256.0, vec2<f32>(0.5), vec2<f32>(255.5)) * ibl_params.lookup_inverse, 0, 0.0,
    );
    values[at + 1u] = textureSampleLevel(
        original_brdf, lighting_lookup_sampler, uv, 0.0,
    );
    let original_uv = uv * (63.0 / 64.0) + 0.5 / 64.0;
    values[at + 2u] = ltc_texel(uv, 0);
    values[at + 3u] = textureSampleLevel(
        original_ltc, lighting_lookup_sampler, original_uv, 0, 0.0,
    );
    values[at + 4u] = ltc_texel(uv, 1);
    values[at + 5u] = textureSampleLevel(
        original_ltc, lighting_lookup_sampler, original_uv, 1, 0.0,
    );
}
"#,
    includes: acacia_material::shader_registry::PBR_DEFERRED_LIGHTING.includes,
    define_sets: &[&[]],
};

fn texture(gpu: &GpuDevice, side: u32, layers: u32, storage: bool) -> api::Texture {
    gpu.create_texture(
        &acacia_rhi::TextureDescriptor::new(
            acacia_rhi::Extent3d {
                width: side,
                height: side,
                depth_or_array_layers: layers,
            },
            acacia_rhi::TextureDimension::D2,
            acacia_rhi::TextureFormat::Rgba16Float,
            acacia_rhi::TextureUsages::TEXTURE_BINDING
                | acacia_rhi::TextureUsages::COPY_DST
                | acacia_rhi::TextureUsages::COPY_SRC
                | if storage {
                    acacia_rhi::TextureUsages::STORAGE_BINDING
                } else {
                    acacia_rhi::TextureUsages::empty()
                },
        )
        .with_label("lighting_lookup_reference"),
    )
    .unwrap()
}

fn pipeline(
    gpu: &GpuDevice,
    shaders: &ShaderLibrary,
    name: &str,
    layouts: &[Option<&api::BindGroupLayout>],
) -> api::ComputePipeline {
    let module = gpu
        .create_shader_module(&api::ShaderModuleDescriptor {
            label: Some(name),
            package: shaders.package(&VariantKey::new(name, BTreeSet::new())).unwrap(),
        })
        .unwrap();
    let layout = gpu
        .create_pipeline_layout(&api::PipelineLayoutDescriptor {
            label: Some(name),
            bind_group_layouts: layouts,
            immediate_size: 0,
        })
        .unwrap();
    gpu.create_compute_pipeline(&api::ComputePipelineDescriptor {
        label: Some(name),
        layout: Some(&layout),
        module: &module,
        entry_point: Some("cs_main"),
        compilation_options: api::PipelineCompilationOptions::default(),
        cache: None,
    })
    .unwrap()
}

/// Dispatch the unchanged engine kernel through its original standalone D2 target.
fn original_brdf(gpu: &GpuDevice, shaders: &ShaderLibrary) -> api::Texture {
    let result = texture(gpu, BRDF_LUT_SIZE, 1, true);
    let view = result.create_view(&Default::default());
    let layout = gpu
        .create_bind_group_layout(
            &acacia_rhi::BindGroupLayoutDescriptor::new(vec![acacia_rhi::BindGroupLayoutEntry {
                binding: 0,
                visibility: acacia_rhi::ShaderStages::COMPUTE,
                ty: acacia_rhi::BindingType::StorageTexture {
                    access: acacia_rhi::StorageTextureAccess::WriteOnly,
                    format: acacia_rhi::TextureFormat::Rgba16Float,
                    view_dimension: acacia_rhi::TextureViewDimension::D2,
                },
                count: None,
            }])
            .with_label("brdf_reference"),
        )
        .unwrap();
    let group = gpu
        .create_bind_group(&api::BindGroupDescriptor {
            lifetime: acacia_rhi::BindGroupLifetime::Transient,
            label: Some("brdf_reference"),
            layout: &layout,
            entries: &[api::BindGroupEntry {
                binding: 0,
                resource: api::BindingResource::TextureView(&view),
            }],
        })
        .unwrap();
    let pipeline = pipeline(gpu, shaders, "ibl_brdf_lut", &[Some(&layout)]);
    let mut encoder = gpu.create_command_encoder(&Default::default());
    {
        let mut pass = encoder.begin_compute_pass(&Default::default());
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.dispatch_workgroups(BRDF_LUT_SIZE.div_ceil(8), BRDF_LUT_SIZE.div_ceil(8), 1);
    }
    gpu.submit(encoder.finish()).unwrap();
    result
}

fn same_bytes(actual: &[u8], expected: &[u8], label: &str) {
    assert_eq!(actual.len(), expected.len(), "{label} byte count");
    if let Some(at) = actual.iter().zip(expected).position(|(a, b)| a != b) {
        panic!(
            "{label} differs at byte {at}: {} instead of {}",
            actual[at], expected[at]
        );
    }
}

fn check_bytes(gpu: &GpuDevice, lookup: &api::Texture, brdf: &api::Texture) {
    let ltc = ltc_bytes();
    let bytes = texture_bytes(
        gpu,
        lookup,
        0,
        acacia_rhi::Origin3d::default(),
        acacia_rhi::Extent3d {
            width: 256,
            height: 256,
            depth_or_array_layers: 3,
        },
        8,
    );
    let original = texture_bytes(gpu, brdf, 0, acacia_rhi::Origin3d::default(), brdf.size(), 8);
    let side = BRDF_LUT_SIZE as usize;
    let layer_bytes = side * side * 8;
    same_bytes(&bytes[..layer_bytes], &original, "full BRDF kernel");
    for layer in 0..2 {
        for y in 0..side {
            let at = (layer + 1) * layer_bytes + y * side * 8;
            let row = &bytes[at..at + side * 8];
            if y < 64 {
                let source = (layer * 64 * 64 + y * 64) * 8;
                same_bytes(&row[..64 * 8], &ltc[source..source + 64 * 8], "LTC source row");
                assert!(row[64 * 8..].iter().all(|byte| *byte == 0));
            } else {
                assert!(row.iter().all(|byte| *byte == 0));
            }
        }
    }
}

fn sampled(binding: u32, dimension: acacia_rhi::TextureViewDimension) -> acacia_rhi::BindGroupLayoutEntry {
    acacia_rhi::BindGroupLayoutEntry {
        binding,
        visibility: acacia_rhi::ShaderStages::COMPUTE,
        ty: acacia_rhi::BindingType::Texture {
            sample_type: acacia_rhi::TextureSampleType::Float { filterable: true },
            view_dimension: dimension,
            multisampled: false,
        },
        count: None,
    }
}

fn storage(binding: u32, read_only: bool) -> acacia_rhi::BindGroupLayoutEntry {
    acacia_rhi::BindGroupLayoutEntry {
        binding,
        visibility: acacia_rhi::ShaderStages::COMPUTE,
        ty: acacia_rhi::BindingType::Buffer {
            ty: acacia_rhi::BufferBindingType::Storage { read_only },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

fn check(gpu: &GpuDevice, grow: bool) {
    let shaders = build_shader_library(
        &[
            ("acacia-light3d", acacia_light3d::shader_registry::VARIANT_SETS),
            ("lookup-test", &[PROBE]),
        ],
        &[shader_backend(gpu)],
    )
    .unwrap();
    let mut stores = BindGroupStore::new();
    let lighting = LightingGroup::new(gpu, &shaders, &mut stores).unwrap();
    let brdf = original_brdf(gpu, &shaders);
    check_bytes(gpu, &lighting.lookup().texture, &brdf);
    let map = acacia_light3d::LightmapData::new([1, 1], vec![0x3800; 16]).unwrap();
    let grown = grow.then(|| {
        let layout = acacia_light3d::LightmapAtlasLayout::pack(
            &[&map],
            gpu.limits().max_texture_dimension_2d,
            gpu.limits().max_texture_array_layers,
        )
        .unwrap();
        let grown = layout.upload(gpu, &[&map], lighting.lookup()).unwrap();
        assert_eq!(grown.revision(), lighting.lookup().revision() + 1);
        check_bytes(gpu, &grown.texture, &brdf);
        let row = layout.rows()[0];
        let bytes = texture_bytes(
            gpu,
            &grown.texture,
            0,
            acacia_rhi::Origin3d {
                x: row.rect[0],
                y: row.rect[1],
                z: row.layers[0],
            },
            acacia_rhi::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 4,
            },
            8,
        );
        assert_eq!(bytes, bytemuck::cast_slice::<u16, u8>(map.rgba16_float()));
        // Every texel outside the lookup blocks and the map is defined as zero.
        let extent = grown.extent();
        let all = texture_bytes(gpu, &grown.texture, 0, acacia_rhi::Origin3d::default(), extent, 8);
        for (index, texel) in all.as_chunks::<8>().0.iter().enumerate() {
            let index = index as u32;
            let [x, y, z] = [
                index % extent.width,
                index / extent.width % extent.height,
                index / (extent.width * extent.height),
            ];
            let block = z < 3 && x < 256 && y < 256;
            let mapped = (row.rect[0]..row.rect[0] + row.rect[2]).contains(&x)
                && (row.rect[1]..row.rect[1] + row.rect[3]).contains(&y)
                && (row.layers[0]..row.layers[0] + 4).contains(&z);
            assert!(
                block || mapped || *texel == [0; 8],
                "undefined atlas texel {texel:?} at {x},{y},{z}"
            );
        }
        grown
    });
    let lookup = grown.as_ref().unwrap_or(lighting.lookup());
    let extent = lookup.extent();
    let parameters = gpu
        .create_buffer_init(&api::BufferInitDescriptor {
            label: Some("lookup_sample_parameters"),
            contents: bytemuck::cast_slice(&[
                0_u32,
                1,
                (1.0 / extent.width as f32).to_bits(),
                (1.0 / extent.height as f32).to_bits(),
            ]),
            usage: acacia_rhi::BufferUsages::UNIFORM,
        })
        .unwrap();

    let ltc = texture(gpu, 64, 2, false);
    gpu.write_texture(
        api::TexelCopyTextureInfo {
            texture: &ltc,
            mip_level: 0,
            origin: acacia_rhi::Origin3d::default(),
            aspect: acacia_rhi::TextureAspect::All,
        },
        &ltc_bytes(),
        acacia_rhi::BufferDataLayout {
            offset: 0,
            bytes_per_row: Some(64 * 8),
            rows_per_image: Some(64),
        },
        ltc.size(),
    )
    .unwrap();
    let ltc_view = ltc.create_view(&acacia_rhi::TextureViewDescriptor {
        dimension: Some(acacia_rhi::TextureViewDimension::D2Array),
        ..Default::default()
    });
    let brdf_view = brdf.create_view(&Default::default());
    let output = gpu
        .create_buffer(&acacia_rhi::BufferDescriptor::labeled(
            "lookup_sample_values",
            (POINTS.len() * 6 * 16) as u64,
            acacia_rhi::BufferUsages::STORAGE | acacia_rhi::BufferUsages::COPY_SRC,
        ))
        .unwrap();
    let points = gpu
        .create_buffer_init(&api::BufferInitDescriptor {
            label: Some("lookup_sample_points"),
            contents: bytemuck::cast_slice(&POINTS),
            usage: acacia_rhi::BufferUsages::STORAGE,
        })
        .unwrap();
    let inputs = gpu
        .create_bind_group_layout(
            &acacia_rhi::BindGroupLayoutDescriptor::new(vec![
                storage(0, false),
                storage(1, true),
                sampled(2, acacia_rhi::TextureViewDimension::D2Array),
                sampled(3, acacia_rhi::TextureViewDimension::D2),
            ])
            .with_label("lookup_sample_inputs"),
        )
        .unwrap();
    let group = gpu
        .create_bind_group(&api::BindGroupDescriptor {
            lifetime: acacia_rhi::BindGroupLifetime::Transient,
            label: Some("lookup_sample_inputs"),
            layout: &inputs,
            entries: &[
                api::BindGroupEntry {
                    binding: 0,
                    resource: output.as_entire_binding(),
                },
                api::BindGroupEntry {
                    binding: 1,
                    resource: points.as_entire_binding(),
                },
                api::BindGroupEntry {
                    binding: 2,
                    resource: api::BindingResource::TextureView(&ltc_view),
                },
                api::BindGroupEntry {
                    binding: 3,
                    resource: api::BindingResource::TextureView(&brdf_view),
                },
            ],
        })
        .unwrap();
    let lookup_layout = gpu
        .create_bind_group_layout(
            &acacia_rhi::BindGroupLayoutDescriptor::new(vec![
                acacia_rhi::BindGroupLayoutEntry {
                    binding: 10,
                    visibility: acacia_rhi::ShaderStages::COMPUTE,
                    ty: acacia_rhi::BindingType::Buffer {
                        ty: acacia_rhi::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                sampled(18, acacia_rhi::TextureViewDimension::D2Array),
                acacia_rhi::BindGroupLayoutEntry {
                    binding: 19,
                    visibility: acacia_rhi::ShaderStages::COMPUTE,
                    ty: acacia_rhi::BindingType::Sampler(acacia_rhi::SamplerBindingType::Filtering),
                    count: None,
                },
            ])
            .with_label("lookup_sample_array"),
        )
        .unwrap();
    let lookup_group = gpu
        .create_bind_group(&api::BindGroupDescriptor {
            lifetime: acacia_rhi::BindGroupLifetime::Transient,
            label: Some("lookup_sample_array"),
            layout: &lookup_layout,
            entries: &[
                api::BindGroupEntry {
                    binding: 10,
                    resource: parameters.as_entire_binding(),
                },
                api::BindGroupEntry {
                    binding: 18,
                    resource: api::BindingResource::TextureView(&lookup.view),
                },
                api::BindGroupEntry {
                    binding: 19,
                    resource: api::BindingResource::Sampler(&lookup.sampler),
                },
            ],
        })
        .unwrap();
    let pipeline = pipeline(gpu, &shaders, PROBE.name, &[Some(&inputs), Some(&lookup_layout)]);
    let mut encoder = gpu.create_command_encoder(&Default::default());
    {
        let mut pass = encoder.begin_compute_pass(&Default::default());
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.set_bind_group(1, &lookup_group, &[]);
        pass.dispatch_workgroups(POINTS.len() as u32, 1, 1);
    }
    let command = encoder.finish();
    drop(lookup_group);
    drop(group);
    drop(pipeline);
    drop(grown);
    drop(parameters);
    drop(lighting);
    let after = gpu
        .submit(command)
        .expect("encoded lookup retains its texture and sampler");
    let bytes = pollster::block_on(gpu.read_buffer(&output, 0..output.size(), Some(after))).unwrap();
    let values: Vec<[f32; 4]> = bytes
        .as_chunks::<16>()
        .0
        .iter()
        .map(|word| bytemuck::pod_read_unaligned(word))
        .collect();
    for (sample, values) in values.as_chunks::<6>().0.iter().enumerate() {
        for pair in values.as_chunks::<2>().0 {
            for channel in 0..4 {
                let error = (pair[0][channel] - pair[1][channel]).abs();
                assert!(
                    error <= 1e-5 * pair[1][channel].abs().max(1.0),
                    "lookup sample {sample} channel {channel}: {:?} differs from original {:?}",
                    pair[0],
                    pair[1],
                );
            }
        }
    }
}

#[test]
fn shared_lookup_preserves_tables_filtering_and_encoded_lifetime() {
    if let Some(gpu) = acacia_gpu_test_support::linked_gpu() {
        check(&gpu, false);
        check(&gpu, true);
    }
    if let Some(gpu) = acacia_shader_test_support::portable_gpu() {
        check(&gpu, false);
        check(&gpu, true);
    }
}
