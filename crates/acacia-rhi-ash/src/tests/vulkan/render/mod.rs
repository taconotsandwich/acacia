use super::*;

#[test]
fn index_formats_select_the_matching_vulkan_index_width() {
    assert_eq!(index_type(IndexFormat::Uint16), vk::IndexType::UINT16);
    assert_eq!(index_type(IndexFormat::Uint32), vk::IndexType::UINT32);
}

#[test]
fn viewport_and_scissor_preserve_rhi_top_left_coordinates() {
    // A positive height, not the wgpu-style negative-height flip: the emitted SPIR-V already
    // flips Y, so flipping again here would invert every rendered image.
    let native = viewport([10.0, 20.0, 30.0, 40.0, 0.25, 0.75]);
    assert_eq!(native.x, 10.0);
    assert_eq!(native.y, 20.0);
    assert_eq!(native.width, 30.0);
    assert_eq!(native.height, 40.0);
    assert_eq!(native.min_depth, 0.25);
    assert_eq!(native.max_depth, 0.75);

    let scissor = scissor_rect([2, 3, 100, 200]);
    assert_eq!(scissor.offset, vk::Offset2D { x: 2, y: 3 });
    assert_eq!(
        scissor.extent,
        vk::Extent2D {
            width: 100,
            height: 200
        }
    );
}

#[test]
fn blend_constants_and_stencil_references_preserve_rhi_values() {
    assert_eq!(
        blend_constants(Color {
            r: 0.1,
            g: 0.2,
            b: 0.3,
            a: 0.4,
        }),
        [0.1, 0.2, 0.3, 0.4]
    );
    assert_eq!(stencil_faces(), vk::StencilFaceFlags::FRONT_AND_BACK);
}

#[test]
fn live_draw_range_uses_vertex_count_not_sum() {
    use acacia_rhi::{
        AttachmentOps, BlendComponent, BlendFactor, BlendOperation, BlendState, BufferDataLayout, BufferDescriptor,
        BufferReadback, BufferTextureCopyView, BufferUsages, Color, ColorAttachment, ColorTargetState, ColorWrites,
        CommandPacket, Extent3d, FragmentState, FrameOperation, GraphicsFeatures, LoadOp, MemoryIntent, ObjectHandle,
        OrderedSubmission, Origin3d, PollMode, PrimitiveState, PrimitiveTopology, RenderCommand, RenderPassDescriptor,
        RenderPassPacket, RenderPipelineDescriptor, RhiDevice, ShaderEntryPointId, StoreOp, TextureAspect,
        TextureCopyView, TextureDescriptor, TextureDimension, TextureFormat, TextureUsages, TextureViewDescriptor,
        TransferCommand, TransferPacket, VertexState,
    };
    use std::{
        future::Future,
        task::{Context, Poll, Waker},
    };

    let Some(device) = crate::vulkan::live_device::live_adapter().and_then(|live| live.open(GraphicsFeatures::empty()))
    else {
        return;
    };
    let shader = device
        .create_shader(&super::super::shaders::test_point_render_shader_descriptor())
        .unwrap();
    let pipeline = device
        .create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("draw range count".into()),
            bind_group_layouts: Vec::new(),
            immediate_data_size: 0,
            vertex: VertexState {
                shader,
                entry_point: ShaderEntryPointId::new(1, 1).unwrap(),
                buffers: Vec::new(),
                constants: Vec::new(),
            },
            primitive: PrimitiveState {
                topology: PrimitiveTopology::PointList,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(FragmentState {
                shader,
                entry_point: ShaderEntryPointId::new(1, 2).unwrap(),
                targets: vec![Some(ColorTargetState {
                    format: TextureFormat::Rgba8Unorm,
                    blend: Some(BlendState {
                        color: BlendComponent::REPLACE,
                        alpha: BlendComponent {
                            src_factor: BlendFactor::Constant,
                            dst_factor: BlendFactor::One,
                            operation: BlendOperation::Add,
                        },
                    }),
                    write_mask: ColorWrites::ALL,
                })],
                constants: Vec::new(),
            }),
            multiview_mask: None,
        })
        .unwrap();
    let texture = device
        .create_texture(&TextureDescriptor {
            label: Some("point target".into()),
            size: Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: TextureFormat::Rgba8Unorm,
            usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
            memory: MemoryIntent::GpuOnly,
            view_formats: Vec::new(),
        })
        .unwrap();
    let view = device
        .create_texture_view(texture, &TextureViewDescriptor::default())
        .unwrap();
    let readback = device
        .create_buffer(&BufferDescriptor {
            label: Some("point readback".into()),
            size: 256,
            usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
            memory: MemoryIntent::CpuReadback,
        })
        .unwrap();

    let id = device
        .submit(OrderedSubmission {
            label: None,
            packets: vec![CommandPacket {
                label: None,
                operations: vec![
                    FrameOperation::Render(RenderPassPacket {
                        descriptor: RenderPassDescriptor {
                            label: None,
                            color_attachments: vec![Some(ColorAttachment {
                                view,
                                resolve_target: None,
                                ops: AttachmentOps {
                                    load: LoadOp::Clear(Color {
                                        r: 0.0,
                                        g: 0.0,
                                        b: 0.0,
                                        a: 0.0,
                                    }),
                                    store: StoreOp::Store,
                                },
                            })],
                            depth_stencil_attachment: None,
                            timestamp_writes: None,
                            occlusion_query_set: None,
                            multiview_mask: None,
                        },
                        commands: vec![
                            RenderCommand::SetPipeline(pipeline),
                            RenderCommand::SetBlendConstant(Color {
                                r: 0.0,
                                g: 0.0,
                                b: 0.0,
                                a: 0.25,
                            }),
                            RenderCommand::Draw {
                                vertices: 1..2,
                                instances: 0..1,
                            },
                        ],
                    }),
                    FrameOperation::Transfer(TransferPacket {
                        label: None,
                        commands: vec![TransferCommand::CopyTextureToBuffer {
                            source: TextureCopyView {
                                texture,
                                mip_level: 0,
                                origin: Origin3d::default(),
                                aspect: TextureAspect::All,
                            },
                            destination: BufferTextureCopyView {
                                buffer: readback,
                                layout: BufferDataLayout {
                                    offset: 0,
                                    bytes_per_row: Some(256),
                                    rows_per_image: Some(1),
                                },
                            },
                            size: Extent3d {
                                width: 1,
                                height: 1,
                                depth_or_array_layers: 1,
                            },
                        }],
                    }),
                ],
            }],
        })
        .unwrap();
    device.poll(PollMode::WaitFor(id)).unwrap();
    let mut future = device.read_buffer(BufferReadback {
        buffer: readback,
        range: 0..256,
        after: id,
    });
    let mut context = Context::from_waker(Waker::noop());
    let Poll::Ready(Ok(bytes)) = Future::poll(future.as_mut(), &mut context) else {
        panic!("expected synchronous readback");
    };
    assert!(
        (30..=90).contains(&bytes[3]),
        "expected single point (~64), got alpha {}",
        bytes[3]
    );

    device.destroy(ObjectHandle::Buffer(readback)).unwrap();
    device.destroy(ObjectHandle::TextureView(view)).unwrap();
    device.destroy(ObjectHandle::Texture(texture)).unwrap();
    device.destroy(ObjectHandle::RenderPipeline(pipeline)).unwrap();
    device.destroy(ObjectHandle::Shader(shader)).unwrap();
}
