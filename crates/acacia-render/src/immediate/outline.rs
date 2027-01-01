//! The editor's selection and hover outline. The outlined shapes are drawn
//! into a mask, depth-tested against the scene so the mask knows which parts
//! other geometry hides; a full-screen pass then draws a ring around the
//! mask over the frame.

use std::collections::{BTreeSet, HashMap};
use std::sync::Mutex;

use acacia_core::CompareFunction;
use acacia_ecs::{Resource, World};
use acacia_gpu::api::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindingResource, BufferInitDescriptor,
    FragmentState, PipelineCompilationOptions, PipelineLayout, PipelineLayoutDescriptor, RenderPipeline,
    RenderPipelineDescriptor, ShaderModule, ShaderModuleDescriptor, TextureView, VertexState,
};
use acacia_gpu::{GpuDevice, GpuError, ShaderArtifactPackage};
use acacia_rhi::{
    BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, BlendComponent, BlendFactor, BlendOperation,
    BlendState, BufferBindingType, BufferUsages, Color, ColorTargetState, ColorWrites, DepthStencilState,
    MultisampleState, PrimitiveState, PrimitiveTopology, ShaderStages, StencilState, TextureFormat, TextureSampleType,
    TextureViewDimension, VertexAttribute, VertexBufferLayout, VertexFormat, VertexStepMode,
};
use acacia_shader::{ShaderVariantCache, VariantKey};

use crate::camera::{CurrentRenderView, RenderViewSpace};
use crate::context::RenderResources;
use crate::feature::{AcaciaRenderFeature, NativeRenderFeature, PipelineSlot, RenderPassEvent};
use crate::frame_target::FRAME_TARGET_GRAPH_OUTPUT;
use crate::render_graph::{RenderGraph, RenderGraphContext};
use crate::resource::VirtualResourceId;
use crate::target_settings::RenderTargetSettings;

/// The shader the outline draws with.
const SELECTION_OUTLINE_SHADER: &str = "selection_outline";
/// The graph texture the outlined shapes are drawn into.
const SELECTION_OUTLINE_MASK: &str = "selection_outline_mask";
pub(super) const MASK_FORMAT: TextureFormat = TextureFormat::Rgba8Unorm;
const DEPTH: &str = "depth";

/// How a shape is outlined.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum OutlineKind {
    /// The active node of the selection.
    Active,
    /// A selected node other than the active one.
    Selected,
    /// The node under the pointer.
    Hovered,
}

impl OutlineKind {
    /// The kind's code in the mask vertex, as the shader reads it.
    fn code(self) -> f32 {
        match self {
            Self::Active => 0.0,
            Self::Selected => 1.0,
            Self::Hovered => 2.0,
        }
    }
}

/// One outlined shape: its triangles in world space.
#[derive(Clone, Debug, PartialEq)]
pub struct OutlineShape {
    pub kind: OutlineKind,
    pub triangles: Vec<[[f32; 3]; 3]>,
}

/// The colors and widths of the outline. Colors are sRGB channels in
/// `0..=1`, as the gizmos give theirs; widths are in target pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OutlineStyle {
    pub active: [f32; 4],
    pub selected: [f32; 4],
    pub hovered: [f32; 4],
    /// The opacity the outline keeps where other geometry hides its shape.
    pub hidden_opacity: f32,
    pub selection_width: f32,
    pub hover_width: f32,
}

/// What the next frame outlines. Without it, or with no shapes, the
/// outline draws nothing.
#[derive(Clone, Debug, PartialEq)]
pub struct SelectionOutline {
    pub style: OutlineStyle,
    pub shapes: Vec<OutlineShape>,
}

impl Resource for SelectionOutline {}

