//! All encoded controls traverse actual R16Float storage and the shared decoder.
use std::collections::BTreeSet;

use acacia_gpu::GpuDevice;
use acacia_gpu::api::{
    BindGroupDescriptor, BindGroupEntry, BindingResource, FragmentState, PipelineLayoutDescriptor,
    RenderPassColorAttachment, RenderPassDescriptor, RenderPipelineDescriptor, ShaderModuleDescriptor,
    TexelCopyBufferInfo, TexelCopyTextureInfo, Texture, VertexState,
};
use acacia_rhi::{
    AttachmentOps, BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, BufferDataLayout, BufferDescriptor,
    BufferUsages, Color, ColorTargetState, ColorWrites, Extent3d, LoadOp, MultisampleState, Origin3d, PrimitiveState,
    ShaderStages, StoreOp, TextureAspect, TextureDescriptor, TextureDimension, TextureFormat, TextureSampleType,
    TextureUsages, TextureViewDimension,
};
use acacia_shader::{ShaderVariantSet, VariantKey};

const WIDTH: u32 = 256;
const HEIGHT: u32 = 128;
const SOURCE: &str = "
#import \"../shaders/pbr/gbuffer_encode.wgsl\"
@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let x = f32(i32(index & 1u) * 4 - 1);
    let y = f32(i32(index & 2u) * 2 - 1);
    return vec4<f32>(x, y, 0.0, 1.0);
}
#ifdef DECODE
@group(0) @binding(0) var payload: texture_2d<f32>;
@fragment
fn fs_main(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let controls = decode_subsurface_payload(textureLoad(payload, vec2<i32>(pos.xy), 0).r);
    return vec4<f32>(controls.x, round(controls.y * 127.0) / 255.0, 0.0, 1.0);
}
#else
@fragment
fn fs_main(@builtin(position) pos: vec4<f32>) -> @location(0) f32 {
    let value = u32(pos.y) * 256u + u32(pos.x);
    return encode_subsurface_payload(f32(value >> 7u) / 255.0, f32(value & 127u) / 127.0);
}
#endif
";
pub(crate) const SHADERS: &[ShaderVariantSet] = &[ShaderVariantSet {
    name: "subsurface_payload_storage",
    root_path: "tests/subsurface_payload_storage.wgsl",
    root_source: SOURCE,
    includes: acacia_material::shader_registry::PBR_GBUFFER.includes,
    define_sets: &[&[], &["DECODE"]],
}];

