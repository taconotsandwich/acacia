mod request;
mod shader;
pub(crate) mod worker;
pub use request::RenderPipelineRequest;
use request::{ComputeKey, ComputeRequest, RenderKey, ShaderIdentity};
use worker::Compilation;

use crate::api::{
    self, ComputePipeline, ComputePipelineDescriptor, FragmentState, PipelineCompilationOptions,
    PipelineLayoutDescriptor, RenderPipeline, RenderPipelineDescriptor, VertexState,
};
use crate::handle::{GpuBindGroupLayoutId, GpuComputePipelineId, GpuRenderPipelineId, GpuShaderModuleId};
use crate::slot_map::SlotMap;
use crate::{BindGroupStore, GpuDevice, GpuError, ShaderModuleStore};
use acacia_ecs::Resource;
use acacia_rhi::{
    BindGroupLayoutDescriptor, ColorTargetState, DepthStencilState, MultisampleState, PrimitiveState,
    VertexBufferLayout,
};
use std::cell::Cell;
use std::sync::{Arc, Mutex, Weak};
#[cfg(not(target_arch = "wasm32"))]
use std::time::Instant;
#[cfg(target_arch = "wasm32")]
use web_time::Instant;

pub struct CachedVertexState<'a> {
    pub shader: GpuShaderModuleId,
    pub entry_point: &'a str,
    pub buffers: &'a [VertexBufferLayout],
}

pub struct CachedFragmentState<'a> {
    pub shader: GpuShaderModuleId,
    pub entry_point: &'a str,
    pub targets: &'a [Option<ColorTargetState>],
}

pub struct CachedRenderPipelineDesc<'a> {
    pub label: &'a str,
    pub layout: &'a [GpuBindGroupLayoutId],
    pub vertex: CachedVertexState<'a>,
    pub fragment: Option<CachedFragmentState<'a>>,
    pub primitive: PrimitiveState,
    pub depth_stencil: Option<DepthStencilState>,
    pub multisample: MultisampleState,
}

pub struct CachedComputePipelineDesc<'a> {
    pub label: &'a str,
    pub layout: &'a [GpuBindGroupLayoutId],
    pub shader: GpuShaderModuleId,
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
    pipeline: Arc<Compilation<RenderPipeline>>,
}
struct NativeComputeEntry {
    key: ComputeKey,
    pipeline: Arc<Compilation<ComputePipeline>>,
}

thread_local! {
    static WARMING: Cell<bool> = const { Cell::new(false) };
    static RENDERING: Cell<bool> = const { Cell::new(false) };
    static PENDING_LOOKUPS: Cell<u64> = const { Cell::new(0) };
}

pub struct PipelineRenderScope(bool, std::marker::PhantomData<std::rc::Rc<()>>);
impl Drop for PipelineRenderScope {
    fn drop(&mut self) {
        RENDERING.with(|value| value.set(self.0));
    }
}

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
    pub queued: u64,
    pub pending_lookups: u64,
    pub shader_builds: u64,
    pub shader_hits: u64,
    pub live_shader_modules: usize,
}

#[derive(Default)]
struct Core {
    layouts: Vec<api::BindGroupLayout>,
    shaders: Arc<Mutex<shader::ShaderModules>>,
    render: Vec<NativeRenderEntry>,
    compute: Vec<NativeComputeEntry>,
    statistics: PipelineStatistics,
}

struct CompileTiming {
    core: Weak<Mutex<Core>>,
    start: Instant,
    render: bool,
    success: bool,
}

impl CompileTiming {
    fn new(core: Weak<Mutex<Core>>, render: bool) -> Self {
        Self {
            core,
            start: Instant::now(),
            render,
            success: false,
        }
    }
}

impl Drop for CompileTiming {
    fn drop(&mut self) {
        if let Some(core) = self.core.upgrade() {
            let mut data = core.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            data.statistics.queued -= 1;
            data.statistics.compile_nanoseconds += self.start.elapsed().as_nanos();
            if self.render {
                data.statistics.render_builds += u64::from(self.success);
            } else {
                data.statistics.compute_builds += u64::from(self.success);
            }
        }
    }
}

type Dependencies = (Vec<GpuShaderModuleId>, Vec<GpuBindGroupLayoutId>);

