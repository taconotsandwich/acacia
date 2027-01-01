use acacia_core::engine::ToGlam;
mod scene;

use super::history::{each_device, read_texture_center};
use crate::lighting::direct::scene::shader_library;
use acacia_gpu::GpuDevice;
use acacia_gpu::api::{
    BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindingResource, Buffer, BufferBinding,
    CommandEncoderDescriptor, ComputePassDescriptor, ComputePipeline, ComputePipelineDescriptor,
    PipelineCompilationOptions, PipelineLayoutDescriptor, ShaderModuleDescriptor, TexelCopyTextureInfo, Texture,
};
use acacia_rhi::{
    BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, BufferBindingType, BufferDescriptor,
    StorageTextureAccess, TextureDescriptor, TextureDimension, TextureViewDescriptor,
};
use acacia_rhi::{
    BufferDataLayout, BufferUsages, Extent3d, Origin3d, ShaderStages, TextureAspect, TextureFormat, TextureSampleType,
    TextureUsages, TextureViewDimension,
};
use acacia_shader::{ShaderLibrary, VariantKey};
use glam::{Mat4, Vec3, Vec4};
use scene::{CASES, Samples};
use std::collections::BTreeSet;

struct Kernel {
    layout: BindGroupLayout,
    pipeline: ComputePipeline,
}