impl SelectionOutline {
    /// The mask vertices: each triangle corner's world position, with the
    /// shape's kind code in `w`.
    fn mask_vertices(&self) -> Vec<[f32; 4]> {
        self.shapes
            .iter()
            .flat_map(|shape| {
                let code = shape.kind.code();
                shape
                    .triangles
                    .iter()
                    .flat_map(move |triangle| triangle.map(|[x, y, z]| [x, y, z, code]))
            })
            .collect()
    }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct OutlineUniform {
    active: [f32; 4],
    selected: [f32; 4],
    hovered: [f32; 4],
    params: [f32; 4],
    rect: [f32; 4],
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
struct MaskPipelineKey {
    sample_count: u32,
    depth_format: Option<TextureFormat>,
    hidden: bool,
}

/// The outline's shader, layouts and pipelines.
pub struct SelectionOutlineGpu {
    module: ShaderModule,
    mask_layout: BindGroupLayout,
    mask_pipeline_layout: PipelineLayout,
    outline_layout: BindGroupLayout,
    outline_pipeline_layout: PipelineLayout,
    mask_pipelines: Mutex<HashMap<MaskPipelineKey, RenderPipeline>>,
    outline_pipelines: Mutex<HashMap<TextureFormat, RenderPipeline>>,
}

impl Resource for SelectionOutlineGpu {}

impl SelectionOutlineGpu {
    pub fn new(gpu: &GpuDevice, package: &ShaderArtifactPackage) -> Result<Self, GpuError> {
        let module = gpu.create_shader_module(&ShaderModuleDescriptor {
            label: Some("acacia.selection_outline.shader"),
            package,
        })?;
        let mask_layout = gpu.create_bind_group_layout(
            &BindGroupLayoutDescriptor::new(vec![uniform_entry(0, ShaderStages::VERTEX)])
                .with_label("acacia.selection_outline.mask_layout"),
        )?;
        let outline_layout = gpu.create_bind_group_layout(
            &BindGroupLayoutDescriptor::new(vec![
                uniform_entry(1, ShaderStages::FRAGMENT),
                BindGroupLayoutEntry {
                    binding: 2,
                    visibility: ShaderStages::FRAGMENT,
                    ty: BindingType::Texture {
                        sample_type: TextureSampleType::Float { filterable: false },
                        view_dimension: TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ])
            .with_label("acacia.selection_outline.outline_layout"),
        )?;
        let mask_pipeline_layout = gpu.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("acacia.selection_outline.mask_pipeline_layout"),
            bind_group_layouts: &[Some(&mask_layout)],
            immediate_size: 0,
        })?;
        let outline_pipeline_layout = gpu.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("acacia.selection_outline.outline_pipeline_layout"),
            bind_group_layouts: &[Some(&outline_layout)],
            immediate_size: 0,
        })?;
        Ok(Self {
            module,
            mask_layout,
            mask_pipeline_layout,
            outline_layout,
            outline_pipeline_layout,
            mask_pipelines: Mutex::new(HashMap::new()),
            outline_pipelines: Mutex::new(HashMap::new()),
        })
    }

    /// Draw the shapes into the mask: first the parts other geometry hides,
    /// then the parts in front of it, keeping the largest value of each
    /// channel.
    fn draw_mask(
        &self,
        pass: &mut acacia_gpu::api::RenderPass<'_>,
        gpu: &GpuDevice,
        view_projection: [[f32; 4]; 4],
        vertices: &[[f32; 4]],
        sample_count: u32,
        depth_format: Option<TextureFormat>,
    ) {
        let Ok(view) = gpu.create_buffer_init(&BufferInitDescriptor {
            label: Some("acacia.selection_outline.mask_view"),
            contents: bytemuck::bytes_of(&view_projection),
            usage: BufferUsages::UNIFORM,
        }) else {
            return;
        };
        let Ok(vertex_buffer) = gpu.create_buffer_init(&BufferInitDescriptor {
            label: Some("acacia.selection_outline.mask_vertices"),
            contents: bytemuck::cast_slice(vertices),
            usage: BufferUsages::VERTEX,
        }) else {
            return;
        };
        let Ok(bind_group) = gpu.create_bind_group(&BindGroupDescriptor {
            lifetime: acacia_rhi::BindGroupLifetime::Transient,
            label: Some("acacia.selection_outline.mask_bind_group"),
            layout: &self.mask_layout,
            entries: &[BindGroupEntry {
                binding: 0,
                resource: view.as_entire_binding(),
            }],
        }) else {
            return;
        };
        let passes: &[bool] = if depth_format.is_some() {
            &[true, false]
        } else {
            &[false]
        };
        let mut cache = self
            .mask_pipelines
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        pass.set_bind_group(0, &bind_group, &[]);
        pass.set_vertex_buffer(0, vertex_buffer.slice(..));
        for &hidden in passes {
            let key = MaskPipelineKey {
                sample_count,
                depth_format,
                hidden,
            };
            if let std::collections::hash_map::Entry::Vacant(entry) = cache.entry(key) {
                let Ok(pipeline) = self.mask_pipeline(gpu, key) else {
                    return;
                };
                entry.insert(pipeline);
            }
            pass.set_pipeline(&cache[&key]);
            pass.draw(0..vertices.len() as u32, 0..1);
        }
    }

