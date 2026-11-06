use std::sync::Arc;

use crate::{
    BindGroupHandle, BindGroupLayoutDescriptor, BindGroupLayoutHandle, BufferDescriptor,
    BufferHandle, BufferUsages, ComputePipelineDescriptor, ComputePipelineHandle, Extent3d, Handle,
    MemoryIntent, ObjectKind, QuerySetDescriptor, QuerySetHandle, QueryType,
    RenderPipelineDescriptor, RenderPipelineHandle, RhiError, RhiResult, SamplerDescriptor,
    SamplerHandle, ShaderEntryPointId, ShaderHandle, TextureAspect, TextureDescriptor,
    TextureDimension, TextureFormat, TextureHandle, TextureUsages, TextureViewDescriptor,
    TextureViewDimension, TextureViewHandle, VertexState,
};

use super::{
    BoundBufferSizes, DynamicBinding, ResolvedBindGroup, ResolvedBindGroupLayout, ResolvedBuffer,
    ResolvedComputePipeline, ResolvedQuerySet, ResolvedRenderPipeline, ResolvedSampler,
    ResolvedTexture, ResolvedTextureView, ShaderBindingRequirement, TextureSubresourceRange,
    ValidationResolver,
};

const LIVE_INDEX: u32 = 3;
const LIVE_GENERATION: u32 = 7;

fn live<M>() -> Handle<M> {
    Handle::from_parts(LIVE_INDEX, LIVE_GENERATION).expect("generation is live")
}

fn render_descriptor() -> RenderPipelineDescriptor {
    RenderPipelineDescriptor {
        label: Some("render pipeline".into()),
        bind_group_layouts: Vec::new(),
        immediate_data_size: 12,
        vertex: VertexState {
            shader: ShaderHandle::PLACEHOLDER,
            entry_point: ShaderEntryPointId::new(1, 1).expect("entry point is nonzero"),
            buffers: Vec::new(),
            constants: Vec::new(),
        },
        primitive: Default::default(),
        depth_stencil: None,
        multisample: Default::default(),
        fragment: None,
        multiview_mask: Some(1),
    }
}

fn compute_descriptor() -> ComputePipelineDescriptor {
    ComputePipelineDescriptor {
        label: Some("compute pipeline".into()),
        bind_group_layouts: Vec::new(),
        immediate_data_size: 20,
        shader: ShaderHandle::PLACEHOLDER,
        entry_point: ShaderEntryPointId::new(2, 1).expect("entry point is nonzero"),
        constants: Vec::new(),
    }
}

struct FakeResolver {
    buffer: ResolvedBuffer,
    texture: ResolvedTexture,
    texture_view: ResolvedTextureView,
    sampler: ResolvedSampler,
    bind_group: ResolvedBindGroup,
    bind_group_layout: ResolvedBindGroupLayout,
    render_pipeline: ResolvedRenderPipeline,
    compute_pipeline: ResolvedComputePipeline,
    query_set: ResolvedQuerySet,
}

