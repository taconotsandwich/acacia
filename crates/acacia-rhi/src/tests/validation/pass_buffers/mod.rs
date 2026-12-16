use crate::{
    BufferSlice, BufferUsages, CommandValidationError, ComputeCommand, GraphicsFeatures, IndexFormat, QueryType,
    RenderCommand, TimestampWrites, UsageMismatchError,
};

use super::{
    command_test_support::{
        assert_invalid, assert_usage, capabilities, compute_pipeline, render_fixture, render_pipeline,
        validate_compute, validate_render,
    },
    common::validate_buffer_slice,
    test_support::TestResolver,
};

#[test]
fn vertex_and_index_slices_require_their_usage() {
    let capabilities = capabilities();
    let (descriptor, mut resolver) = render_fixture(1, 1, None);
    let vertex = resolver.add_buffer(16, BufferUsages::INDEX);
    let index = resolver.add_buffer(16, BufferUsages::VERTEX);
    assert_usage(
        validate_render(
            descriptor.clone(),
            vec![RenderCommand::SetVertexBuffer {
                slot: 0,
                slice: BufferSlice {
                    buffer: vertex,
                    offset: 0,
                    size: Some(16),
                },
            }],
            &capabilities,
            &resolver,
        ),
        UsageMismatchError::MissingBufferUsage {
            operation: "buffer slice",
            required: BufferUsages::VERTEX,
            actual: BufferUsages::INDEX,
        },
    );
    assert_usage(
        validate_render(
            descriptor,
            vec![RenderCommand::SetIndexBuffer {
                slice: BufferSlice {
                    buffer: index,
                    offset: 0,
                    size: Some(16),
                },
                format: IndexFormat::Uint16,
            }],
            &capabilities,
            &resolver,
        ),
        UsageMismatchError::MissingBufferUsage {
            operation: "buffer slice",
            required: BufferUsages::INDEX,
            actual: BufferUsages::VERTEX,
        },
    );
}

#[test]
fn buffer_slices_reject_active_readbacks_and_invalid_explicit_ranges() {
    let capabilities = capabilities();
    let (descriptor, mut resolver) = render_fixture(1, 1, None);
    let mapped = resolver.add_mapped_buffer(16, BufferUsages::VERTEX);
    assert_invalid(
        validate_render(
            descriptor.clone(),
            vec![RenderCommand::SetVertexBuffer {
                slot: 0,
                slice: BufferSlice {
                    buffer: mapped,
                    offset: 0,
                    size: Some(16),
                },
            }],
            &capabilities,
            &resolver,
        ),
        CommandValidationError::BufferHasActiveReadback,
    );

    let buffer = resolver.add_buffer(16, BufferUsages::VERTEX);
    let set = |offset, size| RenderCommand::SetVertexBuffer {
        slot: 0,
        slice: BufferSlice {
            buffer,
            offset,
            size: Some(size),
        },
    };
    validate_render(descriptor.clone(), vec![set(4, 12)], &capabilities, &resolver).unwrap();
    assert_invalid(
        validate_render(descriptor.clone(), vec![set(0, 0)], &capabilities, &resolver),
        CommandValidationError::BufferSliceOutOfBounds {
            offset: 0,
            size: 0,
            buffer_size: 16,
        },
    );
    assert_invalid(
        validate_render(descriptor.clone(), vec![set(12, 8)], &capabilities, &resolver),
        CommandValidationError::BufferSliceOutOfBounds {
            offset: 12,
            size: 8,
            buffer_size: 16,
        },
    );
    assert_invalid(
        validate_render(descriptor, vec![set(u64::MAX, 4)], &capabilities, &resolver),
        CommandValidationError::BufferSliceOutOfBounds {
            offset: u64::MAX,
            size: 4,
            buffer_size: 16,
        },
    );
}

