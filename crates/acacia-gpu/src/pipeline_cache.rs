use std::collections::HashMap;
use std::hash::{Hash, Hasher};

use acacia_ecs::Resource;

use crate::bind_group_store::BindGroupStore;
use crate::device::GpuDevice;
use crate::error::GpuError;
use crate::handle::{
    BindGroupLayoutHandle, ComputePipelineHandle, RenderPipelineHandle, ShaderModuleHandle,
};
use crate::shader_module_store::ShaderModuleStore;
use crate::slot_map::SlotMap;

pub struct VertexState<'a> {
    pub shader: ShaderModuleHandle,
    pub entry_point: &'a str,
    pub buffers: &'a [wgpu::VertexBufferLayout<'a>],
}

pub struct FragmentState<'a> {
    pub shader: ShaderModuleHandle,
    pub entry_point: &'a str,
    pub targets: &'a [Option<wgpu::ColorTargetState>],
}

pub struct RenderPipelineDescriptor<'a> {
    pub label: &'a str,
    pub layout: &'a [BindGroupLayoutHandle],
    pub vertex: VertexState<'a>,
    pub fragment: Option<FragmentState<'a>>,
    pub primitive: wgpu::PrimitiveState,
    pub depth_stencil: Option<wgpu::DepthStencilState>,
    pub multisample: wgpu::MultisampleState,
}

pub struct ComputePipelineDescriptor<'a> {
    pub label: &'a str,
    pub layout: &'a [BindGroupLayoutHandle],
    pub shader: ShaderModuleHandle,
    pub entry_point: &'a str,
}

pub struct RenderPipelineEntry {
    pub(crate) pipeline: wgpu::RenderPipeline,
    pub(crate) shader_handles: Vec<ShaderModuleHandle>,
}