impl FakeResolver {
    fn new() -> Self {
        Self {
            buffer: ResolvedBuffer {
                descriptor: Arc::new(BufferDescriptor {
                    label: Some("buffer".into()),
                    size: 4_096,
                    usage: BufferUsages::STORAGE,
                    memory: MemoryIntent::GpuOnly,
                }),
                mapped: true,
            },
            texture: ResolvedTexture {
                descriptor: Arc::new(TextureDescriptor {
                    label: Some("texture".into()),
                    size: Extent3d {
                        width: 64,
                        height: 32,
                        depth_or_array_layers: 8,
                    },
                    mip_level_count: 6,
                    sample_count: 1,
                    dimension: TextureDimension::D2,
                    format: TextureFormat::Rgba8Unorm,
                    usage: TextureUsages::TEXTURE_BINDING,
                    memory: MemoryIntent::GpuOnly,
                    view_formats: vec![TextureFormat::Rgba8UnormSrgb],
                }),
            },
            texture_view: ResolvedTextureView {
                texture: live(),
                descriptor: Arc::new(TextureViewDescriptor {
                    label: Some("texture view".into()),
                    format: Some(TextureFormat::Rgba8UnormSrgb),
                    dimension: Some(TextureViewDimension::D2Array),
                    aspect: TextureAspect::All,
                    base_mip_level: 2,
                    mip_level_count: Some(3),
                    base_array_layer: 1,
                    array_layer_count: Some(4),
                }),
                format: TextureFormat::Rgba8UnormSrgb,
                dimension: TextureViewDimension::D2Array,
                aspect: TextureAspect::All,
                range: TextureSubresourceRange {
                    base_mip_level: 2,
                    mip_level_count: 3,
                    base_array_layer: 1,
                    array_layer_count: 4,
                },
                extent: Extent3d {
                    width: 16,
                    height: 8,
                    depth_or_array_layers: 4,
                },
            },
            sampler: ResolvedSampler {
                descriptor: Arc::new(SamplerDescriptor {
                    label: Some("sampler".into()),
                    max_anisotropy: 4,
                    ..Default::default()
                }),
            },
            bind_group: ResolvedBindGroup {
                layout: live(),
                buffers: vec![live(), live()],
                dynamic_bindings: vec![DynamicBinding {
                    binding: 5,
                    base_offset: 32,
                    binding_size: 96,
                    buffer_size: 512,
                    alignment: 256,
                }],
                buffer_sizes: vec![BoundBufferSizes {
                    binding: 9,
                    sizes: vec![128, 256],
                }],
            },
            bind_group_layout: ResolvedBindGroupLayout {
                descriptor: Arc::new(BindGroupLayoutDescriptor {
                    label: Some("bind group layout".into()),
                    entries: Vec::new(),
                }),
            },
            render_pipeline: ResolvedRenderPipeline {
                descriptor: Arc::new(render_descriptor()),
                binding_requirements: vec![ShaderBindingRequirement {
                    group: 1,
                    binding: 2,
                    minimum_buffer_size: Some(144),
                }]
                .into(),
            },
            compute_pipeline: ResolvedComputePipeline {
                descriptor: Arc::new(compute_descriptor()),
                binding_requirements: vec![ShaderBindingRequirement {
                    group: 3,
                    binding: 4,
                    minimum_buffer_size: None,
                }]
                .into(),
            },
            query_set: ResolvedQuerySet {
                descriptor: Arc::new(QuerySetDescriptor {
                    label: Some("query set".into()),
                    ty: QueryType::Timestamp,
                    count: 24,
                }),
            },
        }
    }

    fn project<M, T: Clone>(
        &self,
        handle: Handle<M>,
        kind: ObjectKind,
        record: &T,
    ) -> RhiResult<T> {
        if handle.index() == LIVE_INDEX && handle.generation() == LIVE_GENERATION {
            Ok(record.clone())
        } else {
            Err(RhiError::InvalidHandle {
                kind,
                bits: handle.to_bits(),
            })
        }
    }
}

impl ValidationResolver for FakeResolver {
    fn resolve_buffer(&self, h: BufferHandle) -> RhiResult<ResolvedBuffer> {
        self.project(h, ObjectKind::Buffer, &self.buffer)
    }

    fn resolve_texture(&self, h: TextureHandle) -> RhiResult<ResolvedTexture> {
        self.project(h, ObjectKind::Texture, &self.texture)
    }

    fn resolve_texture_view(&self, h: TextureViewHandle) -> RhiResult<ResolvedTextureView> {
        self.project(h, ObjectKind::TextureView, &self.texture_view)
    }

    fn resolve_sampler(&self, h: SamplerHandle) -> RhiResult<ResolvedSampler> {
        self.project(h, ObjectKind::Sampler, &self.sampler)
    }

    fn resolve_bind_group(&self, h: BindGroupHandle) -> RhiResult<ResolvedBindGroup> {
        self.project(h, ObjectKind::BindGroup, &self.bind_group)
    }