#[test]
fn implicit_buffer_slice_rejects_empty_tail_and_resolves_previous_byte() {
    let mut resolver = TestResolver::new();
    let buffer = resolver.add_buffer(16, BufferUsages::VERTEX);

    // Old wgpu rejected an implicit empty tail slice, while old Metal accepted it.
    let size = validate_buffer_slice(
        0,
        Some(0),
        BufferSlice {
            buffer,
            offset: 15,
            size: None,
        },
        BufferUsages::VERTEX,
        &resolver,
    )
    .unwrap();
    assert_eq!(size, 1);
    assert!(matches!(
        validate_buffer_slice(
            0,
            Some(0),
            BufferSlice {
                buffer,
                offset: 16,
                size: None,
            },
            BufferUsages::VERTEX,
            &resolver,
        ),
        Err(crate::RhiError::InvalidCommand {
            reason: CommandValidationError::BufferSliceOutOfBounds {
                offset: 16,
                size: 0,
                buffer_size: 16,
            },
            ..
        })
    ));
}

#[test]
fn index_buffer_ranges_must_be_aligned_to_the_index_format() {
    let capabilities = capabilities();
    let (descriptor, mut resolver) = render_fixture(1, 1, None);
    let buffer = resolver.add_buffer(16, BufferUsages::INDEX);
    let set = |offset, size| RenderCommand::SetIndexBuffer {
        slice: BufferSlice {
            buffer,
            offset,
            size: Some(size),
        },
        format: IndexFormat::Uint16,
    };
    validate_render(descriptor.clone(), vec![set(0, 4)], &capabilities, &resolver).unwrap();
    for (offset, size) in [(1, 4), (0, 3)] {
        assert_invalid(
            validate_render(descriptor.clone(), vec![set(offset, size)], &capabilities, &resolver),
            CommandValidationError::IndexBufferUnaligned {
                format: IndexFormat::Uint16,
                offset,
                size,
                alignment: 2,
            },
        );
    }
}

#[test]
fn indirect_draw_buffers_require_alignment_usage_range_and_unmapped_state() {
    let capabilities = capabilities();
    let (descriptor, mut resolver) = render_fixture(1, 1, None);
    let pipeline = resolver.add_render_pipeline(render_pipeline(1, None), Vec::new());
    let valid = resolver.add_buffer(16, BufferUsages::INDIRECT);
    let short = resolver.add_buffer(15, BufferUsages::INDIRECT);
    let wrong_usage = resolver.add_buffer(16, BufferUsages::VERTEX);
    let mapped = resolver.add_mapped_buffer(16, BufferUsages::INDIRECT);
    let draw = |buffer, offset| {
        vec![
            RenderCommand::SetPipeline(pipeline),
            RenderCommand::DrawIndirect { buffer, offset },
        ]
    };

    validate_render(descriptor.clone(), draw(valid, 0), &capabilities, &resolver).unwrap();
    assert_invalid(
        validate_render(descriptor.clone(), draw(short, 0), &capabilities, &resolver),
        CommandValidationError::IndirectBufferRangeOutOfBounds {
            offset: 0,
            size: 16,
            buffer_size: 15,
        },
    );
    assert_usage(
        validate_render(descriptor.clone(), draw(wrong_usage, 0), &capabilities, &resolver),
        UsageMismatchError::MissingBufferUsage {
            operation: "buffer operation",
            required: BufferUsages::INDIRECT,
            actual: BufferUsages::VERTEX,
        },
    );
    assert_invalid(
        validate_render(descriptor.clone(), draw(mapped, 0), &capabilities, &resolver),
        CommandValidationError::BufferHasActiveReadback,
    );
    assert_invalid(
        validate_render(descriptor, draw(valid, 2), &capabilities, &resolver),
        CommandValidationError::UnalignedValue {
            name: "indirect offset",
            value: 2,
            alignment: 4,
        },
    );
}