pub struct ComputePipelineEntry {
    pub(crate) pipeline: wgpu::ComputePipeline,
    pub(crate) shader_handle: ShaderModuleHandle,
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
        desc: &RenderPipelineDescriptor,
    ) -> Result<RenderPipelineHandle, GpuError> {
        let hash = hash_render_desc(desc);
        if let Some(&handle) = self.render_index.get(&hash) {
            if self.render.get(handle).is_ok() {
                return Ok(handle);
            }
        }

        let vertex_module = shaders.get(desc.vertex.shader)?;

        let bind_group_layouts: Vec<Option<&wgpu::BindGroupLayout>> = desc
            .layout
            .iter()
            .map(|&h| bind_groups.get_layout(h).map(Some))
            .collect::<Result<Vec<_>, _>>()?;

        let pipeline_layout =
            gpu.device()
                .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some(desc.label),
                    bind_group_layouts: &bind_group_layouts,
                    immediate_size: 0,
                });

        let fragment_module;
        let fragment_state = if let Some(ref frag) = desc.fragment {
            fragment_module = shaders.get(frag.shader)?;
            Some(wgpu::FragmentState {
                module: fragment_module,
                entry_point: Some(frag.entry_point),
                compilation_options: Default::default(),
                targets: frag.targets,
            })
        } else {
            None
        };

        let pipeline = gpu
            .device()
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(desc.label),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: vertex_module,
                    entry_point: Some(desc.vertex.entry_point),
                    compilation_options: Default::default(),
                    buffers: desc.vertex.buffers,
                },
                fragment: fragment_state,
                primitive: desc.primitive,
                depth_stencil: desc.depth_stencil.clone(),
                multisample: desc.multisample,
                multiview_mask: None,
                cache: None,
            });

        let mut shader_handles = vec![desc.vertex.shader];
        if let Some(ref frag) = desc.fragment {
            shader_handles.push(frag.shader);
        }

        let handle = self.render.insert(RenderPipelineEntry {
            pipeline,
            shader_handles,
        });
        self.render_index.insert(hash, handle);
        Ok(handle)
    }

    pub fn get_or_create_compute(
        &mut self,
        gpu: &GpuDevice,
        shaders: &ShaderModuleStore,
        bind_groups: &BindGroupStore,
        desc: &ComputePipelineDescriptor,
    ) -> Result<ComputePipelineHandle, GpuError> {
        let hash = hash_compute_desc(desc);
        if let Some(&handle) = self.compute_index.get(&hash) {
            if self.compute.get(handle).is_ok() {
                return Ok(handle);
            }
        }

        let module = shaders.get(desc.shader)?;

        let bind_group_layouts: Vec<Option<&wgpu::BindGroupLayout>> = desc
            .layout
            .iter()
            .map(|&h| bind_groups.get_layout(h).map(Some))
            .collect::<Result<Vec<_>, _>>()?;

        let _guard = gpu.error_scope_lock();
        let scope = gpu.device().push_error_scope(wgpu::ErrorFilter::Validation);

        let pipeline_layout =
            gpu.device()
                .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some(desc.label),
                    bind_group_layouts: &bind_group_layouts,
                    immediate_size: 0,
                });

        let pipeline = gpu
            .device()
            .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(desc.label),
                layout: Some(&pipeline_layout),
                module,
                entry_point: Some(desc.entry_point),
                compilation_options: Default::default(),
                cache: None,
            });

        if let Some(err) = pollster::block_on(scope.pop()) {
            return Err(GpuError::ShaderCompilation(format!("{err}")));
        }

        let handle = self.compute.insert(ComputePipelineEntry {
            pipeline,
            shader_handle: desc.shader,
        });
        self.compute_index.insert(hash, handle);
        Ok(handle)
    }

    pub fn get_render(
        &self,
        handle: RenderPipelineHandle,
    ) -> Result<&wgpu::RenderPipeline, GpuError> {
        self.render.get(handle).map(|e| &e.pipeline)
    }

    pub fn get_compute(
        &self,
        handle: ComputePipelineHandle,
    ) -> Result<&wgpu::ComputePipeline, GpuError> {
        self.compute.get(handle).map(|e| &e.pipeline)
    }

    pub fn invalidate_shader(&mut self, handles: &[ShaderModuleHandle]) {
        let affected_render: Vec<(u64, RenderPipelineHandle)> = self
            .render_index
            .iter()
            .filter_map(|(&hash, &pipeline_handle)| {
                let entry = self.render.get(pipeline_handle).ok()?;
                if entry.shader_handles.iter().any(|sh| handles.contains(sh)) {
                    Some((hash, pipeline_handle))
                } else {
                    None
                }
            })
            .collect();

        for (hash, handle) in affected_render {
            self.render_index.remove(&hash);
            let _ = self.render.remove(handle);
        }

        let affected_compute: Vec<(u64, ComputePipelineHandle)> = self
            .compute_index
            .iter()
            .filter_map(|(&hash, &pipeline_handle)| {
                let entry = self.compute.get(pipeline_handle).ok()?;
                if handles.contains(&entry.shader_handle) {
                    Some((hash, pipeline_handle))
                } else {
                    None
                }
            })
            .collect();

        for (hash, handle) in affected_compute {
            self.compute_index.remove(&hash);
            let _ = self.compute.remove(handle);
        }
    }
}

impl Default for PipelineCache {
    fn default() -> Self {
        Self::new()
    }
}

