use crate::{
    BufferHandle, BufferSlice, BufferUsages, CommandPacket, ComputeCommand, IndexFormat,
    OrderedSubmission, RenderCommand, VertexAttribute, VertexBufferLayout, VertexFormat,
    VertexStepMode,
    access::{
        AccessPlan, BufferAccess, BufferRange, BufferUse, CommandPosition, CommandSite,
        collect_access_plan,
    },
};

use super::support::{
    FakeCatalog, compute, compute_pipeline, render, render_pass_descriptor, render_pipeline,
    submission,
};

fn position(operation: usize, command: usize) -> CommandPosition {
    CommandPosition {
        operation,
        site: CommandSite::Command(command),
    }
}

fn access(
    operation: usize,
    command: usize,
    buffer: BufferHandle,
    offset: u64,
    size: Option<u64>,
    usage: BufferUse,
) -> BufferAccess {
    BufferAccess {
        position: position(operation, command),
        buffer,
        range: BufferRange { offset, size },
        usage,
    }
}

fn draw() -> RenderCommand {
    RenderCommand::Draw {
        vertices: 0..3,
        instances: 0..1,
    }
}

fn render_plan(catalog: &FakeCatalog, commands: Vec<RenderCommand>) -> AccessPlan {
    collect_access_plan(
        &submission(vec![render(
            render_pass_descriptor(Vec::new(), None),
            commands,
        )]),
        catalog,
    )
    .unwrap()
}

#[test]
fn one_vertex_binding_is_reported_at_each_of_three_draws() {
    let mut catalog = FakeCatalog::new();
    let buffer = catalog.add_buffer(256, BufferUsages::VERTEX);
    let pipeline = catalog.add_render_pipeline(render_pipeline(
        Vec::new(),
        vec![VertexBufferLayout {
            array_stride: 8,
            step_mode: VertexStepMode::Vertex,
            attributes: vec![VertexAttribute {
                format: VertexFormat::Float32x2,
                offset: 0,
                shader_location: 0,
            }],
        }],
    ));

    let plan = render_plan(
        &catalog,
        vec![
            RenderCommand::SetPipeline(pipeline),
            RenderCommand::SetVertexBuffer {
                slot: 0,
                slice: BufferSlice {
                    buffer,
                    offset: 24,
                    size: Some(120),
                },
            },
            draw(),
            draw(),
            draw(),
        ],
    );

    assert_eq!(
        plan.buffers,
        vec![
            access(0, 2, buffer, 24, Some(120), BufferUse::VertexRead),
            access(0, 3, buffer, 24, Some(120), BufferUse::VertexRead),
            access(0, 4, buffer, 24, Some(120), BufferUse::VertexRead),
        ]
    );
}

#[test]
fn indexed_draw_reports_the_full_bound_index_slice() {
    let mut catalog = FakeCatalog::new();
    let buffer = catalog.add_buffer(128, BufferUsages::INDEX);
    let pipeline = catalog.add_render_pipeline(render_pipeline(Vec::new(), Vec::new()));

    let plan = render_plan(
        &catalog,
        vec![
            RenderCommand::SetPipeline(pipeline),
            RenderCommand::SetIndexBuffer {
                slice: BufferSlice {
                    buffer,
                    offset: 16,
                    size: Some(80),
                },
                format: IndexFormat::Uint32,
            },
            RenderCommand::DrawIndexed {
                indices: 2..5,
                base_vertex: 0,
                instances: 0..1,
            },
        ],
    );

    assert_eq!(
        plan.buffers,
        vec![access(0, 2, buffer, 16, Some(80), BufferUse::IndexRead)]
    );
}

#[test]
fn every_render_indirect_form_reports_its_exact_argument_ranges() {
    let mut catalog = FakeCatalog::new();
    let arguments = catalog.add_buffer(512, BufferUsages::INDIRECT);
    let counts = catalog.add_buffer(16, BufferUsages::INDIRECT);
    let pipeline = catalog.add_render_pipeline(render_pipeline(Vec::new(), Vec::new()));

    let plan = render_plan(
        &catalog,
        vec![
            RenderCommand::SetPipeline(pipeline),
            RenderCommand::DrawIndirect {
                buffer: arguments,
                offset: 4,
            },
            RenderCommand::DrawIndexedIndirect {
                buffer: arguments,
                offset: 32,
            },
            RenderCommand::MultiDrawIndirect {
                buffer: arguments,
                offset: 64,
                count: 3,
            },
            RenderCommand::MultiDrawIndexedIndirect {
                buffer: arguments,
                offset: 128,
                count: 2,
            },
            RenderCommand::MultiDrawIndirectCount {
                buffer: arguments,
                offset: 192,
                count_buffer: counts,
                count_buffer_offset: 0,
                max_count: 4,
            },
            RenderCommand::MultiDrawIndexedIndirectCount {
                buffer: arguments,
                offset: 288,
                count_buffer: counts,
                count_buffer_offset: 8,
                max_count: 5,
            },
        ],
    );

    assert_eq!(
        plan.buffers,
        vec![
            access(0, 1, arguments, 4, Some(16), BufferUse::IndirectRead),
            access(0, 2, arguments, 32, Some(20), BufferUse::IndirectRead),
            access(0, 3, arguments, 64, Some(48), BufferUse::IndirectRead),
            access(0, 4, arguments, 128, Some(40), BufferUse::IndirectRead),
            access(0, 5, arguments, 192, Some(64), BufferUse::IndirectRead),
            access(0, 5, counts, 0, Some(4), BufferUse::IndirectRead),
            access(0, 6, arguments, 288, Some(100), BufferUse::IndirectRead,),
            access(0, 6, counts, 8, Some(4), BufferUse::IndirectRead),
        ]
    );
}

#[test]
fn compute_indirect_range_keeps_the_global_operation_index_across_packets() {
    let mut catalog = FakeCatalog::new();
    let arguments = catalog.add_buffer(64, BufferUsages::INDIRECT);
    let pipeline = catalog.add_compute_pipeline(compute_pipeline(Vec::new()));
    let submission = OrderedSubmission {
        label: None,
        packets: vec![
            CommandPacket {
                label: None,
                operations: vec![compute(Vec::new())],
            },
            CommandPacket {
                label: None,
                operations: vec![compute(vec![
                    ComputeCommand::SetPipeline(pipeline),
                    ComputeCommand::DispatchWorkgroupsIndirect {
                        buffer: arguments,
                        offset: 20,
                    },
                ])],
            },
        ],
    };

    let plan = collect_access_plan(&submission, &catalog).unwrap();

    assert_eq!(
        plan.buffers,
        vec![access(
            1,
            1,
            arguments,
            20,
            Some(12),
            BufferUse::IndirectRead,
        )]
    );
}
