use crate::{BindGroupLayoutHandle, BufferUsages, ComputeCommand, GraphicsFeatures, RenderCommand};

use super::{
    BoundBufferSizes, DynamicBinding, ResolvedBindGroup, ShaderBindingRequirement,
    command_test_support::{
        assert_invalid, capabilities, compute_pipeline, render_fixture, render_pipeline,
        validate_compute, validate_render,
    },
    test_support::TestResolver,
};

fn layout(index: u32) -> BindGroupLayoutHandle {
    BindGroupLayoutHandle::from_parts(index, 1).expect("generation is live")
}

fn group(
    layout: BindGroupLayoutHandle,
    dynamic_bindings: Vec<DynamicBinding>,
    buffer_sizes: Vec<BoundBufferSizes>,
) -> ResolvedBindGroup {
    ResolvedBindGroup {
        layout,
        buffers: Vec::new(),
        dynamic_bindings,
        buffer_sizes,
    }
}

fn draw() -> RenderCommand {
    RenderCommand::Draw {
        vertices: 0..3,
        instances: 0..1,
    }
}

#[test]
fn all_declared_bind_group_layouts_must_be_bound_exactly() {
    let capabilities = capabilities();
    let (descriptor, mut resolver) = render_fixture(1, 1, None);
    let first_layout = layout(1);
    let second_layout = layout(2);
    let other_layout = layout(3);
    let first = resolver.add_bind_group(group(first_layout, Vec::new(), Vec::new()));
    let second = resolver.add_bind_group(group(second_layout, Vec::new(), Vec::new()));
    let other = resolver.add_bind_group(group(other_layout, Vec::new(), Vec::new()));
    let mut pipeline = render_pipeline(1, None);
    pipeline.bind_group_layouts = vec![first_layout, second_layout];
    let pipeline = resolver.add_render_pipeline(pipeline, Vec::new());

    validate_render(
        descriptor.clone(),
        vec![
            RenderCommand::SetPipeline(pipeline),
            RenderCommand::SetBindGroup {
                index: 0,
                bind_group: first,
                dynamic_offsets: Vec::new(),
            },
            RenderCommand::SetBindGroup {
                index: 1,
                bind_group: second,
                dynamic_offsets: Vec::new(),
            },
            draw(),
        ],
        &capabilities,
        &resolver,
    )
    .unwrap();

    assert_invalid(
        validate_render(
            descriptor.clone(),
            vec![
                RenderCommand::SetPipeline(pipeline),
                RenderCommand::SetBindGroup {
                    index: 0,
                    bind_group: first,
                    dynamic_offsets: Vec::new(),
                },
                draw(),
            ],
            &capabilities,
            &resolver,
        ),
        "bind group 1 is not set",
    );
    assert_invalid(
        validate_render(
            descriptor,
            vec![
                RenderCommand::SetPipeline(pipeline),
                RenderCommand::SetBindGroup {
                    index: 0,
                    bind_group: first,
                    dynamic_offsets: Vec::new(),
                },
                RenderCommand::SetBindGroup {
                    index: 1,
                    bind_group: other,
                    dynamic_offsets: Vec::new(),
                },
                draw(),
            ],
            &capabilities,
            &resolver,
        ),
        "bind group 1 was created from a different layout",
    );
}

