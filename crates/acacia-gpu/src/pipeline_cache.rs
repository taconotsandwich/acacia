use std::collections::HashMap;
use std::hash::{Hash, Hasher};

use acacia_ecs::Resource;

use crate::api::{
    ColorTargetState, ComputePipeline, ComputePipelineDescriptor as DeviceComputeDescriptor,
    FragmentState as DeviceFragmentState, PipelineCompilationOptions, PipelineLayoutDescriptor,
    RenderPipeline, RenderPipelineDescriptor as DeviceRenderDescriptor, VertexBufferLayout,
    VertexState as DeviceVertexState,
};
use crate::bind_group_store::BindGroupStore;
use crate::device::GpuDevice;
use crate::error::GpuError;
use crate::handle::{
    BindGroupLayoutHandle, ComputePipelineHandle, RenderPipelineHandle, ShaderModuleHandle,
};
use crate::shader_module_store::ShaderModuleStore;
use crate::slot_map::SlotMap;
use crate::{DepthStencilState, MultisampleState, PrimitiveState};

pub struct VertexState<'a> {
    pub shader: ShaderModuleHandle,
    pub entry_point: &'a str,
    pub buffers: &'a [VertexBufferLayout<'a>],
}

pub struct FragmentState<'a> {
    pub shader: ShaderModuleHandle,
    pub entry_point: &'a str,
    pub targets: &'a [Option<ColorTargetState>],
}

pub struct RenderPipelineDescriptor<'a> {
    pub label: &'a str,
    pub layout: &'a [BindGroupLayoutHandle],
    pub vertex: VertexState<'a>,
    pub fragment: Option<FragmentState<'a>>,
    pub primitive: PrimitiveState,
    pub depth_stencil: Option<DepthStencilState>,
    pub multisample: MultisampleState,
}

pub struct ComputePipelineDescriptor<'a> {
    pub label: &'a str,
    pub layout: &'a [BindGroupLayoutHandle],
    pub shader: ShaderModuleHandle,
    pub entry_point: &'a str,
}

pub struct RenderPipelineEntry {
    pub(crate) pipeline: RenderPipeline,
    pub(crate) shader_handles: Vec<ShaderModuleHandle>,
    pub(crate) layout_handles: Vec<BindGroupLayoutHandle>,
}

pub struct ComputePipelineEntry {
    pub(crate) pipeline: ComputePipeline,
    pub(crate) shader_handle: ShaderModuleHandle,
    pub(crate) layout_handles: Vec<BindGroupLayoutHandle>,
}

pub struct PipelineCache {
    render: SlotMap<RenderPipelineEntry>,
    compute: SlotMap<ComputePipelineEntry>,
    render_index: HashMap<u64, RenderPipelineHandle>,
    compute_index: HashMap<u64, ComputePipelineHandle>,
}

impl Resource for PipelineCache {}

impl PipelineCache {
    pub fn new() -> Self {
        Self {
            render: SlotMap::new("render_pipeline"),
            compute: SlotMap::new("compute_pipeline"),
            render_index: HashMap::new(),
            compute_index: HashMap::new(),
        }
    }