    fn resolve_bind_group_layout(
        &self,
        h: BindGroupLayoutHandle,
    ) -> RhiResult<ResolvedBindGroupLayout> {
        self.project(h, ObjectKind::BindGroupLayout, &self.bind_group_layout)
    }

    fn resolve_render_pipeline(
        &self,
        h: RenderPipelineHandle,
    ) -> RhiResult<ResolvedRenderPipeline> {
        self.project(h, ObjectKind::RenderPipeline, &self.render_pipeline)
    }

    fn resolve_compute_pipeline(
        &self,
        h: ComputePipelineHandle,
    ) -> RhiResult<ResolvedComputePipeline> {
        self.project(h, ObjectKind::ComputePipeline, &self.compute_pipeline)
    }

    fn resolve_query_set(&self, h: QuerySetHandle) -> RhiResult<ResolvedQuerySet> {
        self.project(h, ObjectKind::QuerySet, &self.query_set)
    }
}

#[test]
fn fake_resolver_projects_every_normalized_record() {
    let resolver = FakeResolver::new();
    let object_safe: &dyn ValidationResolver = &resolver;

    let buffer = object_safe.resolve_buffer(live()).unwrap();
    assert!(Arc::ptr_eq(&buffer.descriptor, &resolver.buffer.descriptor));
    assert_eq!(buffer.descriptor.label.as_deref(), Some("buffer"));
    assert_eq!(buffer.descriptor.size, 4_096);
    assert!(buffer.mapped);

    let texture = object_safe.resolve_texture(live()).unwrap();
    assert!(Arc::ptr_eq(
        &texture.descriptor,
        &resolver.texture.descriptor
    ));
    assert_eq!(texture.descriptor.label.as_deref(), Some("texture"));
    assert_eq!(texture.descriptor.size.width, 64);

    let view = object_safe.resolve_texture_view(live()).unwrap();
    assert_eq!(view.texture, live());
    assert!(Arc::ptr_eq(
        &view.descriptor,
        &resolver.texture_view.descriptor
    ));
    assert_eq!(view.descriptor.label.as_deref(), Some("texture view"));
    assert_eq!(view.format, TextureFormat::Rgba8UnormSrgb);
    assert_eq!(view.dimension, TextureViewDimension::D2Array);
    assert_eq!(view.aspect, TextureAspect::All);
    assert_eq!(
        view.range,
        TextureSubresourceRange {
            base_mip_level: 2,
            mip_level_count: 3,
            base_array_layer: 1,
            array_layer_count: 4,
        }
    );
    assert_eq!(
        view.extent,
        Extent3d {
            width: 16,
            height: 8,
            depth_or_array_layers: 4,
        }
    );

    let sampler = object_safe.resolve_sampler(live()).unwrap();
    assert!(Arc::ptr_eq(
        &sampler.descriptor,
        &resolver.sampler.descriptor
    ));
    assert_eq!(sampler.descriptor.label.as_deref(), Some("sampler"));
    assert_eq!(sampler.descriptor.max_anisotropy, 4);

    let layout = object_safe.resolve_bind_group_layout(live()).unwrap();
    assert!(Arc::ptr_eq(
        &layout.descriptor,
        &resolver.bind_group_layout.descriptor
    ));
    assert_eq!(
        layout.descriptor.label.as_deref(),
        Some("bind group layout")
    );

    let bind_group = object_safe.resolve_bind_group(live()).unwrap();
    assert_eq!(bind_group.layout, live());
    assert_eq!(bind_group.buffers, vec![live(), live()]);
    assert_eq!(
        bind_group.dynamic_bindings,
        vec![DynamicBinding {
            binding: 5,
            base_offset: 32,
            binding_size: 96,
            buffer_size: 512,
            alignment: 256,
        }]
    );
    assert_eq!(
        bind_group.buffer_sizes,
        vec![BoundBufferSizes {
            binding: 9,
            sizes: vec![128, 256],
        }]
    );

    let render = object_safe.resolve_render_pipeline(live()).unwrap();
    assert!(Arc::ptr_eq(
        &render.descriptor,
        &resolver.render_pipeline.descriptor
    ));
    assert_eq!(render.descriptor.label.as_deref(), Some("render pipeline"));
    assert_eq!(render.descriptor.immediate_data_size, 12);
    assert_eq!(
        render.binding_requirements.as_ref(),
        &[ShaderBindingRequirement {
            group: 1,
            binding: 2,
            minimum_buffer_size: Some(144),
        }]
    );

    let compute = object_safe.resolve_compute_pipeline(live()).unwrap();
    assert!(Arc::ptr_eq(
        &compute.descriptor,
        &resolver.compute_pipeline.descriptor
    ));
    assert_eq!(
        compute.descriptor.label.as_deref(),
        Some("compute pipeline")
    );
    assert_eq!(compute.descriptor.immediate_data_size, 20);
    assert_eq!(
        compute.binding_requirements.as_ref(),
        &[ShaderBindingRequirement {
            group: 3,
            binding: 4,
            minimum_buffer_size: None,
        }]
    );

    let query_set = object_safe.resolve_query_set(live()).unwrap();
    assert!(Arc::ptr_eq(
        &query_set.descriptor,
        &resolver.query_set.descriptor
    ));
    assert_eq!(query_set.descriptor.label.as_deref(), Some("query set"));
    assert_eq!(query_set.descriptor.ty, QueryType::Timestamp);
    assert_eq!(query_set.descriptor.count, 24);
}

