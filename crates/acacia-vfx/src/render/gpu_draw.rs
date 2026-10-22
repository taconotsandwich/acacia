// ---------------------------------------------------------------------------
// GPU particle draws
// ---------------------------------------------------------------------------

/// The `@group(3)` layout of the GPU particle draws (`draw_gpu.wgsl`): the
/// emitter's draw state, its particles, alive list and trail history, its
/// program and its curve texture.
///
/// `render_gpu` builds each pool's draw bind group against a layout from
/// this function, and the draw pipelines are built from that same layout: a
/// bind group binds only to pipelines built from the layout it was created
/// from, not to ones built from an equal copy.
pub(crate) fn gpu_emitter_bind_group_layout(
    gpu: &GpuDevice,
) -> Result<acacia_gpu::api::BindGroupLayout, GpuError> {
    use acacia_gpu::api::{
        BindGroupLayoutEntry, BindingType, BufferBindingType, ShaderStages, TextureSampleType,
        TextureViewDimension,
    };
    let entry = |binding, ty| BindGroupLayoutEntry {
        binding,
        visibility: ShaderStages::VERTEX,
        ty,
        count: None,
    };
    let buffer = |ty| BindingType::Buffer {
        ty,
        has_dynamic_offset: false,
        min_binding_size: None,
    };
    let storage = || buffer(BufferBindingType::Storage { read_only: true });
    gpu.create_bind_group_layout(&acacia_gpu::api::BindGroupLayoutDescriptor {
        label: Some("acacia.particles.gpu.draw_emitter_bgl"),
        entries: &[
            entry(0, buffer(BufferBindingType::Uniform)),
            entry(1, storage()),
            entry(2, storage()),
            entry(3, storage()),
            entry(4, buffer(BufferBindingType::Uniform)),
            entry(
                5,
                BindingType::Texture {
                    sample_type: TextureSampleType::Float { filterable: false },
                    view_dimension: TextureViewDimension::D2,
                    multisampled: false,
                },
            ),
        ],
    })
}

/// The GPU particle draw pipelines: each draw shape once per blend mode.
/// Built the first frame a GPU emitter draws.
pub(crate) struct GpuDrawPipelines {
    emitter_layout: acacia_gpu::api::BindGroupLayout,
    billboard: Vec<acacia_gpu::api::RenderPipeline>,
    #[cfg(feature = "particles3d")]
    mesh: Vec<acacia_gpu::api::RenderPipeline>,
    trail: Vec<acacia_gpu::api::RenderPipeline>,
}

impl GpuDrawPipelines {
    /// `emitter_layout` is the `@group(3)` layout every pool's draw bind
    /// group was created from.
    fn new(
        gpu: &GpuDevice,
        shaders: &ShaderLibrary,
        inputs: &ParticlePipelineInputs<'_>,
        emitter_layout: &acacia_gpu::api::BindGroupLayout,
    ) -> Result<Self, ShaderError> {
        let package = shaders
            .package(&VariantKey::new("vfx_draw_gpu", BTreeSet::new()))?
            .clone();
        let shader = gpu.create_shader_module(&acacia_gpu::api::ShaderModuleDescriptor {
            label: Some("acacia.particles.gpu.draw_shader"),
            package: &package,
        })?;
        let layout = gpu.create_pipeline_layout(&acacia_gpu::api::PipelineLayoutDescriptor {
            label: Some("acacia.particles.gpu.draw_layout"),
            bind_group_layouts: &[
                Some(inputs.view_bgl),
                Some(inputs.texture_bgl),
                Some(inputs.draw_bgl),
                Some(emitter_layout),
            ],
            immediate_size: 0,
        })?;
        let inputs = ParticlePipelineInputs {
            shader: &shader,
            ..*inputs
        };
        let quad = [quad_vertex_buffer_layout()];
        #[cfg(feature = "particles3d")]
        let mesh = [geometry_vertex_buffer_layout()];
        let build = |label, vertex_entry, buffers| {
            let stage = ParticleStage {
                label,
                vertex_entry,
                buffers,
            };
            BLEND_MODES
                .iter()
                .map(|blend| build_particle_pipeline(gpu, &inputs, &layout, &stage, *blend))
                .collect::<Result<Vec<_>, _>>()
        };
        Ok(Self {
            emitter_layout: emitter_layout.clone(),
            billboard: build("acacia.particles.gpu.billboard", "vs_billboard", &quad)?,
            #[cfg(feature = "particles3d")]
            mesh: build("acacia.particles.gpu.mesh", "vs_mesh", &mesh)?,
            trail: build("acacia.particles.gpu.trail", "vs_trail", &[])?,
        })
    }