impl Kernel {
    fn new(gpu: &GpuDevice, shaders: &ShaderLibrary) -> Self {
        let sampled = |binding| BindGroupLayoutEntry {
            binding,
            visibility: ShaderStages::COMPUTE,
            ty: BindingType::Texture {
                sample_type: if matches!(binding, 1 | 2) {
                    TextureSampleType::Uint
                } else {
                    TextureSampleType::Float { filterable: false }
                },
                view_dimension: TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let buffer = |binding, ty| BindGroupLayoutEntry {
            binding,
            visibility: ShaderStages::COMPUTE,
            ty: BindingType::Buffer {
                ty,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let layout = gpu
            .create_bind_group_layout(
                &BindGroupLayoutDescriptor::new(vec![
                    sampled(0),
                    sampled(1),
                    sampled(2),
                    sampled(3),
                    BindGroupLayoutEntry {
                        binding: 4,
                        visibility: ShaderStages::COMPUTE,
                        ty: BindingType::StorageTexture {
                            access: StorageTextureAccess::WriteOnly,
                            format: TextureFormat::Rgba16Float,
                            view_dimension: TextureViewDimension::D2,
                        },
                        count: None,
                    },
                    buffer(5, BufferBindingType::Uniform),
                    sampled(6),
                    buffer(8, BufferBindingType::Storage { read_only: true }),
                ])
                .with_label("ssr_kernel_geometry"),
            )
            .unwrap();
        let module = gpu
            .create_shader_module(&ShaderModuleDescriptor {
                label: Some("ssr_kernel_geometry"),
                package: shaders.package(&VariantKey::new("ssr_f32", BTreeSet::new())).unwrap(),
            })
            .unwrap();
        let pipeline_layout = gpu
            .create_pipeline_layout(&PipelineLayoutDescriptor {
                label: Some("ssr_kernel_geometry"),
                bind_group_layouts: &[Some(&layout)],
                immediate_size: 0,
            })
            .unwrap();
        let pipeline = gpu
            .create_compute_pipeline(&ComputePipelineDescriptor {
                label: Some("ssr_kernel_geometry"),
                layout: Some(&pipeline_layout),
                module: &module,
                entry_point: Some("cs_main"),
                compilation_options: PipelineCompilationOptions::default(),
                cache: None,
            })
            .unwrap();
        Self { layout, pipeline }
    }

    fn run(&self, gpu: &GpuDevice, samples: &Samples, hierarchical: bool) -> Vec4 {
        let size = samples.size;
        let depth = texture(
            gpu,
            size,
            TextureFormat::R32Float,
            Some(bytemuck::cast_slice(&samples.depth)),
        );
        let packed_normals = packed_normals(&samples.normals);
        let normals = texture(
            gpu,
            size,
            TextureFormat::Rgba16Uint,
            Some(bytemuck::cast_slice(&packed_normals)),
        );
        let material = texture(
            gpu,
            size,
            TextureFormat::Rg16Uint,
            Some(bytemuck::cast_slice(&vec![
                [26_u16 << 8, 0x3c00];
                (size * size) as usize
            ])),
        );
        let radiance = texture(
            gpu,
            size,
            TextureFormat::Rgba32Float,
            Some(bytemuck::cast_slice(&samples.radiance)),
        );
        let output = texture(gpu, size, TextureFormat::Rgba16Float, None);
        let (pyramid, levels) = min_pyramid(&samples.depth, size);
        let hierarchy = buffer(gpu, bytemuck::cast_slice(&pyramid), BufferUsages::STORAGE);
        let uniforms = buffer(
            gpu,
            &parameters(samples, if hierarchical { levels } else { 0 }),
            BufferUsages::UNIFORM,
        );
        let depth_view = depth.create_view(&TextureViewDescriptor::default());
        let normal_view = normals.create_view(&TextureViewDescriptor::default());
        let material_view = material.create_view(&TextureViewDescriptor::default());
        let radiance_view = radiance.create_view(&TextureViewDescriptor::default());
        let output_view = output.create_view(&TextureViewDescriptor::default());
        let group = gpu
            .create_bind_group(&BindGroupDescriptor {
                lifetime: acacia_rhi::BindGroupLifetime::Transient,
                label: Some("ssr_kernel_geometry"),
                layout: &self.layout,
                entries: &[
                    BindGroupEntry {
                        binding: 0,
                        resource: BindingResource::TextureView(&depth_view),
                    },
                    BindGroupEntry {
                        binding: 1,
                        resource: BindingResource::TextureView(&normal_view),
                    },
                    BindGroupEntry {
                        binding: 2,
                        resource: BindingResource::TextureView(&material_view),
                    },
                    BindGroupEntry {
                        binding: 3,
                        resource: BindingResource::TextureView(&radiance_view),
                    },
                    BindGroupEntry {
                        binding: 4,
                        resource: BindingResource::TextureView(&output_view),
                    },
                    whole(5, &uniforms),
                    BindGroupEntry {
                        binding: 6,
                        resource: BindingResource::TextureView(&depth_view),
                    },
                    whole(8, &hierarchy),
                ],
            })
            .unwrap();
        let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor {
            label: Some("ssr_kernel_geometry"),
        });
        {
            let mut pass = encoder.begin_compute_pass(&ComputePassDescriptor {
                label: Some("ssr_kernel_geometry"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.dispatch_workgroups(size.div_ceil(8), size.div_ceil(8), 1);
        }
        gpu.submit(encoder.finish()).unwrap();
        read_texture_center(gpu, &output, size, size)
    }
}

fn packed_normals(normals: &[[f32; 4]]) -> Vec<[u16; 4]> {
    normals
        .iter()
        .map(|normal| {
            let n = Vec3::new(normal[0], normal[1], normal[2]);
            let length = n.length_squared();
            if !length.is_finite() || length <= 1e-12 {
                return [0; 4];
            }
            let scale = (n.x.abs() + n.y.abs() + n.z.abs()).recip();
            let mut x = n.x * scale;
            let mut y = n.y * scale;
            if n.z < 0.0 {
                let original_x = x;
                x = (1.0 - y.abs()) * if x >= 0.0 { 1.0 } else { -1.0 };
                y = (1.0 - original_x.abs()) * if y >= 0.0 { 1.0 } else { -1.0 };
            }
            [
                ((x.clamp(-1.0, 1.0) * 32767.0) + 32768.0).round() as u16,
                ((y.clamp(-1.0, 1.0) * 32767.0) + 32768.0).round() as u16,
                0,
                0,
            ]
        })
        .collect()
}

fn whole(binding: u32, buffer: &Buffer) -> BindGroupEntry<'_> {
    BindGroupEntry {
        binding,
        resource: BindingResource::Buffer(BufferBinding {
            buffer,
            offset: 0,
            size: None,
        }),
    }
}

fn buffer(gpu: &GpuDevice, bytes: &[u8], usage: BufferUsages) -> Buffer {
    let buffer = gpu
        .create_buffer(&BufferDescriptor::labeled(
            "ssr_kernel_geometry",
            bytes.len() as u64,
            usage | BufferUsages::COPY_DST,
        ))
        .unwrap();
    gpu.write_buffer(&buffer, 0, bytes).unwrap();
    buffer
}

fn texture(gpu: &GpuDevice, size: u32, format: TextureFormat, bytes: Option<&[u8]>) -> Texture {
    let extent = Extent3d {
        width: size,
        height: size,
        depth_or_array_layers: 1,
    };
    let texture = gpu
        .create_texture(
            &TextureDescriptor::new(
                extent,
                TextureDimension::D2,
                format,
                if bytes.is_some() {
                    TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST
                } else {
                    TextureUsages::STORAGE_BINDING | TextureUsages::COPY_SRC
                },
            )
            .with_label("ssr_kernel_geometry"),
        )
        .unwrap();
    if let Some(bytes) = bytes {
        assert_eq!(bytes.len() % (size * size) as usize, 0);
        gpu.write_texture(
            TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: Origin3d::default(),
                aspect: TextureAspect::All,
            },
            bytes,
            BufferDataLayout {
                offset: 0,
                bytes_per_row: Some(bytes.len() as u32 / size),
                rows_per_image: Some(size),
            },
            extent,
        )
        .unwrap();
    }
    texture
}

// The independently supplied uniform data uses the existing validated416-byte
// SSR ABI. No production projection or trace implementation is copied here.
fn parameters(samples: &Samples, levels: u32) -> Vec<u8> {
    let projection = acacia_render3d::Camera3D::default()
        .with_projection_type(acacia_render3d::ProjectionType::Perspective)
        .with_aspect(1.0)
        .unwrap()
        .with_lens(
            acacia_render3d::CameraLens::default()
                .with_field_of_view(2.0 * 0.5_f32.atan())
                .with_near_clip(0.1)
                .with_far_clip(50.0),
        )
        .unwrap()
        .projection_matrix()
        .to_glam();
    let view = Mat4::from_translation(Vec3::new(0.0, 0.0, -3.0));
    let previous = projection * view;
    let mut bytes = Vec::new();
    for matrix in [
        projection,
        projection.inverse(),
        view.inverse(),
        view,
        previous,
        previous.inverse(),
    ] {
        for value in matrix.to_cols_array() {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
    }
    for value in [samples.size as f32, samples.size as f32] {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    bytes.extend_from_slice(&512_u32.to_le_bytes());
    for value in [0.1_f32, samples.max_distance, 1.0] {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    bytes.extend_from_slice(&levels.to_le_bytes());
    bytes.extend_from_slice(&1_u32.to_le_bytes());
    assert_eq!(bytes.len(), 416);
    bytes
}

fn min_pyramid(depth: &[f32], size: u32) -> (Vec<f32>, u32) {
    assert_eq!(depth.len(), (size * size) as usize);
    let mut pyramid = depth.to_vec();
    let mut previous = depth.to_vec();
    let mut extent = size;
    let mut levels = 1;
    while extent > 1 {
        let next_extent = extent / 2;
        let mut next = Vec::new();
        for y in 0..next_extent {
            for x in 0..next_extent {
                let mut nearest = 1.0_f32;
                for dy in 0..2 {
                    for dx in 0..2 {
                        nearest = nearest.min(previous[((2 * y + dy) * extent + 2 * x + dx) as usize]);
                    }
                }
                next.push(nearest);
            }
        }
        pyramid.extend_from_slice(&next);
        previous = next;
        extent = next_extent;
        levels += 1;
    }
    (pyramid, levels)
}

fn check(gpu: &GpuDevice) {
    let shaders = shader_library(gpu);
    let kernel = Kernel::new(gpu, &shaders);
    for case in CASES {
        let samples = Samples::new(case);
        println!("SSR independent geometry conditioned: {case:?}");
        for hierarchical in [false, true] {
            let actual = kernel.run(gpu, &samples, hierarchical);
            println!("SSR actual kernel completed: {case:?}, HiZ={hierarchical}, rgba={actual:?}");
            assert!(actual.is_finite());
            if let Some(expected) = samples.expected {
                assert!(
                    (actual.truncate() - expected).abs().max_element() < 0.02,
                    "{case:?}, HiZ={hierarchical}: actual incoming source radiance must match independently visible first surface"
                );
                assert!(
                    actual.w > 0.2 && actual.w < 0.95,
                    "a real resolved hit must carry fractional confidence: {case:?}, HiZ={hierarchical}"
                );
            } else {
                assert_eq!(
                    actual,
                    Vec4::ZERO,
                    "{case:?}, HiZ={hierarchical}: no admitted finite-slab hit"
                );
            }
        }
    }
}

#[test]
fn ssr_kernel_matches_independent_surface_crossings_in_linear_and_hiz() {
    each_device(check);
}

#[test]
fn ssr_kernel_geometry_proves_front_behind_and_occluded_surfaces() {
    for case in CASES {
        drop(Samples::new(case));
        println!("SSR independent geometry CPU control completed: {case:?}");
    }
}