    /// Draw the ring around the mask over the target.
    fn draw_outline(
        &self,
        pass: &mut acacia_gpu::api::RenderPass<'_>,
        gpu: &GpuDevice,
        format: TextureFormat,
        uniform: &OutlineUniform,
        mask: &TextureView,
    ) {
        let Some(bind_group) = self.outline_bind_group(gpu, uniform, mask) else {
            return;
        };
        let mut cache = self
            .outline_pipelines
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let std::collections::hash_map::Entry::Vacant(entry) = cache.entry(format) {
            let Ok(pipeline) = self.outline_pipeline(gpu, format) else {
                return;
            };
            entry.insert(pipeline);
        }
        pass.set_pipeline(&cache[&format]);
        pass.set_bind_group(0, &bind_group, &[]);
        pass.draw(0..3, 0..1);
    }

    fn outline_bind_group(&self, gpu: &GpuDevice, uniform: &OutlineUniform, mask: &TextureView) -> Option<BindGroup> {
        let buffer = gpu
            .create_buffer_init(&BufferInitDescriptor {
                label: Some("acacia.selection_outline.outline"),
                contents: bytemuck::bytes_of(uniform),
                usage: BufferUsages::UNIFORM,
            })
            .ok()?;
        gpu.create_bind_group(&BindGroupDescriptor {
            lifetime: acacia_rhi::BindGroupLifetime::Transient,
            label: Some("acacia.selection_outline.outline_bind_group"),
            layout: &self.outline_layout,
            entries: &[
                BindGroupEntry {
                    binding: 1,
                    resource: buffer.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 2,
                    resource: BindingResource::TextureView(mask),
                },
            ],
        })
        .ok()
    }