    pub fn get_or_create_render(
        &mut self,
        gpu: &GpuDevice,
        shaders: &ShaderModuleStore,
        bind_groups: &BindGroupStore,
        desc: &RenderPipelineDescriptor<'_>,
    ) -> Result<RenderPipelineHandle, GpuError> {
        let hash = hash_render_desc(desc);
        if let Some(&handle) = self.render_index.get(&hash) {
            if self.render.get(handle).is_ok() {
                return Ok(handle);
            }
        }
        let vertex_module = shaders.get(desc.vertex.shader)?;
        let bind_group_layouts = desc
            .layout
            .iter()
            .map(|handle| bind_groups.get_layout(*handle).map(Some))
            .collect::<Result<Vec<_>, _>>()?;
        let layout = gpu.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some(desc.label),
            bind_group_layouts: &bind_group_layouts,
            immediate_size: 0,
        })?;
        let fragment = desc
            .fragment
            .as_ref()
            .map(|fragment| {
                Ok::<_, GpuError>(DeviceFragmentState {
                    module: shaders.get(fragment.shader)?,
                    entry_point: Some(fragment.entry_point),
                    compilation_options: PipelineCompilationOptions::default(),
                    targets: fragment.targets,
                })
            })
            .transpose()?;
        let pipeline = gpu.create_render_pipeline(&DeviceRenderDescriptor {
            label: Some(desc.label),
            layout: Some(&layout),
            vertex: DeviceVertexState {
                module: vertex_module,
                entry_point: Some(desc.vertex.entry_point),
                compilation_options: PipelineCompilationOptions::default(),
                buffers: desc.vertex.buffers,
            },
            primitive: desc.primitive,
            depth_stencil: desc.depth_stencil,
            multisample: desc.multisample,
            fragment,
            multiview_mask: None,
            cache: None,
        })?;
        let mut shader_handles = vec![desc.vertex.shader];
        if let Some(fragment) = &desc.fragment {
            shader_handles.push(fragment.shader);
        }
        let handle = self.render.insert(RenderPipelineEntry {
            pipeline,
            shader_handles,
            layout_handles: desc.layout.to_vec(),
        });
        self.render_index.insert(hash, handle);
        Ok(handle)
    }

    pub fn get_or_create_compute(
        &mut self,
        gpu: &GpuDevice,
        shaders: &ShaderModuleStore,
        bind_groups: &BindGroupStore,
        desc: &ComputePipelineDescriptor<'_>,
    ) -> Result<ComputePipelineHandle, GpuError> {
        let hash = hash_compute_desc(desc);
        if let Some(&handle) = self.compute_index.get(&hash) {
            if self.compute.get(handle).is_ok() {
                return Ok(handle);
            }
        }
        let bind_group_layouts = desc
            .layout
            .iter()
            .map(|handle| bind_groups.get_layout(*handle).map(Some))
            .collect::<Result<Vec<_>, _>>()?;
        let layout = gpu.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some(desc.label),
            bind_group_layouts: &bind_group_layouts,
            immediate_size: 0,
        })?;
        let pipeline = gpu.create_compute_pipeline(&DeviceComputeDescriptor {
            label: Some(desc.label),
            layout: Some(&layout),
            module: shaders.get(desc.shader)?,
            entry_point: Some(desc.entry_point),
            compilation_options: PipelineCompilationOptions::default(),
            cache: None,
        })?;
        let handle = self.compute.insert(ComputePipelineEntry {
            pipeline,
            shader_handle: desc.shader,
            layout_handles: desc.layout.to_vec(),
        });
        self.compute_index.insert(hash, handle);
        Ok(handle)
    }

    pub fn get_render(&self, handle: RenderPipelineHandle) -> Result<&RenderPipeline, GpuError> {
        self.render.get(handle).map(|entry| &entry.pipeline)
    }

    pub fn get_compute(&self, handle: ComputePipelineHandle) -> Result<&ComputePipeline, GpuError> {
        self.compute.get(handle).map(|entry| &entry.pipeline)
    }

    pub fn invalidate_shader(&mut self, handles: &[ShaderModuleHandle]) {
        let render = self
            .render_index
            .iter()
            .filter_map(|(&hash, &handle)| {
                let entry = self.render.get(handle).ok()?;
                entry
                    .shader_handles
                    .iter()
                    .any(|shader| handles.contains(shader))
                    .then_some((hash, handle))
            })
            .collect::<Vec<_>>();
        for (hash, handle) in render {
            self.render_index.remove(&hash);
            if let Ok(entry) = self.render.remove(handle) {
                entry.pipeline.destroy();
            }
        }
        let compute = self
            .compute_index
            .iter()
            .filter_map(|(&hash, &handle)| {
                let entry = self.compute.get(handle).ok()?;
                handles
                    .contains(&entry.shader_handle)
                    .then_some((hash, handle))
            })
            .collect::<Vec<_>>();
        for (hash, handle) in compute {
            self.compute_index.remove(&hash);
            if let Ok(entry) = self.compute.remove(handle) {
                entry.pipeline.destroy();
            }
        }
    }

    pub fn invalidate_layout(&mut self, handles: &[BindGroupLayoutHandle]) {
        let render = self
            .render_index
            .iter()
            .filter_map(|(&hash, &handle)| {
                let entry = self.render.get(handle).ok()?;
                entry
                    .layout_handles
                    .iter()
                    .any(|layout| handles.contains(layout))
                    .then_some((hash, handle))
            })
            .collect::<Vec<_>>();
        for (hash, handle) in render {
            self.render_index.remove(&hash);
            if let Ok(entry) = self.render.remove(handle) {
                entry.pipeline.destroy();
            }
        }
        let compute = self
            .compute_index
            .iter()
            .filter_map(|(&hash, &handle)| {
                let entry = self.compute.get(handle).ok()?;
                entry
                    .layout_handles
                    .iter()
                    .any(|layout| handles.contains(layout))
                    .then_some((hash, handle))
            })
            .collect::<Vec<_>>();
        for (hash, handle) in compute {
            self.compute_index.remove(&hash);
            if let Ok(entry) = self.compute.remove(handle) {
                entry.pipeline.destroy();
            }
        }
    }
}

