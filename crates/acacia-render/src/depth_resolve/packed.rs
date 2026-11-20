use super::*;
use crate::resource::PackedColorKind;

pub(super) const SHADER: &str = "packed_color_resolve";
pub(super) const DEFINES: [&str; 4] = ["ALBEDO", "NORMAL", "METALLIC_ROUGHNESS", "NORMAL_FLOAT"];

pub(super) struct PackedResolveGpu {
    shaders: [ResolveShader; 4],
    pipelines: Mutex<HashMap<(usize, TextureFormat), RenderPipeline>>,
}

impl PackedResolveGpu {
    fn index(kind: PackedColorKind, normal: bool) -> usize {
        match (kind, normal) {
            (PackedColorKind::Albedo, _) => 0,
            (PackedColorKind::Normal, false) => 1,
            (PackedColorKind::MetallicRoughness, _) => 2,
            (PackedColorKind::Normal, true) => 3,
        }
    }

    pub(super) fn new(
        gpu: &GpuDevice,
        library: &acacia_shader::ShaderLibrary,
    ) -> Result<Self, GpuError> {
        let shader = |define: &str| -> Result<ResolveShader, GpuError> {
            let package = library
                .package(&VariantKey::new(
                    SHADER,
                    [define.to_owned()].into_iter().collect(),
                ))
                .map_err(|error| GpuError::Command(error.to_string()))?;
            let mut resolved =
                ResolveShader::new(gpu, package, Some(TextureSampleType::Uint), false)?;
            if define == "NORMAL_FLOAT" {
                let texture = |binding, sample_type| BindGroupLayoutEntry {
                    binding,
                    visibility: ShaderStages::FRAGMENT,
                    ty: BindingType::Texture {
                        sample_type,
                        view_dimension: TextureViewDimension::D2,
                        multisampled: true,
                    },
                    count: None,
                };
                resolved.bind_group_layout =
                    gpu.create_bind_group_layout(&BindGroupLayoutDescriptor {
                        label: Some("packed_normal_resolve"),
                        entries: &[
                            texture(0, TextureSampleType::Depth),
                            texture(1, TextureSampleType::Uint),
                            texture(2, TextureSampleType::Float { filterable: false }),
                        ],
                    })?;
                resolved.pipeline_layout =
                    gpu.create_pipeline_layout(&PipelineLayoutDescriptor {
                        label: Some("packed_normal_resolve"),
                        bind_group_layouts: &[Some(&resolved.bind_group_layout)],
                        immediate_size: 0,
                    })?;
            }
            Ok(resolved)
        };
        Ok(Self {
            shaders: [
                shader(DEFINES[0])?,
                shader(DEFINES[1])?,
                shader(DEFINES[2])?,
                shader(DEFINES[3])?,
            ],
            pipelines: Mutex::new(HashMap::new()),
        })
    }

    pub(super) fn pipeline(
        &self,
        gpu: &GpuDevice,
        format: TextureFormat,
        kind: PackedColorKind,
        normal: bool,
    ) -> Result<RenderPipeline, GpuError> {
        let index = Self::index(kind, normal);
        let shader = &self.shaders[index];
        let pipeline = {
            let mut pipelines = self.pipelines.lock().unwrap();
            if let Some(pipeline) = pipelines.get(&(index, format)) {
                pipeline.clone()
            } else {
                let pipeline = gpu.create_render_pipeline(&RenderPipelineDescriptor {
                    label: Some("packed_color_resolve"),
                    layout: Some(&shader.pipeline_layout),
                    vertex: VertexState {
                        module: &shader.shader,
                        entry_point: Some("vs_main"),
                        buffers: &[],
                        compilation_options: Default::default(),
                    },
                    fragment: Some(FragmentState {
                        module: &shader.shader,
                        entry_point: Some("fs_main"),
                        targets: &[Some(ColorTargetState {
                            format,
                            blend: None,
                            write_mask: ColorWrites::ALL,
                        })],
                        compilation_options: Default::default(),
                    }),
                    primitive: PrimitiveState::default(),
                    depth_stencil: None,
                    multisample: MultisampleState::default(),
                    multiview_mask: None,
                    cache: None,
                })?;
                pipelines.insert((index, format), pipeline.clone());
                pipeline
            }
        };
        Ok(pipeline)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn record(
        &self,
        gpu: &GpuDevice,
        encoder: &mut CommandEncoder,
        depth: &Texture,
        source: &Texture,
        target: &Texture,
        format: TextureFormat,
        kind: PackedColorKind,
        normal: Option<&Texture>,
        layers: u32,
    ) -> Result<(), GpuError> {
        let pipeline = self.pipeline(gpu, format, kind, normal.is_some())?;
        let index = Self::index(kind, normal.is_some());
        let shader = &self.shaders[index];
        for layer in 0..layers {
            let view = |texture: &Texture, aspect| {
                texture.create_view(&TextureViewDescriptor {
                    dimension: Some(TextureViewDimension::D2),
                    aspect,
                    base_array_layer: layer,
                    array_layer_count: Some(1),
                    ..Default::default()
                })
            };
            let depth = view(depth, TextureAspect::DepthOnly);
            let source = view(source, TextureAspect::All);
            let target = view(target, TextureAspect::All);
            let normal = normal.map(|normal| view(normal, TextureAspect::All));
            let mut entries = vec![
                BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::TextureView(&depth),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::TextureView(&source),
                },
            ];
            if let Some(normal) = &normal {
                entries.push(BindGroupEntry {
                    binding: 2,
                    resource: BindingResource::TextureView(normal),
                });
            }
            let group = gpu.create_bind_group(&BindGroupDescriptor {
                label: Some("packed_color_resolve"),
                layout: &shader.bind_group_layout,
                entries: &entries,
            })?;
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: Some("packed_color_resolve"),
                color_attachments: &[Some(RenderPassColorAttachment {
                    view: &target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: Operations {
                        load: LoadOp::Clear(Color::TRANSPARENT),
                        store: StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                ..Default::default()
            });
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.draw(0..3, 0..1);
        }
        Ok(())
    }
}