struct View {
    core: Arc<Mutex<Core>>,
    device: Option<crate::GpuDeviceId>,
    render: SlotMap<RenderPipelineEntry>,
    compute: SlotMap<ComputePipelineEntry>,
    render_index: Vec<(RenderKey, Dependencies, GpuRenderPipelineId)>,
    compute_index: Vec<(ComputeKey, Dependencies, GpuComputePipelineId)>,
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
        self.view.lock().expect("pipeline cache view poisoned").core.clone()
    }

    pub(crate) fn for_device(&self, device: crate::GpuDeviceId) -> Self {
        Self::with_core(self.core(), Some(device))
    }

    fn bind(&self, gpu: &GpuDevice) -> Result<Arc<Mutex<Core>>, GpuError> {
        let core = gpu.pipelines.core();
        let mut view = self.view.lock().expect("pipeline cache view poisoned");
        if view.device.is_some_and(|device| device != gpu.id()) {
            return Err(GpuError::Command("pipeline cache used on another device".into()));
        }
        view.core = core.clone();
        view.device = Some(gpu.id());
        Ok(core)
    }

    pub(crate) fn create_layout(
        &self,
        gpu: &GpuDevice,
        descriptor: &BindGroupLayoutDescriptor,
    ) -> Result<api::BindGroupLayout, GpuError> {
        let core = self.bind(gpu)?;
        let mut entries = descriptor.entries.clone();
        entries.sort_by_key(|entry| entry.binding);
        let mut data = core.lock().expect("pipeline cache poisoned");
        if let Some(layout) = data
            .layouts
            .iter()
            .find(|layout| layout.entries.as_ref() == entries.as_slice())
        {
            return Ok(layout.alias());
        }
        let raw = gpu.checked(gpu.raw_device().create_bind_group_layout(descriptor))?;
        let layout = api::BindGroupLayout::new(raw, gpu.raw_device().clone(), &entries);
        let alias = layout.alias();
        data.layouts.push(layout);
        Ok(alias)
    }

    /// Keep first-use creation nonblocking while recording a frame.
    pub fn rendering() -> PipelineRenderScope {
        PipelineRenderScope(RENDERING.with(|value| value.replace(true)), std::marker::PhantomData)
    }

    pub(crate) fn initialize<T>(&self, operation: impl FnOnce() -> T) -> T {
        if RENDERING.with(Cell::get) {
            operation()
        } else {
            self.warmup(operation)
        }
    }

    pub fn warmup<T>(&self, operation: impl FnOnce() -> T) -> T {
        let _scope = WarmupScope(WARMING.with(|warming| warming.replace(true)));
        operation()
    }

    pub fn pending_lookups_on_thread() -> u64 {
        PENDING_LOOKUPS.with(Cell::get)
    }

    pub fn statistics(&self) -> PipelineStatistics {
        let core = self.core();
        let (mut statistics, shaders) = {
            let data = core.lock().expect("pipeline cache poisoned");
            (data.statistics, data.shaders.clone())
        };
        let shaders = shaders.lock().expect("shader cache poisoned");
        statistics.shader_builds = shaders.builds;
        statistics.shader_hits = shaders.hits;
        statistics.live_shader_modules = shaders.entries.iter().filter(|(_, module)| module.is_live()).count();
        statistics
    }

    pub fn get_or_create_render(
        &mut self,
        gpu: &GpuDevice,
        shaders: &ShaderModuleStore,
        bind_groups: &BindGroupStore,
        desc: &CachedRenderPipelineDesc<'_>,
    ) -> Result<GpuRenderPipelineId, GpuError> {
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
                Ok::<_, GpuError>(FragmentState {
                    module: shaders.get(fragment.shader)?,
                    entry_point: Some(fragment.entry_point),
                    compilation_options: PipelineCompilationOptions::default(),
                    targets: fragment.targets,
                })
            })
            .transpose()?;
        let request = RenderPipelineRequest::new(&RenderPipelineDescriptor {
            label: Some(desc.label),
            layout: Some(&layout),
            vertex: VertexState {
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
        let mut data = core.lock().expect("pipeline cache poisoned");
        let mut miss = false;
        let compilation = if let Some(entry) = data.render.iter().find(|entry| entry.key == request.key) {
            let pipeline = entry.pipeline.clone();
            data.statistics.hits += 1;
            pipeline
        } else {
            miss = true;
            let compilation = Arc::new(Compilation::new());
            data.render.push(NativeRenderEntry {
                key: request.key.clone(),
                pipeline: compilation.clone(),
            });
            data.statistics.queued += 1;
            compilation
        };
        drop(data);
        if miss {
            let request = request.clone();
            let gpu = gpu.clone();
            let core = Arc::downgrade(core);
            compilation.enqueue(move || {
                let mut timing = CompileTiming::new(core, true);
                let result = gpu
                    .checked(gpu.raw_device().create_render_pipeline(&request.descriptor))
                    .map(|raw| api::RenderPipeline::new(raw, gpu.raw_device().clone()));
                // Capture the whole request so queued work retains its shaders and layouts.
                drop(request);
                timing.success = result.is_ok();
                result
            });
        }
        Self::ready(core, gpu, &compilation, miss).map(|pipeline| pipeline.alias())
    }

    fn ready<T: Clone>(
        core: &Arc<Mutex<Core>>,
        gpu: &GpuDevice,
        compilation: &Compilation<T>,
        miss: bool,
    ) -> Result<T, GpuError> {
        let wait = gpu.wait_for_pipelines || WARMING.with(Cell::get);
        let start = Instant::now();
        let result = compilation.get(wait);
        let mut data = core.lock().expect("pipeline cache poisoned");
        if matches!(result, Err(GpuError::PipelineNotReady)) {
            data.statistics.pending_lookups += 1;
            PENDING_LOOKUPS.with(|count| count.set(count.get().wrapping_add(1)));
        }
        if miss && RENDERING.with(Cell::get) {
            data.statistics.draw_misses += 1;
            data.statistics.draw_stall_nanoseconds += start.elapsed().as_nanos();
        }
        result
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
        desc: &CachedComputePipelineDesc<'_>,
    ) -> Result<GpuComputePipelineId, GpuError> {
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
        let request = ComputeRequest::new(&ComputePipelineDescriptor {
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
        let mut data = core.lock().expect("pipeline cache poisoned");
        let mut miss = false;
        let compilation = if let Some(entry) = data.compute.iter().find(|entry| entry.key == request.key) {
            let pipeline = entry.pipeline.clone();
            data.statistics.hits += 1;
            pipeline
        } else {
            miss = true;
            let compilation = Arc::new(Compilation::new());
            data.compute.push(NativeComputeEntry {
                key: request.key.clone(),
                pipeline: compilation.clone(),
            });
            data.statistics.queued += 1;
            compilation
        };
        drop(data);
        if miss {
            let gpu = gpu.clone();
            let core = Arc::downgrade(core);
            compilation.enqueue(move || {
                let mut timing = CompileTiming::new(core, false);
                let result = gpu
                    .checked(gpu.raw_device().create_compute_pipeline(&request.descriptor))
                    .map(|raw| api::ComputePipeline::new(raw, gpu.raw_device().clone()));
                // Capture the whole request so queued work retains its shaders and layouts.
                drop(request);
                timing.success = result.is_ok();
                result
            });
        }
        Self::ready(core, gpu, &compilation, miss).map(|pipeline| pipeline.alias())
    }

    pub(crate) fn resolve_compute(
        &self,
        gpu: &GpuDevice,
        descriptor: &api::ComputePipelineDescriptor<'_>,
    ) -> Result<ComputePipeline, GpuError> {
        Self::native_compute(&self.bind(gpu)?, gpu, ComputeRequest::new(descriptor)?)
    }

    pub fn get_render(&self, handle: GpuRenderPipelineId) -> Result<RenderPipeline, GpuError> {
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

    pub fn get_compute(&self, handle: GpuComputePipelineId) -> Result<ComputePipeline, GpuError> {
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

    pub(crate) fn invalidate_shader_handles(&mut self, handles: &[GpuShaderModuleId]) {
        self.invalidate(|(shaders, _)| shaders.iter().any(|shader| handles.contains(shader)));
    }

    pub fn invalidate_shader(&mut self, handles: &[GpuShaderModuleId], shaders: &ShaderModuleStore) {
        self.invalidate_shader_handles(handles);
        let identities = handles
            .iter()
            .filter_map(|handle| shaders.get(*handle).ok().map(|module| module.identity))
            .collect::<Vec<_>>();
        let core = self.core();
        let mut data = core.lock().expect("pipeline cache poisoned");
        data.render.retain(|entry| {
            if entry.key.uses_shaders(&identities) {
                entry.pipeline.invalidate();
                false
            } else {
                true
            }
        });
        data.compute.retain(|entry| {
            if entry.key.uses_shaders(&identities) {
                entry.pipeline.invalidate();
                false
            } else {
                true
            }
        });
        data.shaders
            .lock()
            .expect("shader cache poisoned")
            .entries
            .retain(|(identity, _)| !identities.contains(identity));
    }

    pub fn invalidate_layout(&mut self, handles: &[GpuBindGroupLayoutId]) {
        self.invalidate(|(_, layouts)| layouts.iter().any(|layout| handles.contains(layout)));
    }
}

impl Default for PipelineCache {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "tests/pipeline_cache/lifetimes.rs"]
mod lifetime_tests;

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "tests/pipeline_cache/cached.rs"]
mod cached_tests;