    /// The pipeline drawing `shape` with `blend`.
    fn get(&self, shape: GpuDrawShape, blend: BlendMode) -> &acacia_gpu::api::RenderPipeline {
        let pipelines = match shape {
            GpuDrawShape::Billboard => &self.billboard,
            #[cfg(feature = "particles3d")]
            GpuDrawShape::Mesh(_) => &self.mesh,
            GpuDrawShape::Trail => &self.trail,
        };
        &pipelines[blend_slot(blend)]
    }
}

/// The GPU draw pipelines' build state.
#[derive(Default)]
enum GpuPipelinesState {
    /// Not needed yet.
    #[default]
    Unbuilt,
    Built(GpuDrawPipelines),
    /// The build failed (reported once); GPU emitters draw nothing.
    Failed(acacia_gpu::api::BindGroupLayout),
}

/// One GPU pool the pass draws this frame.
struct GpuDrawEntry {
    id: GpuEmitterId,
    shape: GpuDrawShape,
    blend: BlendMode,
    texture: Option<AssetId>,
    /// The dynamic offset of this frame's [`VfxDrawUniform`] slot.
    draw_offset: u32,
}

/// One GPU pool staged for this frame's draw order.
struct GpuStaged {
    id: GpuEmitterId,
    key: EmitterKey,
    shape: GpuDrawShape,
    blend: BlendMode,
    texture: Option<AssetId>,
    uniform: VfxDrawUniform,
    rank: DrawRank,
}

/// How one dimension's GPU pools join the draw order: the keys they draw
/// under and the camera they sort against.
struct GpuStageView {
    dimension: ParticleDimension,
    key: fn(Entity) -> EmitterKey,
    sub_key: fn(Entity, u32) -> EmitterKey,
    camera: Vec3,
    mask: u32,
}

/// Stage the GPU pools of `view`'s dimension that [`GpuDrawList`] published
/// this frame for the shared draw order.
fn stage_gpu_draws(world: &World, scratch: &mut VfxInstancePrepScratch, view: &GpuStageView) {
    let Some(list) = world.get_resource::<GpuDrawList>() else {
        return;
    };
    let camera = view.camera;
    for item in &list.items {
        if item.id.dimension != view.dimension
            || !emitter_on_camera_layers(world, item.id.entity, view.mask) {
            continue;
        }
        let key = match item.sub {
            None => (view.key)(item.id.entity),
            Some(index) => (view.sub_key)(item.id.entity, index),
        }
        .on_gpu();
        let render = &item.effect.render;
        scratch.gpu.push(GpuStaged {
            id: item.id,
            key,
            shape: item.shape,
            blend: render.blend,
            texture: (!render.texture.is_nil()).then(|| render.texture.id()),
            uniform: VfxDrawUniform::for_render(render),
            rank: DrawRank {
                sorting_order: item.sorting_order,
                depth: emitter_sort_depth(render.sort, item.position, camera),
            },
        });
        scratch.live.insert(key);
    }
}