fn assert_invalid(error: RhiError, expected_kind: ObjectKind, expected_bits: u64) {
    match error {
        RhiError::InvalidHandle { kind, bits } => {
            assert_eq!(kind, expected_kind);
            assert_eq!(bits, expected_bits);
        }
        other => panic!("expected InvalidHandle, got {other:?}"),
    }
}

macro_rules! assert_invalid_resolutions {
    ($resolver:expr_2021, $method:ident, $kind:expr_2021, $handle:ty) => {{
        let stale = <$handle>::from_parts(LIVE_INDEX, LIVE_GENERATION + 1).unwrap();
        assert_invalid(
            ($resolver).$method(stale).unwrap_err(),
            $kind,
            stale.to_bits(),
        );

        let out_of_range = <$handle>::from_parts(LIVE_INDEX + 1, LIVE_GENERATION).unwrap();
        assert_invalid(
            ($resolver).$method(out_of_range).unwrap_err(),
            $kind,
            out_of_range.to_bits(),
        );
    }};
}

#[test]
fn fake_resolver_preserves_invalid_handle_kind_and_bits() {
    let resolver = FakeResolver::new();

    assert_invalid_resolutions!(resolver, resolve_buffer, ObjectKind::Buffer, BufferHandle);
    assert_invalid_resolutions!(
        resolver,
        resolve_texture,
        ObjectKind::Texture,
        TextureHandle
    );
    assert_invalid_resolutions!(
        resolver,
        resolve_texture_view,
        ObjectKind::TextureView,
        TextureViewHandle
    );
    assert_invalid_resolutions!(
        resolver,
        resolve_sampler,
        ObjectKind::Sampler,
        SamplerHandle
    );
    assert_invalid_resolutions!(
        resolver,
        resolve_bind_group,
        ObjectKind::BindGroup,
        BindGroupHandle
    );
    assert_invalid_resolutions!(
        resolver,
        resolve_bind_group_layout,
        ObjectKind::BindGroupLayout,
        BindGroupLayoutHandle
    );
    assert_invalid_resolutions!(
        resolver,
        resolve_render_pipeline,
        ObjectKind::RenderPipeline,
        RenderPipelineHandle
    );
    assert_invalid_resolutions!(
        resolver,
        resolve_compute_pipeline,
        ObjectKind::ComputePipeline,
        ComputePipelineHandle
    );
    assert_invalid_resolutions!(
        resolver,
        resolve_query_set,
        ObjectKind::QuerySet,
        QuerySetHandle
    );
}