#[test]
fn shader_buffer_bindings_must_meet_minimum_sizes() {
    let capabilities = capabilities();
    let (descriptor, mut resolver) = render_fixture(1, 1, None);
    let expected_layout = layout(1);
    let requirement = ShaderBindingRequirement {
        group: 0,
        binding: 3,
        minimum_buffer_size: Some(64),
    };
    let mut pipeline = render_pipeline(1, None);
    pipeline.bind_group_layouts = vec![expected_layout];
    let pipeline = resolver.add_render_pipeline(pipeline, vec![requirement]);
    let sufficient = resolver.add_bind_group(group(
        expected_layout,
        Vec::new(),
        vec![BoundBufferSizes {
            binding: 3,
            sizes: vec![64, 128],
        }],
    ));
    let undersized = resolver.add_bind_group(group(
        expected_layout,
        Vec::new(),
        vec![BoundBufferSizes {
            binding: 3,
            sizes: vec![64, 63],
        }],
    ));
    let absent = resolver.add_bind_group(group(expected_layout, Vec::new(), Vec::new()));

    validate_render(
        descriptor.clone(),
        vec![
            RenderCommand::SetPipeline(pipeline),
            RenderCommand::SetBindGroup {
                index: 0,
                bind_group: sufficient,
                dynamic_offsets: Vec::new(),
            },
            draw(),
        ],
        &capabilities,
        &resolver,
    )
    .unwrap();
    assert_invalid(
        validate_render(
            descriptor.clone(),
            vec![
                RenderCommand::SetPipeline(pipeline),
                RenderCommand::SetBindGroup {
                    index: 0,
                    bind_group: undersized,
                    dynamic_offsets: Vec::new(),
                },
                draw(),
            ],
            &capabilities,
            &resolver,
        ),
        "buffer binding 0:3 is smaller than the shader requires",
    );
    assert_invalid(
        validate_render(
            descriptor,
            vec![
                RenderCommand::SetPipeline(pipeline),
                RenderCommand::SetBindGroup {
                    index: 0,
                    bind_group: absent,
                    dynamic_offsets: Vec::new(),
                },
                draw(),
            ],
            &capabilities,
            &resolver,
        ),
        "required shader buffer binding is absent",
    );
}

#[test]
fn dynamic_offsets_require_exact_count_alignment_and_bounds() {
    let capabilities = capabilities();
    let (descriptor, mut resolver) = render_fixture(1, 1, None);
    let bind_group = resolver.add_bind_group(group(
        layout(1),
        vec![DynamicBinding {
            binding: 5,
            base_offset: 16,
            binding_size: 32,
            buffer_size: 128,
            alignment: 16,
        }],
        Vec::new(),
    ));
    let set = |offsets| RenderCommand::SetBindGroup {
        index: 0,
        bind_group,
        dynamic_offsets: offsets,
    };

    validate_render(
        descriptor.clone(),
        vec![set(vec![64])],
        &capabilities,
        &resolver,
    )
    .unwrap();
    assert_invalid(
        validate_render(
            descriptor.clone(),
            vec![set(Vec::new())],
            &capabilities,
            &resolver,
        ),
        "bind group dynamic offset count is invalid",
    );
    for offset in [8, 96] {
        assert_invalid(
            validate_render(
                descriptor.clone(),
                vec![set(vec![offset])],
                &capabilities,
                &resolver,
            ),
            "dynamic offset for binding 5 is unaligned or out of bounds",
        );
    }
}

#[test]
fn bind_groups_reject_buffers_with_active_readbacks() {
    let capabilities = capabilities();
    let (descriptor, mut resolver) = render_fixture(1, 1, None);
    let buffer = resolver.add_mapped_buffer(64, BufferUsages::UNIFORM);
    let mut bind_group = group(layout(1), Vec::new(), Vec::new());
    bind_group.buffers.push(buffer);
    let bind_group = resolver.add_bind_group(bind_group);
    assert_invalid(
        validate_render(
            descriptor,
            vec![RenderCommand::SetBindGroup {
                index: 0,
                bind_group,
                dynamic_offsets: Vec::new(),
            }],
            &capabilities,
            &resolver,
        ),
        "submission references a buffer with an active readback",
    );
}

#[test]
fn bind_groups_may_retain_destroyed_buffer_handles() {
    let capabilities = capabilities();
    let (descriptor, mut resolver) = render_fixture(1, 1, None);
    let mut bind_group = group(layout(1), Vec::new(), Vec::new());
    bind_group
        .buffers
        .push(crate::BufferHandle::from_parts(99, 1).expect("generation is live"));
    let bind_group = resolver.add_bind_group(bind_group);
    validate_render(
        descriptor,
        vec![RenderCommand::SetBindGroup {
            index: 0,
            bind_group,
            dynamic_offsets: Vec::new(),
        }],
        &capabilities,
        &resolver,
    )
    .unwrap();
}