impl VfxRenderResources {
    /// Build the GPU draw pipelines the first time a GPU pool draws, and
    /// again when `emitter_layout`, the `@group(3)` layout the pools' bind
    /// groups are created from, changes.
    fn ensure_gpu_pipelines(
        &mut self,
        gpu: &GpuDevice,
        shaders: &ShaderLibrary,
        emitter_layout: &acacia_gpu::api::BindGroupLayout,
    ) {
        let existing = match &self.gpu_pipelines {
            GpuPipelinesState::Unbuilt => None,
            GpuPipelinesState::Built(pipelines) => Some(&pipelines.emitter_layout),
            GpuPipelinesState::Failed(layout) => Some(layout),
        };
        if existing == Some(emitter_layout) {
            return;
        }
        let inputs = ParticlePipelineInputs {
            shader: &self.shader,
            view_bgl: &self.view_bgl,
            texture_bgl: &self.texture_bgl,
            draw_bgl: &self.draw_bgl,
            color_format: self.color_format,
            depth_format: self.depth_format,
            sample_count: self.sample_count,
        };
        self.gpu_pipelines = match GpuDrawPipelines::new(gpu, shaders, &inputs, emitter_layout) {
            Ok(pipelines) => GpuPipelinesState::Built(pipelines),
            Err(error) => {
                tracing::warn!(%error, "GPU particle draws are unavailable on this device");
                GpuPipelinesState::Failed(emitter_layout.clone())
            }
        };
    }

    /// Whether any GPU pool draws this frame.
    fn gpu_draw_count(&self) -> usize {
        self.gpu_draws.len()
    }

    /// Record this frame's GPU draws.
    fn set_gpu_draws(&mut self, staged: &[GpuStaged]) {
        self.gpu_draws.clear();
        for item in staged {
            self.gpu_draws.insert(
                item.key,
                GpuDrawEntry {
                    id: item.id,
                    shape: item.shape,
                    blend: item.blend,
                    texture: item.texture,
                    draw_offset: 0,
                },
            );
        }
    }
}

/// Draw one GPU pool with its indirect arguments: its instance count is the
/// pool's live particles, written by the compact kernel. Binds its own
/// pipeline, so the caller's bound-pipeline cache no longer holds after it.
fn draw_gpu_pool(
    pass: &mut acacia_gpu::api::RenderPass<'_>,
    resources: &VfxRenderResources,
    view: &acacia_gpu::api::BindGroup,
    state: &GpuParticleState,
    key: EmitterKey,
    entry: &GpuDrawEntry,
) {
    let GpuPipelinesState::Built(pipelines) = &resources.gpu_pipelines else {
        return;
    };
    let Some(binding) = state.draw_binding(entry.id, key.sub) else {
        return;
    };
    let Some(draw_bind_group) = resources.draw_bind_group() else {
        return;
    };
    pass.set_pipeline(pipelines.get(entry.shape, entry.blend));
    pass.set_bind_group(0, view, &[]);
    pass.set_bind_group(1, resources.texture_bind_group(entry.texture), &[]);
    pass.set_bind_group(2, draw_bind_group, &[entry.draw_offset]);
    pass.set_bind_group(3, binding.bind_group, &[]);
    match entry.shape {
        GpuDrawShape::Billboard => {
            pass.set_vertex_buffer(0, resources.quad_vertex_buffer.slice(..));
            pass.set_index_buffer(
                resources.quad_index_buffer.slice(..),
                acacia_gpu::api::IndexFormat::Uint16,
            );
        }
        GpuDrawShape::Trail => pass.set_index_buffer(
            state.trail_index_buffer().slice(..),
            acacia_gpu::api::IndexFormat::Uint16,
        ),
        #[cfg(feature = "particles3d")]
        GpuDrawShape::Mesh(mesh) => {
            let Some(geometry) = state.mesh_geometry(mesh) else {
                return;
            };
            pass.set_vertex_buffer(0, geometry.vertices.slice(..));
            pass.set_index_buffer(
                geometry.indices.slice(..),
                acacia_gpu::api::IndexFormat::Uint32,
            );
        }
    }
    pass.draw_indexed_indirect(binding.indirect, 0);
}