#[test]
fn multi_draw_byte_arithmetic_bounds_data_and_count_buffers() {
    let capabilities = capabilities();
    let (descriptor, mut resolver) = render_fixture(1, 1, None);
    let pipeline = resolver.add_render_pipeline(render_pipeline(1, None), Vec::new());
    let ordinary = resolver.add_buffer(48, BufferUsages::INDIRECT);
    let ordinary_short = resolver.add_buffer(47, BufferUsages::INDIRECT);
    let counted = resolver.add_buffer(32, BufferUsages::INDIRECT);
    let counted_short = resolver.add_buffer(31, BufferUsages::INDIRECT);
    let count_buffer = resolver.add_buffer(4, BufferUsages::INDIRECT);
    let count_buffer_short = resolver.add_buffer(3, BufferUsages::INDIRECT);

    validate_render(
        descriptor.clone(),
        vec![
            RenderCommand::SetPipeline(pipeline),
            RenderCommand::MultiDrawIndirect {
                buffer: ordinary,
                offset: 0,
                count: 3,
            },
        ],
        &capabilities,
        &resolver,
    )
    .unwrap();
    assert!(
        validate_render(
            descriptor.clone(),
            vec![
                RenderCommand::SetPipeline(pipeline),
                RenderCommand::MultiDrawIndirect {
                    buffer: ordinary_short,
                    offset: 0,
                    count: 3,
                },
            ],
            &capabilities,
            &resolver,
        )
        .is_err()
    );
    validate_render(
        descriptor.clone(),
        vec![
            RenderCommand::SetPipeline(pipeline),
            RenderCommand::MultiDrawIndirectCount {
                buffer: counted,
                offset: 0,
                count_buffer,
                count_buffer_offset: 0,
                max_count: 2,
            },
        ],
        &capabilities,
        &resolver,
    )
    .unwrap();
    for command in [
        RenderCommand::MultiDrawIndirectCount {
            buffer: counted_short,
            offset: 0,
            count_buffer,
            count_buffer_offset: 0,
            max_count: 2,
        },
        RenderCommand::MultiDrawIndirectCount {
            buffer: counted,
            offset: 0,
            count_buffer: count_buffer_short,
            count_buffer_offset: 0,
            max_count: 2,
        },
    ] {
        assert!(
            validate_render(
                descriptor.clone(),
                vec![RenderCommand::SetPipeline(pipeline), command],
                &capabilities,
                &resolver,
            )
            .is_err()
        );
    }
}

#[test]
fn multi_draw_counts_reject_zero_and_accept_one() {
    let capabilities = capabilities();
    let (descriptor, mut resolver) = render_fixture(1, 1, None);
    let pipeline = resolver.add_render_pipeline(render_pipeline(1, None), Vec::new());
    let ordinary = resolver.add_buffer(16, BufferUsages::INDIRECT);
    let counted = resolver.add_buffer(16, BufferUsages::INDIRECT);
    let count_buffer = resolver.add_buffer(4, BufferUsages::INDIRECT);
    let ordinary_draw = |count| {
        vec![
            RenderCommand::SetPipeline(pipeline),
            RenderCommand::MultiDrawIndirect {
                buffer: ordinary,
                offset: 0,
                count,
            },
        ]
    };
    let counted_draw = |max_count| {
        vec![
            RenderCommand::SetPipeline(pipeline),
            RenderCommand::MultiDrawIndirectCount {
                buffer: counted,
                offset: 0,
                count_buffer,
                count_buffer_offset: 0,
                max_count,
            },
        ]
    };

    // Old wgpu rejected a zero ordinary multi-draw count, while old Metal accepted it.
    validate_render(descriptor.clone(), ordinary_draw(1), &capabilities, &resolver).unwrap();
    assert_invalid(
        validate_render(descriptor.clone(), ordinary_draw(0), &capabilities, &resolver),
        CommandValidationError::ZeroMultiDrawCount,
    );
    validate_render(descriptor.clone(), counted_draw(1), &capabilities, &resolver).unwrap();
    assert_invalid(
        validate_render(descriptor, counted_draw(0), &capabilities, &resolver),
        CommandValidationError::ZeroMultiDrawCount,
    );
}

