use std::ops::Range;

use crate::{
    BufferSlice, BufferUsages, Color, DepthStencilState, IndexFormat, PrimitiveTopology,
    RenderCommand, TextureFormat, VertexAttribute, VertexBufferLayout, VertexFormat,
    VertexStepMode,
};

use super::command_test_support::{
    assert_invalid, capabilities, render_fixture, render_pipeline, validate_render,
};

#[test]
fn viewport_state_must_be_finite_and_within_device_limits() {
    let capabilities = capabilities();
    let (descriptor, resolver) = render_fixture(1, 1, None);
    let viewport = |x, y, width, height, min_depth, max_depth| RenderCommand::SetViewport {
        x,
        y,
        width,
        height,
        min_depth,
        max_depth,
    };

    validate_render(
        descriptor.clone(),
        vec![viewport(0.0, 0.0, 8.0, 8.0, 0.0, 1.0)],
        &capabilities,
        &resolver,
    )
    .unwrap();

    for command in [
        viewport(f32::NAN, 0.0, 8.0, 8.0, 0.0, 1.0),
        viewport(0.0, 0.0, -1.0, 8.0, 0.0, 1.0),
        viewport(0.0, 0.0, 8.0, -1.0, 0.0, 1.0),
        viewport(0.0, 0.0, 8.0, 8.0, -0.1, 1.0),
        viewport(0.0, 0.0, 8.0, 8.0, 1.1, 1.0),
        viewport(0.0, 0.0, 8.0, 8.0, 0.75, 0.5),
    ] {
        assert_invalid(
            validate_render(descriptor.clone(), vec![command], &capabilities, &resolver),
            "viewport is invalid",
        );
    }
    for command in [
        viewport(0.0, 0.0, 9.0, 8.0, 0.0, 1.0),
        viewport(0.0, 0.0, 8.0, 9.0, 0.0, 1.0),
        viewport(-17.0, 0.0, 8.0, 8.0, 0.0, 1.0),
        viewport(0.0, -17.0, 8.0, 8.0, 0.0, 1.0),
        viewport(8.0, 0.0, 8.0, 8.0, 0.0, 1.0),
        viewport(0.0, 8.0, 8.0, 8.0, 0.0, 1.0),
    ] {
        assert_invalid(
            validate_render(descriptor.clone(), vec![command], &capabilities, &resolver),
            "viewport dimensions or depth range are invalid",
        );
    }
}

#[test]
fn scissor_rectangles_must_fit_the_attachment() {
    let capabilities = capabilities();
    let (descriptor, resolver) = render_fixture(1, 1, None);
    let scissor = |x, y, width, height| RenderCommand::SetScissorRect {
        x,
        y,
        width,
        height,
    };

    validate_render(
        descriptor.clone(),
        vec![scissor(0, 0, 8, 8)],
        &capabilities,
        &resolver,
    )
    .unwrap();
    for command in [
        scissor(1, 0, 8, 8),
        scissor(0, 1, 8, 8),
        scissor(u32::MAX, 0, 1, 1),
    ] {
        assert_invalid(
            validate_render(descriptor.clone(), vec![command], &capabilities, &resolver),
            "scissor rectangle exceeds the render attachment",
        );
    }
}

#[test]
fn blend_constant_components_must_be_finite() {
    let capabilities = capabilities();
    let (descriptor, resolver) = render_fixture(1, 1, None);
    validate_render(
        descriptor.clone(),
        vec![RenderCommand::SetBlendConstant(Color {
            r: -1.0,
            g: 0.0,
            b: 1.0,
            a: f64::MAX,
        })],
        &capabilities,
        &resolver,
    )
    .unwrap();

    for color in [
        Color {
            r: f64::NAN,
            ..Color::BLACK
        },
        Color {
            a: f64::INFINITY,
            ..Color::BLACK
        },
    ] {
        assert_invalid(
            validate_render(
                descriptor.clone(),
                vec![RenderCommand::SetBlendConstant(color)],
                &capabilities,
                &resolver,
            ),
            "blend constant components must be finite",
        );
    }
}