fn hash_render_desc(desc: &RenderPipelineDescriptor) -> u64 {
    let mut hasher = std::hash::DefaultHasher::new();
    desc.vertex.shader.index().hash(&mut hasher);
    desc.vertex.shader.generation().hash(&mut hasher);
    desc.vertex.entry_point.hash(&mut hasher);
    for buf in desc.vertex.buffers {
        buf.array_stride.hash(&mut hasher);
        buf.step_mode.hash(&mut hasher);
        for attr in buf.attributes {
            attr.offset.hash(&mut hasher);
            attr.shader_location.hash(&mut hasher);
            attr.format.hash(&mut hasher);
        }
    }
    if let Some(ref frag) = desc.fragment {
        frag.shader.index().hash(&mut hasher);
        frag.shader.generation().hash(&mut hasher);
        frag.entry_point.hash(&mut hasher);
        for t in frag.targets.iter().flatten() {
            t.format.hash(&mut hasher);
            t.write_mask.hash(&mut hasher);
            // Hash blend state per color target to prevent wrong cache hits
            // when two pipelines differ only in blend configuration.
            match &t.blend {
                None => 0u8.hash(&mut hasher),
                Some(blend) => {
                    1u8.hash(&mut hasher);
                    // color component
                    (blend.color.src_factor as u32).hash(&mut hasher);
                    (blend.color.dst_factor as u32).hash(&mut hasher);
                    (blend.color.operation as u32).hash(&mut hasher);
                    // alpha component
                    (blend.alpha.src_factor as u32).hash(&mut hasher);
                    (blend.alpha.dst_factor as u32).hash(&mut hasher);
                    (blend.alpha.operation as u32).hash(&mut hasher);
                }
            }
        }
    }
    desc.primitive.topology.hash(&mut hasher);
    desc.primitive.front_face.hash(&mut hasher);
    desc.primitive.cull_mode.hash(&mut hasher);
    // Hash depth/stencil state to prevent wrong cache hits when two pipelines
    // differ only in depth write, compare function, stencil, or bias settings.
    match &desc.depth_stencil {
        None => 0u8.hash(&mut hasher),
        Some(ds) => {
            1u8.hash(&mut hasher);
            std::mem::discriminant(&ds.format).hash(&mut hasher);
            ds.depth_write_enabled.hash(&mut hasher);
            ds.depth_compare
                .map(|compare| compare as u32)
                .hash(&mut hasher);
            // stencil front
            (ds.stencil.front.compare as u32).hash(&mut hasher);
            (ds.stencil.front.fail_op as u32).hash(&mut hasher);
            (ds.stencil.front.depth_fail_op as u32).hash(&mut hasher);
            (ds.stencil.front.pass_op as u32).hash(&mut hasher);
            // stencil back
            (ds.stencil.back.compare as u32).hash(&mut hasher);
            (ds.stencil.back.fail_op as u32).hash(&mut hasher);
            (ds.stencil.back.depth_fail_op as u32).hash(&mut hasher);
            (ds.stencil.back.pass_op as u32).hash(&mut hasher);
            // stencil masks
            ds.stencil.read_mask.hash(&mut hasher);
            ds.stencil.write_mask.hash(&mut hasher);
            // depth bias
            ds.bias.constant.hash(&mut hasher);
            ds.bias.slope_scale.to_bits().hash(&mut hasher);
            ds.bias.clamp.to_bits().hash(&mut hasher);
        }
    }
    desc.multisample.count.hash(&mut hasher);
    desc.multisample.mask.hash(&mut hasher);
    for &layout_handle in desc.layout {
        layout_handle.index().hash(&mut hasher);
        layout_handle.generation().hash(&mut hasher);
    }
    hasher.finish()
}