    fn mask_pipeline(&self, gpu: &GpuDevice, key: MaskPipelineKey) -> Result<RenderPipeline, GpuError> {
        let channel_max = BlendComponent {
            src_factor: BlendFactor::One,
            dst_factor: BlendFactor::One,
            operation: BlendOperation::Max,
        };
        let depth_stencil = key.depth_format.map(|format| DepthStencilState {
            format,
            depth_write_enabled: Some(false),
            depth_compare: Some(if key.hidden {
                CompareFunction::Greater
            } else {
                CompareFunction::LessEqual
            }),
            stencil: StencilState::default(),
            bias: Default::default(),
        });
        let vertex_layout = VertexBufferLayout::new(
            size_of::<[f32; 4]>() as u64,
            VertexStepMode::Vertex,
            vec![VertexAttribute {
                format: VertexFormat::Float32x4,
                offset: 0,
                shader_location: 0,
            }],
        );
        gpu.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("acacia.selection_outline.mask"),
            layout: Some(&self.mask_pipeline_layout),
            vertex: VertexState {
                module: &self.module,
                entry_point: Some("vs_mask"),
                buffers: &[vertex_layout],
                compilation_options: PipelineCompilationOptions::default(),
            },
            fragment: Some(FragmentState {
                module: &self.module,
                entry_point: Some(if key.hidden {
                    "fs_mask_hidden"
                } else {
                    "fs_mask_visible"
                }),
                targets: &[Some(ColorTargetState {
                    format: MASK_FORMAT,
                    blend: Some(BlendState {
                        color: channel_max,
                        alpha: channel_max,
                    }),
                    write_mask: ColorWrites::ALL,
                })],
                compilation_options: PipelineCompilationOptions::default(),
            }),
            primitive: PrimitiveState {
                topology: PrimitiveTopology::TriangleList,
                ..Default::default()
            },
            depth_stencil,
            multisample: MultisampleState {
                count: key.sample_count,
                ..Default::default()
            },
            multiview_mask: None,
            cache: None,
        })
    }

    fn outline_pipeline(&self, gpu: &GpuDevice, format: TextureFormat) -> Result<RenderPipeline, GpuError> {
        gpu.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("acacia.selection_outline.outline"),
            layout: Some(&self.outline_pipeline_layout),
            vertex: VertexState {
                module: &self.module,
                entry_point: Some("vs_outline"),
                buffers: &[],
                compilation_options: PipelineCompilationOptions::default(),
            },
            fragment: Some(FragmentState {
                module: &self.module,
                entry_point: Some("fs_outline"),
                targets: &[Some(ColorTargetState {
                    format,
                    blend: Some(BlendState::ALPHA_BLENDING),
                    write_mask: ColorWrites::ALL,
                })],
                compilation_options: PipelineCompilationOptions::default(),
            }),
            primitive: PrimitiveState {
                topology: PrimitiveTopology::TriangleList,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        })
    }
}