pub fn qualify(gpu: &GpuDevice) {
    let registry = crate::shader_scenes::shader_registry(vec![("subsurface-storage-test", SHADERS)]);
    let library =
        acacia_shader_test_support::shared_library(&registry, acacia_shader_test_support::shader_backend(gpu));
    let payload = texture(gpu, TextureFormat::R16Float);
    let decoded = texture(gpu, TextureFormat::Rgba8Unorm);
    let view = payload.create_view(&Default::default());
    let decoded_view = decoded.create_view(&Default::default());
    let layout = gpu
        .create_bind_group_layout(
            &BindGroupLayoutDescriptor::new(vec![BindGroupLayoutEntry {
                binding: 0,
                visibility: ShaderStages::FRAGMENT,
                ty: BindingType::Texture {
                    sample_type: TextureSampleType::Float { filterable: false },
                    view_dimension: TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            }])
            .with_label("subsurface_payload_decode"),
        )
        .unwrap();
    let group = gpu
        .create_bind_group(&BindGroupDescriptor {
            lifetime: acacia_rhi::BindGroupLifetime::Transient,
            label: Some("subsurface_payload_decode"),
            layout: &layout,
            entries: &[BindGroupEntry {
                binding: 0,
                resource: BindingResource::TextureView(&view),
            }],
        })
        .unwrap();
    let mut encoder = gpu.create_command_encoder(&Default::default());
    for decode in [false, true] {
        let defines = if decode {
            BTreeSet::from(["DECODE".to_owned()])
        } else {
            BTreeSet::new()
        };
        let shader = gpu
            .create_shader_module(&ShaderModuleDescriptor {
                label: Some("subsurface_payload_storage"),
                package: library
                    .package(&VariantKey::new("subsurface_payload_storage", defines))
                    .unwrap(),
            })
            .unwrap();
        let group_layouts = [Some(&layout)];
        let pipeline_layout = gpu
            .create_pipeline_layout(&PipelineLayoutDescriptor {
                label: Some("subsurface_payload_storage"),
                bind_group_layouts: if decode { &group_layouts } else { &[] },
                immediate_size: 0,
            })
            .unwrap();
        let pipeline = gpu
            .create_render_pipeline(&RenderPipelineDescriptor {
                label: Some("subsurface_payload_storage"),
                layout: Some(&pipeline_layout),
                vertex: VertexState {
                    module: &shader,
                    entry_point: Some("vs_main"),
                    buffers: &[],
                    compilation_options: Default::default(),
                },
                fragment: Some(FragmentState {
                    module: &shader,
                    entry_point: Some("fs_main"),
                    targets: &[Some(ColorTargetState {
                        format: if decode {
                            TextureFormat::Rgba8Unorm
                        } else {
                            TextureFormat::R16Float
                        },
                        blend: None,
                        write_mask: ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: PrimitiveState::default(),
                depth_stencil: None,
                multisample: MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            })
            .unwrap();
        let attachments = [Some(RenderPassColorAttachment {
            view: if decode { &decoded_view } else { &view },
            depth_slice: None,
            resolve_target: None,
            ops: AttachmentOps {
                load: LoadOp::Clear(Color::TRANSPARENT),
                store: StoreOp::Store,
            },
        })];
        let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
            color_attachments: &attachments,
            ..Default::default()
        });
        pass.set_pipeline(&pipeline);
        if decode {
            pass.set_bind_group(0, &group, &[]);
        }
        pass.draw(0..3, 0..1);
    }
    let staging = gpu
        .create_buffer(&BufferDescriptor::labeled(
            "subsurface_payload_bits",
            u64::from(WIDTH * HEIGHT * 2),
            BufferUsages::COPY_DST | BufferUsages::MAP_READ,
        ))
        .unwrap();
    encoder.copy_texture_to_buffer(
        TexelCopyTextureInfo {
            texture: &payload,
            mip_level: 0,
            origin: Origin3d::default(),
            aspect: TextureAspect::All,
        },
        TexelCopyBufferInfo {
            buffer: &staging,
            layout: BufferDataLayout {
                offset: 0,
                bytes_per_row: Some(WIDTH * 2),
                rows_per_image: Some(HEIGHT),
            },
        },
        Extent3d {
            width: WIDTH,
            height: HEIGHT,
            depth_or_array_layers: 1,
        },
    );
    let submission = gpu.submit(encoder.finish()).unwrap();
    let mut bits = Vec::new();
    pollster::block_on(gpu.map_buffer(&staging, 0..staging.size(), Some(submission), |bytes| {
        bits.extend(
            bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|b| u16::from_le_bytes([b[0], b[1]])),
        );
    }))
    .unwrap();
    assert_eq!(bits.len(), 32768);
    let controls = pollster::block_on(acacia_gpu::read_texture_rgba8(gpu, &decoded, WIDTH, HEIGHT));
    assert_eq!(controls.len(), 32768 * 4);
    for (value, (bits, controls)) in bits.into_iter().zip(controls.as_chunks::<4>().0.iter()).enumerate() {
        let expected = if value < 30720 {
            0x0400 + value
        } else {
            0x8400 + value - 30720
        } as u16;
        assert_eq!(bits, expected, "actual R16Float payload {value}");
        assert!(
            (1..31).contains(&((bits >> 10) & 31)),
            "payload {value} must be finite NORMAL"
        );
        assert_eq!(
            controls,
            &[(value >> 7) as u8, (value & 127) as u8, 0, 255],
            "shared decode after storage {value}"
        );
    }
    eprintln!("all32768 finite-normal payloads round-trip through R16Float and shared decoder");
}

fn texture(gpu: &GpuDevice, format: TextureFormat) -> Texture {
    gpu.create_texture(
        &TextureDescriptor::new(
            Extent3d {
                width: WIDTH,
                height: HEIGHT,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            format,
            TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_SRC,
        )
        .with_label("subsurface_payload_storage"),
    )
    .unwrap()
}
