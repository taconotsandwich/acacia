mod request;
pub use request::RenderPipelineRequest;
use request::{ComputeKey, ComputeRequest, RenderKey};

use crate::api::{
    self, ColorTargetState, ComputePipeline, ComputePipelineDescriptor as DeviceComputeDescriptor,
    FragmentState as DeviceFragmentState, PipelineCompilationOptions, PipelineLayoutDescriptor,
    RenderPipeline, RenderPipelineDescriptor as DeviceRenderDescriptor, VertexBufferLayout,
    VertexState as DeviceVertexState,
};
use crate::handle::{
    BindGroupLayoutHandle, ComputePipelineHandle, RenderPipelineHandle, ShaderModuleHandle,
};
use crate::slot_map::SlotMap;
use crate::{BindGroupStore, GpuDevice, GpuError, ShaderModuleStore};
use crate::{DepthStencilState, MultisampleState, PrimitiveState};
use acacia_ecs::Resource;
use std::cell::Cell;
use std::sync::{Arc, Mutex};
use std::time::Instant;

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
    pipeline: RenderPipeline,
}
pub struct ComputePipelineEntry {
    pipeline: ComputePipeline,
}

struct NativeRenderEntry {
    key: RenderKey,
    pipeline: RenderPipeline,
}
struct NativeComputeEntry {
    key: ComputeKey,
    pipeline: ComputePipeline,
}

thread_local! { static WARMING: Cell<bool> = const { Cell::new(false) }; }