#[test]
fn vertex_buffer_offsets_must_be_four_byte_aligned() {
    let capabilities = capabilities();
    let (descriptor, mut resolver) = render_fixture(1, 1, None);
    let buffer = resolver.add_buffer(16, BufferUsages::VERTEX);
    let vertex = |offset| RenderCommand::SetVertexBuffer {
        slot: 0,
        slice: BufferSlice {
            buffer,
            offset,
            size: Some(4),
        },
    };

    validate_render(
        descriptor.clone(),
        vec![vertex(4)],
        &capabilities,
        &resolver,
    )
    .unwrap();
    assert_invalid(
        validate_render(descriptor, vec![vertex(2)], &capabilities, &resolver),
        "vertex buffer offset is not four-byte aligned",
    );
}

#[test]
fn only_attributed_vertex_slots_must_be_bound() {
    let capabilities = capabilities();
    let (descriptor, mut resolver) = render_fixture(1, 1, None);
    let empty = VertexBufferLayout {
        array_stride: 0,
        step_mode: VertexStepMode::Vertex,
        attributes: Vec::new(),
    };
    let attributed = VertexBufferLayout {
        array_stride: 8,
        step_mode: VertexStepMode::Vertex,
        attributes: vec![VertexAttribute {
            format: VertexFormat::Float32x2,
            offset: 0,
            shader_location: 0,
        }],
    };
    let mut pipeline = render_pipeline(1, None);
    pipeline.vertex.buffers = vec![empty.clone(), attributed];
    let pipeline = resolver.add_render_pipeline(pipeline, Vec::new());

    assert_invalid(
        validate_render(
            descriptor.clone(),
            vec![
                RenderCommand::SetPipeline(pipeline),
                RenderCommand::Draw {
                    vertices: 0..3,
                    instances: 0..1,
                },
            ],
            &capabilities,
            &resolver,
        ),
        "vertex buffer slot 1 is not bound",
    );

    let buffer = resolver.add_buffer(16, BufferUsages::VERTEX);
    validate_render(
        descriptor.clone(),
        vec![
            RenderCommand::SetPipeline(pipeline),
            RenderCommand::SetVertexBuffer {
                slot: 1,
                slice: BufferSlice {
                    buffer,
                    offset: 0,
                    size: Some(16),
                },
            },
            RenderCommand::Draw {
                vertices: 0..3,
                instances: 0..1,
            },
        ],
        &capabilities,
        &resolver,
    )
    .unwrap();

    let mut empty_pipeline = render_pipeline(1, None);
    empty_pipeline.vertex.buffers = vec![empty];
    let empty_pipeline = resolver.add_render_pipeline(empty_pipeline, Vec::new());
    validate_render(
        descriptor,
        vec![
            RenderCommand::SetPipeline(empty_pipeline),
            RenderCommand::Draw {
                vertices: 0..3,
                instances: 0..1,
            },
        ],
        &capabilities,
        &resolver,
    )
    .unwrap();
}

#[test]
fn pipeline_color_depth_and_sample_state_must_match_the_pass() {
    let capabilities = capabilities();
    let (descriptor, mut resolver) = render_fixture(1, 1, None);
    let matching = resolver.add_render_pipeline(render_pipeline(1, None), Vec::new());
    validate_render(
        descriptor.clone(),
        vec![RenderCommand::SetPipeline(matching)],
        &capabilities,
        &resolver,
    )
    .unwrap();

    let mut wrong_color = render_pipeline(1, None);
    wrong_color.fragment.as_mut().unwrap().targets[0]
        .as_mut()
        .unwrap()
        .format = TextureFormat::Bgra8Unorm;
    let mut wrong_depth = render_pipeline(1, None);
    wrong_depth.depth_stencil = Some(DepthStencilState {
        format: TextureFormat::Depth32Float,
        depth_write_enabled: None,
        depth_compare: None,
        stencil: Default::default(),
        bias: Default::default(),
    });
    let handles = [
        resolver.add_render_pipeline(wrong_color, Vec::new()),
        resolver.add_render_pipeline(wrong_depth, Vec::new()),
        resolver.add_render_pipeline(render_pipeline(4, None), Vec::new()),
    ];
    for pipeline in handles {
        assert_invalid(
            validate_render(
                descriptor.clone(),
                vec![RenderCommand::SetPipeline(pipeline)],
                &capabilities,
                &resolver,
            ),
            "render pipeline color, depth, sample, or multiview state is incompatible with the pass",
        );
    }
}

