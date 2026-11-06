use crate::{
    BindGroupEntry, BindGroupLayoutEntry, BindingResource, BindingType, BufferBinding,
    BufferBindingType, BufferHandle, BufferUsages, ComputeCommand, Extent3d, RenderCommand,
    SamplerBindingType, SamplerHandle, StorageTextureAccess, TextureAspect, TextureDimension,
    TextureFormat, TextureHandle, TextureViewDimension, TextureViewHandle,
    access::{
        AccessPlan, BufferAccess, BufferRange, BufferUse, CommandPosition, CommandSite,
        TextureAccess, TextureSubresourceRange, TextureUse, collect_access_plan,
    },
    validation::DynamicBinding,
};

use super::support::{
    FakeCatalog, compute, compute_pipeline, layout_entry, render, render_pass_descriptor,
    render_pipeline, submission, texture_descriptor, texture_view,
};

fn buffer_declaration(
    binding: u32,
    ty: BufferBindingType,
    has_dynamic_offset: bool,
    count: Option<u32>,
) -> BindGroupLayoutEntry {
    layout_entry(
        binding,
        BindingType::Buffer {
            ty,
            has_dynamic_offset,
            min_binding_size: None,
        },
        count,
    )
}

fn storage_texture_declaration(binding: u32, access: StorageTextureAccess) -> BindGroupLayoutEntry {
    layout_entry(
        binding,
        BindingType::StorageTexture {
            access,
            format: TextureFormat::Rgba8Unorm,
            view_dimension: TextureViewDimension::D2,
        },
        None,
    )
}

fn buffer_entry(
    binding: u32,
    buffer: BufferHandle,
    offset: u64,
    size: Option<u64>,
) -> BindGroupEntry {
    BindGroupEntry {
        binding,
        resource: BindingResource::Buffer(BufferBinding {
            buffer,
            offset,
            size,
        }),
    }
}

fn texture_entry(binding: u32, view: TextureViewHandle) -> BindGroupEntry {
    BindGroupEntry {
        binding,
        resource: BindingResource::TextureView(view),
    }
}

fn position(command: usize) -> CommandPosition {
    CommandPosition {
        operation: 0,
        site: CommandSite::Command(command),
    }
}

fn buffer_access(
    command: usize,
    buffer: BufferHandle,
    offset: u64,
    size: Option<u64>,
    usage: BufferUse,
) -> BufferAccess {
    BufferAccess {
        position: position(command),
        buffer,
        range: BufferRange { offset, size },
        usage,
    }
}

fn texture_access(
    command: usize,
    texture: TextureHandle,
    range: TextureSubresourceRange,
    usage: TextureUse,
) -> TextureAccess {
    TextureAccess {
        position: position(command),
        texture,
        range,
        aspect: TextureAspect::All,
        usage,
    }
}

fn draw() -> RenderCommand {
    RenderCommand::Draw {
        vertices: 0..3,
        instances: 0..1,
    }
}