struct WarmupScope(bool);
impl Drop for WarmupScope {
    fn drop(&mut self) {
        WARMING.with(|warming| warming.set(self.0));
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct PipelineStatistics {
    pub render_builds: u64,
    pub compute_builds: u64,
    pub hits: u64,
    pub draw_misses: u64,
    pub draw_stall_nanoseconds: u128,
    pub compile_nanoseconds: u128,
}

#[derive(Default)]
struct Core {
    layouts: Vec<api::BindGroupLayout>,
    render: Vec<NativeRenderEntry>,
    compute: Vec<NativeComputeEntry>,
    statistics: PipelineStatistics,
}

impl Core {
    fn record_build(&mut self, lookup_start: Instant, compile_start: Instant) {
        if !WARMING.with(Cell::get) {
            self.statistics.draw_misses += 1;
            self.statistics.draw_stall_nanoseconds += lookup_start.elapsed().as_nanos();
        }
        self.statistics.compile_nanoseconds += compile_start.elapsed().as_nanos();
    }
}

type Dependencies = (Vec<ShaderModuleHandle>, Vec<BindGroupLayoutHandle>);

struct View {
    core: Arc<Mutex<Core>>,
    device: Option<crate::GpuDeviceId>,
    render: SlotMap<RenderPipelineEntry>,
    compute: SlotMap<ComputePipelineEntry>,
    render_index: Vec<(RenderKey, Dependencies, RenderPipelineHandle)>,
    compute_index: Vec<(ComputeKey, Dependencies, ComputePipelineHandle)>,
}

#[derive(Clone)]
pub struct PipelineCache {
    view: Arc<Mutex<View>>,
}
impl Resource for PipelineCache {}

impl PipelineCache {
    pub fn new() -> Self {
        Self::with_core(Arc::new(Mutex::new(Core::default())), None)
    }

    fn with_core(core: Arc<Mutex<Core>>, device: Option<crate::GpuDeviceId>) -> Self {
        Self {
            view: Arc::new(Mutex::new(View {
                core,
                device,
                render: SlotMap::new("render_pipeline"),
                compute: SlotMap::new("compute_pipeline"),
                render_index: Vec::new(),
                compute_index: Vec::new(),
            })),
        }
    }

    fn core(&self) -> Arc<Mutex<Core>> {
        self.view
            .lock()
            .expect("pipeline cache view poisoned")
            .core
            .clone()
    }

    pub(crate) fn for_device(&self, device: crate::GpuDeviceId) -> Self {
        Self::with_core(self.core(), Some(device))
    }

    fn bind(&self, gpu: &GpuDevice) -> Result<Arc<Mutex<Core>>, GpuError> {
        let core = gpu.pipelines.core();
        let mut view = self.view.lock().expect("pipeline cache view poisoned");
        if view.device.is_some_and(|device| device != gpu.id()) {
            return Err(GpuError::Command(
                "pipeline cache used on another device".into(),
            ));
        }
        view.core = core.clone();
        view.device = Some(gpu.id());
        Ok(core)
    }

    pub(crate) fn create_layout(
        &self,
        gpu: &GpuDevice,
        descriptor: &api::BindGroupLayoutDescriptor<'_>,
    ) -> Result<api::BindGroupLayout, GpuError> {
        let core = self.bind(gpu)?;
        let mut entries = descriptor.entries.to_vec();
        entries.sort_by_key(|entry| entry.binding);
        let mut data = core.lock().expect("pipeline cache poisoned");
        if let Some(layout) = data
            .layouts
            .iter()
            .find(|layout| layout.entries.as_ref() == entries.as_slice())
        {
            return Ok(layout.alias());
        }
        let raw = gpu.checked(
            gpu.raw_device()
                .create_bind_group_layout(&descriptor.to_rhi()),
        )?;
        let layout = api::BindGroupLayout::new(raw, gpu.raw_device().clone(), &entries);
        let alias = layout.alias();
        data.layouts.push(layout);
        Ok(alias)
    }

    pub fn warmup<T>(&self, operation: impl FnOnce() -> T) -> T {
        let _scope = WarmupScope(WARMING.with(|warming| warming.replace(true)));
        operation()
    }

    pub fn statistics(&self) -> PipelineStatistics {
        self.core()
            .lock()
            .expect("pipeline cache poisoned")
            .statistics
    }

    pub fn get_or_create_render(
        &mut self,
        gpu: &GpuDevice,
        shaders: &ShaderModuleStore,
        bind_groups: &BindGroupStore,
        desc: &RenderPipelineDescriptor<'_>,
    ) -> Result<RenderPipelineHandle, GpuError> {
        let core = self.bind(gpu)?;
        let layouts = desc
            .layout
            .iter()
            .map(|handle| bind_groups.get_layout(*handle).map(Some))
            .collect::<Result<Vec<_>, _>>()?;
        let layout = gpu.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some(desc.label),
            bind_group_layouts: &layouts,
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
        let request = RenderPipelineRequest::new(&DeviceRenderDescriptor {
            label: Some(desc.label),
            layout: Some(&layout),
            vertex: DeviceVertexState {
                module: shaders.get(desc.vertex.shader)?,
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
        let pipeline = Self::native_render(&core, gpu, &request)?;
        let mut shader_handles = vec![desc.vertex.shader];
        if let Some(fragment) = &desc.fragment {
            shader_handles.push(fragment.shader);
        }
        let dependencies = (shader_handles, desc.layout.to_vec());
        let mut view = self.view.lock().expect("pipeline cache view poisoned");
        if let Some(index) = view
            .render_index
            .iter()
            .position(|(key, deps, _)| key == &request.key && deps == &dependencies)
        {
            let handle = view.render_index[index].2;
            if view
                .render
                .get(handle)
                .is_ok_and(|entry| !entry.pipeline.is_destroyed() && entry.pipeline == pipeline)
            {
                return Ok(handle);
            }
            view.render_index.swap_remove(index);
            drop(view.render.remove(handle));
        }
        let handle = view.render.insert(RenderPipelineEntry { pipeline });
        view.render_index.push((request.key, dependencies, handle));
        Ok(handle)
    }

    fn native_render(
        core: &Arc<Mutex<Core>>,
        gpu: &GpuDevice,
        request: &RenderPipelineRequest,
    ) -> Result<RenderPipeline, GpuError> {
        request.check_device(gpu)?;
        let lookup_start = Instant::now();
        let mut data = core.lock().expect("pipeline cache poisoned");
        if let Some(pipeline) = data
            .render
            .iter()
            .find(|entry| entry.key == request.key && !entry.pipeline.is_destroyed())
            .map(|entry| entry.pipeline.alias())
        {
            data.statistics.hits += 1;
            return Ok(pipeline);
        }
        #[cfg(feature = "profiler-tracy")]
        let _span = acacia_profiler::tracy::scope("pipeline cache miss stall");
        let start = Instant::now();
        let raw = gpu.checked(gpu.raw_device().create_render_pipeline(&request.descriptor))?;
        let pipeline = api::RenderPipeline::new(raw, gpu.raw_device().clone());
        data.statistics.render_builds += 1;
        data.record_build(lookup_start, start);
        data.render.push(NativeRenderEntry {
            key: request.key.clone(),
            pipeline: pipeline.clone(),
        });
        Ok(pipeline.alias())
    }

    pub(super) fn resolve_render(
        &self,
        gpu: &GpuDevice,
        request: &RenderPipelineRequest,
    ) -> Result<RenderPipeline, GpuError> {
        Self::native_render(&self.bind(gpu)?, gpu, request)
    }

    pub fn get_or_create_compute(
        &mut self,
        gpu: &GpuDevice,
        shaders: &ShaderModuleStore,
        bind_groups: &BindGroupStore,
        desc: &ComputePipelineDescriptor<'_>,
    ) -> Result<ComputePipelineHandle, GpuError> {
        let core = self.bind(gpu)?;
        let layouts = desc
            .layout
            .iter()
            .map(|handle| bind_groups.get_layout(*handle).map(Some))
            .collect::<Result<Vec<_>, _>>()?;
        let layout = gpu.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some(desc.label),
            bind_group_layouts: &layouts,
            immediate_size: 0,
        })?;
        let request = ComputeRequest::new(&DeviceComputeDescriptor {
            label: Some(desc.label),
            layout: Some(&layout),
            module: shaders.get(desc.shader)?,
            entry_point: Some(desc.entry_point),
            compilation_options: PipelineCompilationOptions::default(),
            cache: None,
        })?;
        let key = request.key.clone();
        let pipeline = Self::native_compute(&core, gpu, request)?;
        let dependencies = (vec![desc.shader], desc.layout.to_vec());
        let mut view = self.view.lock().expect("pipeline cache view poisoned");
        if let Some(index) = view
            .compute_index
            .iter()
            .position(|(cached, deps, _)| cached == &key && deps == &dependencies)
        {
            let handle = view.compute_index[index].2;
            if view
                .compute
                .get(handle)
                .is_ok_and(|entry| !entry.pipeline.is_destroyed() && entry.pipeline == pipeline)
            {
                return Ok(handle);
            }
            view.compute_index.swap_remove(index);
            drop(view.compute.remove(handle));
        }
        let handle = view.compute.insert(ComputePipelineEntry { pipeline });
        view.compute_index.push((key, dependencies, handle));
        Ok(handle)
    }

    fn native_compute(
        core: &Arc<Mutex<Core>>,
        gpu: &GpuDevice,
        request: ComputeRequest,
    ) -> Result<ComputePipeline, GpuError> {
        request.check_device(gpu)?;
        let lookup_start = Instant::now();
        let mut data = core.lock().expect("pipeline cache poisoned");
        if let Some(pipeline) = data
            .compute
            .iter()
            .find(|entry| entry.key == request.key && !entry.pipeline.is_destroyed())
            .map(|entry| entry.pipeline.alias())
        {
            data.statistics.hits += 1;
            return Ok(pipeline);
        }
        #[cfg(feature = "profiler-tracy")]
        let _span = acacia_profiler::tracy::scope("pipeline cache miss stall");
        let start = Instant::now();
        let raw = gpu.checked(
            gpu.raw_device()
                .create_compute_pipeline(&request.descriptor),
        )?;
        let pipeline = api::ComputePipeline::new(raw, gpu.raw_device().clone());
        data.statistics.compute_builds += 1;
        data.record_build(lookup_start, start);
        data.compute.push(NativeComputeEntry {
            key: request.key.clone(),
            pipeline: pipeline.clone(),
        });
        Ok(pipeline.alias())
    }

    pub(crate) fn resolve_compute(
        &self,
        gpu: &GpuDevice,
        descriptor: &api::ComputePipelineDescriptor<'_>,
    ) -> Result<ComputePipeline, GpuError> {
        Self::native_compute(&self.bind(gpu)?, gpu, ComputeRequest::new(descriptor)?)
    }

    pub fn get_render(&self, handle: RenderPipelineHandle) -> Result<RenderPipeline, GpuError> {
        self.view
            .lock()
            .expect("pipeline cache view poisoned")
            .render
            .get(handle)
            .and_then(|entry| {
                if entry.pipeline.is_destroyed() {
                    Err(GpuError::Command("pipeline handle is destroyed".into()))
                } else {
                    Ok(entry.pipeline.clone())
                }
            })
    }

    pub fn get_compute(&self, handle: ComputePipelineHandle) -> Result<ComputePipeline, GpuError> {
        self.view
            .lock()
            .expect("pipeline cache view poisoned")
            .compute
            .get(handle)
            .and_then(|entry| {
                if entry.pipeline.is_destroyed() {
                    Err(GpuError::Command("pipeline handle is destroyed".into()))
                } else {
                    Ok(entry.pipeline.clone())
                }
            })
    }

    fn invalidate(&self, matches: impl Fn(&Dependencies) -> bool) {
        let mut view = self.view.lock().expect("pipeline cache view poisoned");
        let View {
            render,
            compute,
            render_index,
            compute_index,
            ..
        } = &mut *view;
        render_index.retain(|(_, dependencies, handle)| {
            if matches(dependencies) {
                drop(render.remove(*handle));
                false
            } else {
                true
            }
        });
        compute_index.retain(|(_, dependencies, handle)| {
            if matches(dependencies) {
                drop(compute.remove(*handle));
                false
            } else {
                true
            }
        });
    }

    pub fn invalidate_shader(&mut self, handles: &[ShaderModuleHandle]) {
        self.invalidate(|(shaders, _)| shaders.iter().any(|shader| handles.contains(shader)));
    }

    pub fn invalidate_layout(&mut self, handles: &[BindGroupLayoutHandle]) {
        self.invalidate(|(_, layouts)| layouts.iter().any(|layout| handles.contains(layout)));
    }
}

impl Default for PipelineCache {
    fn default() -> Self {
        Self::new()
    }
}