#[test]
fn indirect_compute_dispatch_validates_the_complete_buffer_range() {
    let capabilities = capabilities();
    let mut resolver = TestResolver::new();
    let pipeline = resolver.add_compute_pipeline(compute_pipeline(), Vec::new());
    let valid = resolver.add_buffer(12, BufferUsages::INDIRECT);
    let short = resolver.add_buffer(11, BufferUsages::INDIRECT);
    let wrong_usage = resolver.add_buffer(12, BufferUsages::STORAGE);
    let mapped = resolver.add_mapped_buffer(12, BufferUsages::INDIRECT);
    let dispatch = |buffer, offset| {
        vec![
            ComputeCommand::SetPipeline(pipeline),
            ComputeCommand::DispatchWorkgroupsIndirect { buffer, offset },
        ]
    };

    validate_compute(dispatch(valid, 0), None, &capabilities, &resolver).unwrap();
    assert_invalid(
        validate_compute(dispatch(short, 0), None, &capabilities, &resolver),
        CommandValidationError::IndirectBufferRangeOutOfBounds {
            offset: 0,
            size: 12,
            buffer_size: 11,
        },
    );
    assert_usage(
        validate_compute(dispatch(wrong_usage, 0), None, &capabilities, &resolver),
        UsageMismatchError::MissingBufferUsage {
            operation: "buffer operation",
            required: BufferUsages::INDIRECT,
            actual: BufferUsages::STORAGE,
        },
    );
    assert_invalid(
        validate_compute(dispatch(mapped, 0), None, &capabilities, &resolver),
        CommandValidationError::BufferHasActiveReadback,
    );
    assert_invalid(
        validate_compute(dispatch(valid, 2), None, &capabilities, &resolver),
        CommandValidationError::UnalignedValue {
            name: "indirect offset",
            value: 2,
            alignment: 4,
        },
    );
}

#[test]
fn timestamps_require_feature_indices_type_bounds_and_distinct_queries() {
    let capabilities = capabilities();
    let (mut descriptor, mut resolver) = render_fixture(1, 1, None);
    let timestamps = resolver.add_query_set(QueryType::Timestamp, 2);
    let occlusion = resolver.add_query_set(QueryType::Occlusion, 2);
    let writes = |query_set, beginning_of_pass, end_of_pass| TimestampWrites {
        query_set,
        beginning_of_pass,
        end_of_pass,
    };

    let valid = writes(timestamps, Some(0), Some(1));
    descriptor.timestamp_writes = Some(valid);
    validate_render(descriptor.clone(), Vec::new(), &capabilities, &resolver).unwrap();
    validate_compute(Vec::new(), Some(valid), &capabilities, &resolver).unwrap();

    let mut no_feature = capabilities.clone();
    no_feature.features.remove(GraphicsFeatures::TIMESTAMP_QUERY);
    assert_invalid(
        validate_compute(Vec::new(), Some(valid), &no_feature, &resolver),
        CommandValidationError::MissingFeature {
            feature: "TIMESTAMP_QUERY",
        },
    );
    assert_invalid(
        validate_compute(
            Vec::new(),
            Some(writes(timestamps, None, None)),
            &capabilities,
            &resolver,
        ),
        CommandValidationError::EmptyTimestampWrites,
    );

    descriptor.timestamp_writes = Some(writes(occlusion, Some(0), None));
    assert_invalid(
        validate_render(descriptor, Vec::new(), &capabilities, &resolver),
        CommandValidationError::InvalidTimestampQuerySetType {
            actual: QueryType::Occlusion,
        },
    );
    for invalid in [writes(timestamps, Some(2), None), writes(timestamps, None, Some(2))] {
        assert_invalid(
            validate_compute(Vec::new(), Some(invalid), &capabilities, &resolver),
            CommandValidationError::TimestampQueryOutOfBounds { index: 2, count: 2 },
        );
    }
    assert_invalid(
        validate_compute(
            Vec::new(),
            Some(writes(timestamps, Some(0), Some(0))),
            &capabilities,
            &resolver,
        ),
        CommandValidationError::DuplicatePassTimestampQuery { index: 0 },
    );
}