#[test]
fn pipeline_multiview_mask_must_match_the_pass() {
    let capabilities = capabilities();
    let (descriptor, mut resolver) = render_fixture(2, 1, Some(0b11));
    let matching = resolver.add_render_pipeline(render_pipeline(1, Some(0b11)), Vec::new());
    let wrong = resolver.add_render_pipeline(render_pipeline(1, Some(0b01)), Vec::new());
    validate_render(
        descriptor.clone(),
        vec![RenderCommand::SetPipeline(matching)],
        &capabilities,
        &resolver,
    )
    .unwrap();
    assert_invalid(
        validate_render(
            descriptor,
            vec![RenderCommand::SetPipeline(wrong)],
            &capabilities,
            &resolver,
        ),
        "render pipeline color, depth, sample, or multiview state is incompatible with the pass",
    );
}

#[test]
fn indexed_strip_draw_requires_the_pipeline_index_format() {
    let capabilities = capabilities();
    let (descriptor, mut resolver) = render_fixture(1, 1, None);
    let mut pipeline = render_pipeline(1, None);
    pipeline.primitive.topology = PrimitiveTopology::TriangleStrip;
    pipeline.primitive.strip_index_format = Some(IndexFormat::Uint16);
    let pipeline = resolver.add_render_pipeline(pipeline, Vec::new());
    let buffer = resolver.add_buffer(16, BufferUsages::INDEX);
    assert!(
        validate_render(
            descriptor,
            vec![
                RenderCommand::SetPipeline(pipeline),
                RenderCommand::SetIndexBuffer {
                    slice: BufferSlice {
                        buffer,
                        offset: 0,
                        size: Some(16),
                    },
                    format: IndexFormat::Uint32,
                },
                RenderCommand::DrawIndexed {
                    indices: 0..3,
                    base_vertex: 0,
                    instances: 0..1,
                },
            ],
            &capabilities,
            &resolver,
        )
        .is_err()
    );
}

#[test]
fn indexed_draw_range_must_fit_the_bound_index_slice() {
    // Metal enforced indexed-range bounds while wgpu did not.
    let capabilities = capabilities();
    let (descriptor, mut resolver) = render_fixture(1, 1, None);
    let pipeline = resolver.add_render_pipeline(render_pipeline(1, None), Vec::new());
    let buffer = resolver.add_buffer(8, BufferUsages::INDEX);
    let commands = |indices| {
        vec![
            RenderCommand::SetPipeline(pipeline),
            RenderCommand::SetIndexBuffer {
                slice: BufferSlice {
                    buffer,
                    offset: 0,
                    size: Some(6),
                },
                format: IndexFormat::Uint16,
            },
            RenderCommand::DrawIndexed {
                indices,
                base_vertex: 0,
                instances: 0..1,
            },
        ]
    };

    validate_render(descriptor.clone(), commands(0..3), &capabilities, &resolver).unwrap();
    assert_invalid(
        validate_render(descriptor, commands(0..4), &capabilities, &resolver),
        "index range exceeds the bound slice",
    );
}