fn hash_compute_desc(desc: &ComputePipelineDescriptor) -> u64 {
    let mut hasher = std::hash::DefaultHasher::new();
    desc.shader.index().hash(&mut hasher);
    desc.shader.generation().hash(&mut hasher);
    desc.entry_point.hash(&mut hasher);
    for &layout_handle in desc.layout {
        layout_handle.index().hash(&mut hasher);
        layout_handle.generation().hash(&mut hasher);
    }
    hasher.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bind_group_store::BindGroupStore;
    use crate::shader_module_store::ShaderModuleStore;
    use crate::test_helpers::try_init_gpu;

    const VERTEX_SHADER: &str = r#"
        @vertex
        fn vs_main(@builtin(vertex_index) idx: u32) -> @builtin(position) vec4<f32> {
            return vec4<f32>(0.0, 0.0, 0.0, 1.0);
        }
    "#;

    const FRAGMENT_SHADER: &str = r#"
        @fragment
        fn fs_main() -> @location(0) vec4<f32> {
            return vec4<f32>(1.0, 0.0, 0.0, 1.0);
        }
    "#;

    const COMPUTE_SHADER: &str = r#"
        @group(0) @binding(0) var<storage, read_write> data: array<u32>;

        @compute @workgroup_size(1)
        fn main(@builtin(global_invocation_id) id: vec3<u32>) {
            data[id.x] = data[id.x] + 1u;
        }
    "#;

    #[test]
    fn create_render_pipeline() {
        let Some(gpu) = try_init_gpu() else { return };
        let mut shaders = ShaderModuleStore::new();
        let bind_groups = BindGroupStore::new();
        let mut cache = PipelineCache::new();

        let vs = shaders.create(gpu, "vs", VERTEX_SHADER).unwrap();
        let fs = shaders.create(gpu, "fs", FRAGMENT_SHADER).unwrap();

        let desc = RenderPipelineDescriptor {
            label: "test",
            layout: &[],
            vertex: VertexState {
                shader: vs,
                entry_point: "vs_main",
                buffers: &[],
            },
            fragment: Some(FragmentState {
                shader: fs,
                entry_point: "fs_main",
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8UnormSrgb,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
        };

        let result = cache.get_or_create_render(gpu, &shaders, &bind_groups, &desc);
        assert!(result.is_ok());
    }

    #[test]
    fn render_pipeline_dedup() {
        let Some(gpu) = try_init_gpu() else { return };
        let mut shaders = ShaderModuleStore::new();
        let bind_groups = BindGroupStore::new();
        let mut cache = PipelineCache::new();

        let vs = shaders.create(gpu, "vs", VERTEX_SHADER).unwrap();
        let fs = shaders.create(gpu, "fs", FRAGMENT_SHADER).unwrap();

        let desc = RenderPipelineDescriptor {
            label: "test",
            layout: &[],
            vertex: VertexState {
                shader: vs,
                entry_point: "vs_main",
                buffers: &[],
            },
            fragment: Some(FragmentState {
                shader: fs,
                entry_point: "fs_main",
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8UnormSrgb,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
        };

        let h1 = cache
            .get_or_create_render(gpu, &shaders, &bind_groups, &desc)
            .unwrap();
        let h2 = cache
            .get_or_create_render(gpu, &shaders, &bind_groups, &desc)
            .unwrap();
        assert_eq!(h1, h2);
    }

    #[test]
    fn create_compute_pipeline() {
        let Some(gpu) = try_init_gpu() else { return };
        let mut shaders = ShaderModuleStore::new();
        let mut bind_groups = BindGroupStore::new();
        let mut cache = PipelineCache::new();

        let shader = shaders.create(gpu, "compute", COMPUTE_SHADER).unwrap();

        let layout_handle = bind_groups.create_layout(
            gpu,
            &wgpu::BindGroupLayoutDescriptor {
                label: Some("compute"),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                }],
            },
        );

        let desc = ComputePipelineDescriptor {
            label: "test_compute",
            layout: &[layout_handle],
            shader,
            entry_point: "main",
        };

        let result = cache.get_or_create_compute(gpu, &shaders, &bind_groups, &desc);
        assert!(result.is_ok());
    }

    #[test]
    fn invalidate_shader_removes_pipeline() {
        let Some(gpu) = try_init_gpu() else { return };
        let mut shaders = ShaderModuleStore::new();
        let bind_groups = BindGroupStore::new();
        let mut cache = PipelineCache::new();

        let vs = shaders.create(gpu, "vs", VERTEX_SHADER).unwrap();
        let fs = shaders.create(gpu, "fs", FRAGMENT_SHADER).unwrap();

        let desc = RenderPipelineDescriptor {
            label: "test",
            layout: &[],
            vertex: VertexState {
                shader: vs,
                entry_point: "vs_main",
                buffers: &[],
            },
            fragment: Some(FragmentState {
                shader: fs,
                entry_point: "fs_main",
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8UnormSrgb,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
        };

        let h1 = cache
            .get_or_create_render(gpu, &shaders, &bind_groups, &desc)
            .unwrap();
        assert!(cache.get_render(h1).is_ok());

        cache.invalidate_shader(&[vs]);
        assert!(cache.get_render(h1).is_err());
    }
}