fn uniform_entry(binding: u32, visibility: ShaderStages) -> BindGroupLayoutEntry {
    BindGroupLayoutEntry {
        binding,
        visibility,
        ty: BindingType::Buffer {
            ty: BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

/// Build the outline's GPU state once a device and the shader library are
/// there.
pub fn prepare_selection_outline_gpu(world: &mut World) {
    if world.get_resource::<SelectionOutlineGpu>().is_some() {
        return;
    }
    let outline = {
        let Some(gpu) = world.get_resource::<GpuDevice>() else {
            return;
        };
        let Some(shaders) = world.get_resource::<ShaderVariantCache>() else {
            return;
        };
        let library = shaders.library();
        let Ok(package) = library.package(&VariantKey::new(SELECTION_OUTLINE_SHADER, BTreeSet::new())) else {
            return;
        };
        let Ok(outline) = SelectionOutlineGpu::new(&gpu, package) else {
            return;
        };
        outline
    };
    world.insert_resource(outline);
}

/// Rings the shapes of [`SelectionOutline`] over the frame: a mask pass
/// depth-tested against the scene, then a full-screen pass onto
/// [`FRAME_TARGET_GRAPH_OUTPUT`].
pub struct AcaciaSelectionOutlineFeature;

impl AcaciaRenderFeature for AcaciaSelectionOutlineFeature {
    fn in_capture(&self) -> bool {
        false
    }

    fn id(&self) -> &'static str {
        "acacia::selection_outline"
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(RenderPassEvent::AfterComposite)
    }

    fn order(&self) -> i32 {
        0
    }

    fn name(&self) -> &str {
        "Selection Outline"
    }

    fn description(&self) -> &str {
        "The editor's ring around the selected and hovered shapes"
    }

    fn add_passes(&self, graph: &mut RenderGraph, ctx: &RenderGraphContext<'_>) {
        crate::engine::with_rhi_and_world(graph, ctx, |graph, world| {
            let Some(outline) = world.get_resource::<SelectionOutline>() else {
                return;
            };
            let vertices = outline.mask_vertices();
            if vertices.is_empty() || !graph.has_resource(FRAME_TARGET_GRAPH_OUTPUT) {
                return;
            }
            let Some(view) = world.get_resource::<CurrentRenderView>() else {
                return;
            };
            let view_projection = graph
                .output_view_projection(view.unjittered_view_projection)
                .to_cols_array_2d();
            let depth_format = (view.space == RenderViewSpace::World3D && graph.has_resource(DEPTH)).then(|| {
                world
                    .get_resource::<RenderTargetSettings>()
                    .map(|settings| *settings)
                    .unwrap_or_default()
                    .depth_format
            });
            let sample_count = if depth_format.is_some() {
                graph.sample_count()
            } else {
                1
            };
            let rect = graph.native_output_rect();
            let style = outline.style;

            graph.add_pass("selection_outline_mask", |builder| {
                builder.write_color_with_clear(SELECTION_OUTLINE_MASK, MASK_FORMAT, Color::TRANSPARENT);
                if depth_format.is_some() {
                    builder.read_depth(DEPTH);
                }
                builder.set_execute_with_world(move |context, world, resources| {
                    let Some(gpu_outline) = world.get_resource::<SelectionOutlineGpu>() else {
                        return;
                    };
                    gpu_outline.draw_mask(
                        context.pass(),
                        resources.gpu,
                        view_projection,
                        &vertices,
                        sample_count,
                        depth_format,
                    );
                });
            });

            graph.add_pass("selection_outline", |builder| {
                let mask_id = builder.read(SELECTION_OUTLINE_MASK);
                let target_id = builder.write_to(FRAME_TARGET_GRAPH_OUTPUT);
                builder.set_execute_with_world(move |context, world, resources| {
                    let Some(gpu_outline) = world.get_resource::<SelectionOutlineGpu>() else {
                        return;
                    };
                    let Some(mask) = texture_view(resources, mask_id) else {
                        return;
                    };
                    let Some(format) = texture_format(resources, target_id) else {
                        return;
                    };
                    let uniform = outline_uniform(style, rect, format);
                    let pass = context.pass();
                    pass.set_viewport(rect.0 as f32, rect.1 as f32, rect.2 as f32, rect.3 as f32, 0.0, 1.0);
                    pass.set_scissor_rect(rect.0, rect.1, rect.2, rect.3);
                    gpu_outline.draw_outline(pass, resources.gpu, format, &uniform, mask);
                });
            });
        });
    }
}

impl NativeRenderFeature for AcaciaSelectionOutlineFeature {
    fn requires(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color(FRAME_TARGET_GRAPH_OUTPUT.into())]
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color(FRAME_TARGET_GRAPH_OUTPUT.into())]
    }
}

fn outline_color(srgb: [f32; 4], target_format: TextureFormat) -> [f32; 4] {
    if target_format.is_srgb() {
        acacia_core::engine::color(srgb[0], srgb[1], srgb[2], srgb[3])
            .to_linear()
            .to_array()
    } else {
        srgb
    }
}

fn outline_uniform(style: OutlineStyle, rect: (u32, u32, u32, u32), target_format: TextureFormat) -> OutlineUniform {
    OutlineUniform {
        active: outline_color(style.active, target_format),
        selected: outline_color(style.selected, target_format),
        hovered: outline_color(style.hovered, target_format),
        params: [style.hidden_opacity, style.selection_width, style.hover_width, 0.0],
        rect: [rect.0 as f32, rect.1 as f32, rect.2 as f32, rect.3 as f32],
    }
}

fn texture_view<'r>(resources: &'r RenderResources<'_>, id: VirtualResourceId) -> Option<&'r TextureView> {
    let handle = resources.allocations.texture_handle(id)?;
    resources.textures.view(handle).ok()
}

fn texture_format(resources: &RenderResources<'_>, id: VirtualResourceId) -> Option<TextureFormat> {
    let handle = resources.allocations.texture_handle(id)?;
    resources.textures.format(handle).ok()
}

#[cfg(test)]
#[path = "../tests/immediate/outline.rs"]
mod tests;