#[test]
fn indexed_draw_range_respects_the_index_format() {
    // Metal enforced indexed-range bounds while wgpu did not.
    let capabilities = capabilities();
    let (descriptor, mut resolver) = render_fixture(1, 1, None);
    let pipeline = resolver.add_render_pipeline(render_pipeline(1, None), Vec::new());
    let buffer = resolver.add_buffer(8, BufferUsages::INDEX);
    let commands = |format| {
        vec![
            RenderCommand::SetPipeline(pipeline),
            RenderCommand::SetIndexBuffer {
                slice: BufferSlice {
                    buffer,
                    offset: 0,
                    size: Some(8),
                },
                format,
            },
            RenderCommand::DrawIndexed {
                indices: 0..4,
                base_vertex: 0,
                instances: 0..1,
            },
        ]
    };

    validate_render(
        descriptor.clone(),
        commands(IndexFormat::Uint16),
        &capabilities,
        &resolver,
    )
    .unwrap();
    assert_invalid(
        validate_render(
            descriptor,
            commands(IndexFormat::Uint32),
            &capabilities,
            &resolver,
        ),
        "index range exceeds the bound slice",
    );
}

#[test]
fn indexed_draw_range_includes_the_start() {
    // Metal enforced indexed-range bounds while wgpu did not.
    let capabilities = capabilities();
    let (descriptor, mut resolver) = render_fixture(1, 1, None);
    let pipeline = resolver.add_render_pipeline(render_pipeline(1, None), Vec::new());
    let buffer = resolver.add_buffer(8, BufferUsages::INDEX);
    let commands = |indices| {
        vec![
            RenderCommand::SetPipeline(pipeline),
            RenderCommand::SetIndexBuffer {
                slice: BufferSlice {
                    buffer,
                    offset: 0,
                    size: Some(8),
                },
                format: IndexFormat::Uint16,
            },
            RenderCommand::DrawIndexed {
                indices,
                base_vertex: 0,
                instances: 0..1,
            },
        ]
    };

    validate_render(descriptor.clone(), commands(0..3), &capabilities, &resolver).unwrap();
    assert_invalid(
        validate_render(descriptor, commands(2..5), &capabilities, &resolver),
        "index range exceeds the bound slice",
    );
}

#[test]
fn indexed_draw_without_an_index_buffer_is_rejected() {
    // Metal enforced indexed-range bounds while wgpu did not; this prerequisite is unchanged.
    let capabilities = capabilities();
    let (descriptor, mut resolver) = render_fixture(1, 1, None);
    let pipeline = resolver.add_render_pipeline(render_pipeline(1, None), Vec::new());

    assert_invalid(
        validate_render(
            descriptor,
            vec![
                RenderCommand::SetPipeline(pipeline),
                RenderCommand::DrawIndexed {
                    indices: 0..3,
                    base_vertex: 0,
                    instances: 0..1,
                },
            ],
            &capabilities,
            &resolver,
        ),
        "indexed draw has no index buffer",
    );
}

#[test]
fn reversed_vertex_instance_and_index_ranges_are_rejected() {
    let capabilities = capabilities();
    let (descriptor, mut resolver) = render_fixture(1, 1, None);
    let pipeline = resolver.add_render_pipeline(render_pipeline(1, None), Vec::new());
    let reversed = Range { start: 3, end: 0 };
    for draw in [
        RenderCommand::Draw {
            vertices: reversed.clone(),
            instances: 0..1,
        },
        RenderCommand::Draw {
            vertices: 0..3,
            instances: reversed.clone(),
        },
    ] {
        assert_invalid(
            validate_render(
                descriptor.clone(),
                vec![RenderCommand::SetPipeline(pipeline), draw],
                &capabilities,
                &resolver,
            ),
            "draw range is reversed",
        );
    }

    let index = resolver.add_buffer(16, BufferUsages::INDEX);
    assert_invalid(
        validate_render(
            descriptor,
            vec![
                RenderCommand::SetPipeline(pipeline),
                RenderCommand::SetIndexBuffer {
                    slice: BufferSlice {
                        buffer: index,
                        offset: 0,
                        size: Some(16),
                    },
                    format: IndexFormat::Uint16,
                },
                RenderCommand::DrawIndexed {
                    indices: reversed,
                    base_vertex: 0,
                    instances: 0..1,
                },
            ],
            &capabilities,
            &resolver,
        ),
        "draw range is reversed",
    );
}