impl Default for PipelineCache {
    fn default() -> Self {
        Self::new()
    }
}

fn hash_render_desc(desc: &RenderPipelineDescriptor<'_>) -> u64 {
    let mut hasher = std::hash::DefaultHasher::new();
    desc.vertex.shader.index().hash(&mut hasher);
    desc.vertex.shader.generation().hash(&mut hasher);
    desc.vertex.entry_point.hash(&mut hasher);
    for buffer in desc.vertex.buffers {
        buffer.array_stride.hash(&mut hasher);
        buffer.step_mode.hash(&mut hasher);
        buffer.attributes.hash(&mut hasher);
    }
    if let Some(fragment) = &desc.fragment {
        fragment.shader.index().hash(&mut hasher);
        fragment.shader.generation().hash(&mut hasher);
        fragment.entry_point.hash(&mut hasher);
        fragment.targets.hash(&mut hasher);
    }
    desc.primitive.hash(&mut hasher);
    hash_depth_stencil(desc.depth_stencil.as_ref(), &mut hasher);
    desc.multisample.hash(&mut hasher);
    for layout in desc.layout {
        layout.index().hash(&mut hasher);
        layout.generation().hash(&mut hasher);
    }
    hasher.finish()
}

fn hash_depth_stencil(state: Option<&DepthStencilState>, hasher: &mut impl Hasher) {
    let Some(state) = state else {
        0u8.hash(hasher);
        return;
    };
    1u8.hash(hasher);
    state.format.hash(hasher);
    state.depth_write_enabled.hash(hasher);
    state.depth_compare.hash(hasher);
    state.stencil.front.hash(hasher);
    state.stencil.back.hash(hasher);
    state.stencil.read_mask.hash(hasher);
    state.stencil.write_mask.hash(hasher);
    state.bias.constant.hash(hasher);
    state.bias.slope_scale.to_bits().hash(hasher);
    state.bias.clamp.to_bits().hash(hasher);
}

fn hash_compute_desc(desc: &ComputePipelineDescriptor<'_>) -> u64 {
    let mut hasher = std::hash::DefaultHasher::new();
    desc.shader.index().hash(&mut hasher);
    desc.shader.generation().hash(&mut hasher);
    desc.entry_point.hash(&mut hasher);
    for layout in desc.layout {
        layout.index().hash(&mut hasher);
        layout.generation().hash(&mut hasher);
    }
    hasher.finish()
}