fn compute_plan(catalog: &FakeCatalog, commands: Vec<ComputeCommand>) -> AccessPlan {
    collect_access_plan(&submission(vec![compute(commands)]), catalog).unwrap()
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
fn buffer_array_elements_expand_at_the_dispatch() {
    let mut catalog = FakeCatalog::new();
    let first = catalog.add_buffer(256, BufferUsages::UNIFORM);
    let second = catalog.add_buffer(256, BufferUsages::UNIFORM);
    let layout = catalog.add_bind_group_layout(vec![buffer_declaration(
        4,
        BufferBindingType::Uniform,
        false,
        Some(2),
    )]);
    let group = catalog.add_bind_group(
        layout,
        vec![BindGroupEntry {
            binding: 4,
            resource: BindingResource::BufferArray(vec![
                BufferBinding {
                    buffer: first,
                    offset: 8,
                    size: Some(24),
                },
                BufferBinding {
                    buffer: second,
                    offset: 64,
                    size: None,
                },
            ]),
        }],
        Vec::new(),
    );
    let pipeline = catalog.add_compute_pipeline(compute_pipeline(vec![layout]));

    let plan = compute_plan(
        &catalog,
        vec![
            ComputeCommand::SetPipeline(pipeline),
            ComputeCommand::SetBindGroup {
                index: 0,
                bind_group: group,
                dynamic_offsets: Vec::new(),
            },
            ComputeCommand::DispatchWorkgroups([1, 1, 1]),
        ],
    );

    assert_eq!(
        plan.buffers,
        vec![
            buffer_access(2, first, 8, Some(24), BufferUse::UniformRead),
            buffer_access(2, second, 64, None, BufferUse::UniformRead),
        ]
    );
    assert!(plan.textures.is_empty());
}

#[test]
fn dynamic_offsets_shift_the_bound_range_at_the_dispatch() {
    let mut catalog = FakeCatalog::new();
    let buffer = catalog.add_buffer(1_024, BufferUsages::UNIFORM);
    let layout = catalog.add_bind_group_layout(vec![buffer_declaration(
        7,
        BufferBindingType::Uniform,
        true,
        None,
    )]);
    let group = catalog.add_bind_group(
        layout,
        vec![buffer_entry(7, buffer, 32, Some(96))],
        vec![DynamicBinding {
            binding: 7,
            base_offset: 32,
            binding_size: 96,
            buffer_size: 1_024,
            alignment: 256,
        }],
    );
    let pipeline = catalog.add_compute_pipeline(compute_pipeline(vec![layout]));

    let plan = compute_plan(
        &catalog,
        vec![
            ComputeCommand::SetPipeline(pipeline),
            ComputeCommand::SetBindGroup {
                index: 0,
                bind_group: group,
                dynamic_offsets: vec![256],
            },
            ComputeCommand::DispatchWorkgroups([1, 1, 1]),
        ],
    );

    assert_eq!(
        plan.buffers,
        vec![buffer_access(
            2,
            buffer,
            288,
            Some(96),
            BufferUse::UniformRead,
        )]
    );
}

#[test]
fn rebinding_a_group_changes_the_resource_used_by_the_next_draw() {
    let mut catalog = FakeCatalog::new();
    let first = catalog.add_buffer(128, BufferUsages::UNIFORM);
    let second = catalog.add_buffer(128, BufferUsages::UNIFORM);
    let layout = catalog.add_bind_group_layout(vec![buffer_declaration(
        0,
        BufferBindingType::Uniform,
        false,
        None,
    )]);
    let first_group = catalog.add_bind_group(
        layout,
        vec![buffer_entry(0, first, 0, Some(64))],
        Vec::new(),
    );
    let second_group = catalog.add_bind_group(
        layout,
        vec![buffer_entry(0, second, 16, Some(48))],
        Vec::new(),
    );
    let pipeline = catalog.add_render_pipeline(render_pipeline(vec![layout], Vec::new()));

    let plan = render_plan(
        &catalog,
        vec![
            RenderCommand::SetPipeline(pipeline),
            RenderCommand::SetBindGroup {
                index: 0,
                bind_group: first_group,
                dynamic_offsets: Vec::new(),
            },
            draw(),
            RenderCommand::SetBindGroup {
                index: 0,
                bind_group: second_group,
                dynamic_offsets: Vec::new(),
            },
            draw(),
        ],
    );

    assert_eq!(
        plan.buffers,
        vec![
            buffer_access(2, first, 0, Some(64), BufferUse::UniformRead),
            buffer_access(4, second, 16, Some(48), BufferUse::UniformRead),
        ]
    );
}

#[test]
fn pipeline_rebinding_exposes_a_write_then_read_storage_hazard() {
    let mut catalog = FakeCatalog::new();
    let buffer = catalog.add_buffer(256, BufferUsages::STORAGE);
    let write_layout = catalog.add_bind_group_layout(vec![buffer_declaration(
        0,
        BufferBindingType::Storage { read_only: false },
        false,
        None,
    )]);
    let read_layout = catalog.add_bind_group_layout(vec![buffer_declaration(
        0,
        BufferBindingType::Storage { read_only: true },
        false,
        None,
    )]);
    let write_group = catalog.add_bind_group(
        write_layout,
        vec![buffer_entry(0, buffer, 0, Some(128))],
        Vec::new(),
    );
    let read_group = catalog.add_bind_group(
        read_layout,
        vec![buffer_entry(0, buffer, 0, Some(128))],
        Vec::new(),
    );
    let write_pipeline = catalog.add_compute_pipeline(compute_pipeline(vec![write_layout]));
    let read_pipeline = catalog.add_compute_pipeline(compute_pipeline(vec![read_layout]));

    let plan = compute_plan(
        &catalog,
        vec![
            ComputeCommand::SetPipeline(write_pipeline),
            ComputeCommand::SetBindGroup {
                index: 0,
                bind_group: write_group,
                dynamic_offsets: Vec::new(),
            },
            ComputeCommand::DispatchWorkgroups([1, 1, 1]),
            ComputeCommand::SetPipeline(read_pipeline),
            ComputeCommand::SetBindGroup {
                index: 0,
                bind_group: read_group,
                dynamic_offsets: Vec::new(),
            },
            ComputeCommand::DispatchWorkgroups([1, 1, 1]),
        ],
    );

    assert_eq!(
        plan.buffers,
        vec![
            buffer_access(2, buffer, 0, Some(128), BufferUse::StorageReadWrite),
            buffer_access(5, buffer, 0, Some(128), BufferUse::StorageRead),
        ]
    );
}

#[test]
fn groups_beyond_the_pipeline_layout_contribute_no_accesses() {
    let mut catalog = FakeCatalog::new();
    let buffer = catalog.add_buffer(64, BufferUsages::UNIFORM);
    let unused_layout = catalog.add_bind_group_layout(vec![buffer_declaration(
        0,
        BufferBindingType::Uniform,
        false,
        None,
    )]);
    let unused_group = catalog.add_bind_group(
        unused_layout,
        vec![buffer_entry(0, buffer, 0, Some(64))],
        Vec::new(),
    );
    let pipeline = catalog.add_compute_pipeline(compute_pipeline(Vec::new()));

    let plan = compute_plan(
        &catalog,
        vec![
            ComputeCommand::SetPipeline(pipeline),
            ComputeCommand::SetBindGroup {
                index: 3,
                bind_group: unused_group,
                dynamic_offsets: Vec::new(),
            },
            ComputeCommand::DispatchWorkgroups([1, 1, 1]),
        ],
    );

    assert!(plan.buffers.is_empty());
    assert!(plan.textures.is_empty());
}

#[test]
fn storage_texture_modes_are_conservative_and_samplers_add_no_access() {
    let mut catalog = FakeCatalog::new();
    let range = TextureSubresourceRange {
        base_mip_level: 0,
        mip_level_count: 1,
        base_array_layer: 0,
        array_layer_count: 1,
    };
    let texture = catalog.add_texture(texture_descriptor(
        TextureFormat::Rgba8Unorm,
        TextureDimension::D2,
        Extent3d {
            width: 4,
            height: 4,
            depth_or_array_layers: 1,
        },
    ));
    let view = catalog.add_texture_view(texture_view(
        texture,
        TextureFormat::Rgba8Unorm,
        TextureViewDimension::D2,
        TextureAspect::All,
        range,
    ));
    let sampler = SamplerHandle::from_parts(0, 1).expect("generation is live");
    let layout = catalog.add_bind_group_layout(vec![
        layout_entry(0, BindingType::Sampler(SamplerBindingType::Filtering), None),
        storage_texture_declaration(1, StorageTextureAccess::WriteOnly),
        storage_texture_declaration(2, StorageTextureAccess::ReadWrite),
        storage_texture_declaration(3, StorageTextureAccess::Atomic),
        storage_texture_declaration(4, StorageTextureAccess::ReadOnly),
    ]);
    let group = catalog.add_bind_group(
        layout,
        vec![
            BindGroupEntry {
                binding: 0,
                resource: BindingResource::Sampler(sampler),
            },
            texture_entry(1, view),
            texture_entry(2, view),
            texture_entry(3, view),
            texture_entry(4, view),
        ],
        Vec::new(),
    );
    let pipeline = catalog.add_compute_pipeline(compute_pipeline(vec![layout]));

    let plan = compute_plan(
        &catalog,
        vec![
            ComputeCommand::SetPipeline(pipeline),
            ComputeCommand::SetBindGroup {
                index: 0,
                bind_group: group,
                dynamic_offsets: Vec::new(),
            },
            ComputeCommand::DispatchWorkgroups([1, 1, 1]),
        ],
    );

    assert!(plan.buffers.is_empty());
    assert_eq!(
        plan.textures,
        vec![
            texture_access(2, texture, range, TextureUse::StorageReadWrite),
            texture_access(2, texture, range, TextureUse::StorageReadWrite),
            texture_access(2, texture, range, TextureUse::StorageReadWrite),
            texture_access(2, texture, range, TextureUse::StorageRead),
        ]
    );
}