#[test]
fn immediate_data_requires_an_active_pipeline_and_both_bounds() {
    let capabilities = capabilities();
    let (descriptor, mut resolver) = render_fixture(1, 1, None);
    let mut pipeline = render_pipeline(1, None);
    pipeline.immediate_data_size = 16;
    let pipeline = resolver.add_render_pipeline(pipeline, Vec::new());
    let immediate = |offset, length| RenderCommand::SetImmediateData {
        offset,
        data: vec![0; length],
    };

    assert_invalid(
        validate_render(
            descriptor.clone(),
            vec![immediate(0, 4)],
            &capabilities,
            &resolver,
        ),
        "draw, dispatch, or immediate data command has no active pipeline",
    );
    validate_render(
        descriptor.clone(),
        vec![RenderCommand::SetPipeline(pipeline), immediate(4, 8)],
        &capabilities,
        &resolver,
    )
    .unwrap();
    for command in [immediate(0, 0), immediate(12, 8)] {
        assert_invalid(
            validate_render(
                descriptor.clone(),
                vec![RenderCommand::SetPipeline(pipeline), command],
                &capabilities,
                &resolver,
            ),
            "immediate data range is empty, unaligned, overflowing, or outside the pipeline layout",
        );
    }
    for command in [immediate(2, 4), immediate(0, 2), immediate(28, 8)] {
        assert_invalid(
            validate_render(
                descriptor.clone(),
                vec![RenderCommand::SetPipeline(pipeline), command],
                &capabilities,
                &resolver,
            ),
            "immediate data range is unaligned or exceeds the device limit",
        );
    }

    let mut no_feature = capabilities.clone();
    no_feature.features.remove(GraphicsFeatures::IMMEDIATE_DATA);
    assert_invalid(
        validate_render(
            descriptor,
            vec![RenderCommand::SetPipeline(pipeline), immediate(0, 4)],
            &no_feature,
            &resolver,
        ),
        "command requires IMMEDIATE_DATA",
    );
}

#[test]
fn both_compute_dispatch_forms_validate_bound_groups() {
    let capabilities = capabilities();
    let mut resolver = TestResolver::new();
    let expected_layout = layout(1);
    let mut pipeline = compute_pipeline();
    pipeline.bind_group_layouts = vec![expected_layout];
    let pipeline = resolver.add_compute_pipeline(pipeline, Vec::new());
    let bind_group = resolver.add_bind_group(group(expected_layout, Vec::new(), Vec::new()));
    let indirect = resolver.add_buffer(12, BufferUsages::INDIRECT);
    let set_group = ComputeCommand::SetBindGroup {
        index: 0,
        bind_group,
        dynamic_offsets: Vec::new(),
    };

    assert_invalid(
        validate_compute(
            vec![
                ComputeCommand::SetPipeline(pipeline),
                ComputeCommand::DispatchWorkgroups([1, 1, 1]),
            ],
            None,
            &capabilities,
            &resolver,
        ),
        "bind group 0 is not set",
    );
    assert_invalid(
        validate_compute(
            vec![
                ComputeCommand::SetPipeline(pipeline),
                ComputeCommand::DispatchWorkgroupsIndirect {
                    buffer: indirect,
                    offset: 0,
                },
            ],
            None,
            &capabilities,
            &resolver,
        ),
        "bind group 0 is not set",
    );

    for dispatch in [
        ComputeCommand::DispatchWorkgroups([1, 1, 1]),
        ComputeCommand::DispatchWorkgroupsIndirect {
            buffer: indirect,
            offset: 0,
        },
    ] {
        validate_compute(
            vec![
                ComputeCommand::SetPipeline(pipeline),
                set_group.clone(),
                dispatch,
            ],
            None,
            &capabilities,
            &resolver,
        )
        .unwrap();
    }
}

#[test]
fn compute_immediate_data_uses_the_active_pipeline_bound() {
    let capabilities = capabilities();
    let mut resolver = TestResolver::new();
    let mut pipeline = compute_pipeline();
    pipeline.immediate_data_size = 16;
    let pipeline = resolver.add_compute_pipeline(pipeline, Vec::new());
    validate_compute(
        vec![
            ComputeCommand::SetPipeline(pipeline),
            ComputeCommand::SetImmediateData {
                offset: 4,
                data: vec![0; 8],
            },
        ],
        None,
        &capabilities,
        &resolver,
    )
    .unwrap();
    assert_invalid(
        validate_compute(
            vec![
                ComputeCommand::SetPipeline(pipeline),
                ComputeCommand::SetImmediateData {
                    offset: 12,
                    data: vec![0; 8],
                },
            ],
            None,
            &capabilities,
            &resolver,
        ),
        "immediate data range is empty, unaligned, overflowing, or outside the pipeline layout",
    );
}
