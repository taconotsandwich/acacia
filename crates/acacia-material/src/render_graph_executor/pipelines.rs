use super::*;

impl MaterialRenderGraphExecutor {
    pub fn new() -> Self {
        Self {
            cache: Mutex::new(MaterialExecutorCache::default()),
            filter_cell: FilterGpuCell::new(),
            blit_slot: FilterUniformSlot::new("render_graph_material_blit"),
        }
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "internal pipeline cache lookup receives validated material and target parameters"
    )]
    pub(super) fn resolve_authored_pipeline(
        &self,
        world: &World,
        res: &RenderResources<'_>,
        asset: &AuthoredMaterialAsset,
        pass_index: u32,
        pass_desc: &MaterialPass,
        material_layout_id: GpuBindGroupLayoutId,
        fullscreen: bool,
        target: TargetFormats,
        topology: PrimitiveTopology,
        override_state: Option<RenderStateBlock>,
    ) -> Option<RenderPipeline> {
        let key = AuthoredPipelineKey {
            device: res.gpu.id(),
            shader_id: asset.shader_id(),
            descriptor_digest: asset.shader.descriptor_digest,
            pass_index,
            fullscreen,
            target,
            topology,
            state: StateOverrideKey::from_block(override_state),
        };
        {
            let guard = self.cache.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(existing) = guard.authored_pipelines.get(&key) {
                return Some(existing.clone());
            }
        }

        let lit_pipeline = world.get_resource::<LitPipelineRes>()?;
        let shader_cache = world.get_resource::<ShaderVariantCache>()?;
        let shader_package = shader_cache
            .library()
            .package(acacia_shader::engine::shader_key(&asset.shader_asset))
            .ok()?;
        let shader_module = res
            .gpu
            .create_shader_module(&ShaderModuleDescriptor {
                label: Some("render_graph_authored_shader"),
                package: shader_package,
            })
            .ok()?;

        let camera_layout = res.bind_groups.get_layout(lit_pipeline.camera_bg_layout).ok()?;
        let scene_layout = res.bind_groups.get_layout(lit_pipeline.lighting.lights).ok()?;
        let model_layout = res.bind_groups.get_layout(lit_pipeline.model_bg_layout).ok()?;
        let material_layout = res.bind_groups.get_layout(material_layout_id).ok()?;

        let pipeline_layout = crate::binding_layouts::GeometryLayouts {
            camera: camera_layout,
            scene: scene_layout,
            model: model_layout,
            material: material_layout,
        }
        .create(res.gpu, "render_graph_authored_pipeline_layout")
        .ok()?;

        let write_mask = match override_state.and_then(|s| s.color_write()) {
            Some(false) => ColorWrites::empty(),
            _ => ColorWrites::ALL,
        };
        let color_targets_storage = target.color.map(|format| {
            Some(ColorTargetState {
                format,
                blend: blend_state(pass_desc.blend),
                write_mask,
            })
        });
        let color_targets: &[Option<ColorTargetState>] = match &color_targets_storage {
            Some(target_state) => std::slice::from_ref(target_state),
            None => &[],
        };
        let fragment = pass_desc.fragment_entry.as_deref().map(|entry| FragmentState {
            module: &shader_module,
            entry_point: Some(entry),
            targets: color_targets,
            compilation_options: PipelineCompilationOptions::default(),
        });

        let vertex_layout = SurfaceVertex::layout();
        let vertex_buffers: &[acacia_rhi::VertexBufferLayout] = if fullscreen {
            &[]
        } else {
            std::slice::from_ref(&vertex_layout)
        };
        let cull = if fullscreen {
            None
        } else {
            match override_state.and_then(|s| s.double_sided()) {
                Some(true) => None,
                Some(false) => Some(Face::Back),
                None => cull_mode(pass_desc.cull),
            }
        };
        let depth_stencil = if fullscreen {
            None
        } else {
            target.depth.map(|format| {
                let depth_test_enabled = override_state.and_then(|s| s.depth_test()).unwrap_or(true);
                let depth_compare = if depth_test_enabled {
                    pass_desc.depth_compare
                } else {
                    CompareFunction::Always
                };
                let depth_write_enabled = override_state
                    .and_then(|s| s.depth_write())
                    .unwrap_or(pass_desc.depth_write);
                DepthStencilState {
                    format,
                    depth_write_enabled: Some(depth_write_enabled),
                    depth_compare: Some(depth_compare),
                    stencil: StencilState::default(),
                    bias: DepthBiasState {
                        constant: override_state.and_then(|s| s.depth_bias()).unwrap_or(0),
                        slope_scale: override_state.and_then(|s| s.depth_bias_slope_scale()).unwrap_or(0.0),
                        clamp: 0.0,
                    },
                }
            })
        };

        let label = format!("render_graph_authored_{}", pass_desc.name);
        let pipeline = res
            .gpu
            .create_render_pipeline(&RenderPipelineDescriptor {
                label: Some(&label),
                layout: Some(&pipeline_layout),
                vertex: VertexState {
                    module: &shader_module,
                    entry_point: Some(&pass_desc.vertex_entry),
                    buffers: vertex_buffers,
                    compilation_options: PipelineCompilationOptions::default(),
                },
                fragment,
                primitive: PrimitiveState {
                    topology: if fullscreen {
                        RhiPrimitiveTopology::TriangleList
                    } else {
                        primitive_topology_to_rhi(topology)
                    },
                    front_face: if fullscreen {
                        FrontFace::Ccw
                    } else {
                        pass_desc.front_face
                    },
                    cull_mode: cull,
                    ..Default::default()
                },
                depth_stencil,
                multisample: MultisampleState {
                    count: target.sample_count.max(1),
                    ..Default::default()
                },
                multiview_mask: None,
                cache: None,
            })
            .ok()?;

        let mut guard = self.cache.lock().unwrap_or_else(PoisonError::into_inner);
        guard.authored_pipelines.insert(key, pipeline.clone());
        Some(pipeline)
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "internal pipeline cache lookup receives validated material and target parameters"
    )]
    pub(super) fn resolve_builtin_pipeline(
        &self,
        world: &World,
        res: &RenderResources<'_>,
        kind: MaterialPipelineKind,
        shader: &crate::draw::DrawShader,
        alpha_mode: AlphaMode,
        double_sided: bool,
        target: TargetFormats,
        topology: PrimitiveTopology,
        override_state: Option<RenderStateBlock>,
    ) -> Option<RenderPipeline> {
        let alpha_blend = matches!(alpha_mode, AlphaMode::Blend);
        let effective_double_sided = override_state.and_then(|s| s.double_sided()).unwrap_or(double_sided);
        let has_override = override_state.is_some();

        if !has_override
            && topology == PrimitiveTopology::TriangleList
            && let Some(pipeline) =
                try_default_builtin_pipeline(world, kind, shader, alpha_mode, effective_double_sided, target)
        {
            return Some(pipeline);
        }
        // An authored surface's program is built for the scene target alone, so
        // another target or a state override draws nothing rather than the
        // built-in shader over the wrong material layout.
        if *shader != crate::draw::DrawShader::Builtin {
            return None;
        }

        let key = BuiltinPipelineKey {
            device: res.gpu.id(),
            kind,
            alpha_blend,
            double_sided: effective_double_sided,
            target,
            topology,
            state: StateOverrideKey::from_block(override_state),
        };
        {
            let guard = self.cache.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(existing) = guard.builtin_pipelines.get(&key) {
                return Some(existing.clone());
            }
        }

        let package_name = match kind {
            MaterialPipelineKind::Unlit => "unlit_forward",
            MaterialPipelineKind::Lit => "lit_forward",
            MaterialPipelineKind::Stylized => "stylized_forward",
            MaterialPipelineKind::Pbr => return None,
        };
        let shader_module = {
            let mut guard = self.cache.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(module) = guard.builtin_modules.get(&(res.gpu.id(), kind)) {
                module.clone()
            } else {
                let shader_cache = world.get_resource::<ShaderVariantCache>()?;
                let package = crate::shader_package::fixed(shader_cache.library(), package_name).ok()?;
                let module = res
                    .gpu
                    .create_shader_module(&ShaderModuleDescriptor {
                        label: Some(package_name),
                        package: &package,
                    })
                    .ok()?;
                guard.builtin_modules.insert((res.gpu.id(), kind), module.clone());
                module
            }
        };

        let unlit_res = world.get_resource::<UnlitPipelineRes>()?;
        let lit_res = world.get_resource::<LitPipelineRes>()?;
        let default_materials = world.get_resource::<DefaultMaterialBindGroups>()?;
        let camera_layout = res.bind_groups.get_layout(lit_res.camera_bg_layout).ok()?;
        let model_layout = res.bind_groups.get_layout(lit_res.model_bg_layout).ok()?;
        let empty_layout;
        let scene_layout = if kind == MaterialPipelineKind::Unlit {
            empty_layout = res
                .gpu
                .create_bind_group_layout(
                    &acacia_rhi::BindGroupLayoutDescriptor::new(Vec::new()).with_label("render_graph_empty"),
                )
                .ok()?;
            &empty_layout
        } else {
            res.bind_groups.get_layout(lit_res.lighting.lights).ok()?
        };
        let material_layout_id = match kind {
            MaterialPipelineKind::Unlit => unlit_res.material_bg_layout,
            MaterialPipelineKind::Lit => lit_res.material_bg_layout,
            MaterialPipelineKind::Stylized => default_materials.stylized_layout,
            MaterialPipelineKind::Pbr => return None,
        };
        let material_layout = res.bind_groups.get_layout(material_layout_id).ok()?;
        let pipeline_layout = crate::binding_layouts::GeometryLayouts {
            camera: camera_layout,
            scene: scene_layout,
            model: model_layout,
            material: material_layout,
        }
        .create(res.gpu, "render_graph_builtin_pipeline_layout")
        .ok()?;

        let write_mask = match override_state.and_then(|s| s.color_write()) {
            Some(false) => ColorWrites::empty(),
            _ => ColorWrites::ALL,
        };
        let color_target = target.color.map(|format| {
            Some(ColorTargetState {
                format,
                blend: alpha_blend.then_some(BlendState::ALPHA_BLENDING),
                write_mask,
            })
        });
        let color_targets: &[Option<ColorTargetState>] = match &color_target {
            Some(state) => std::slice::from_ref(state),
            None => &[],
        };
        let vertex_layout = SurfaceVertex::layout();
        let depth_stencil = target.depth.map(|format| {
            let depth_test_enabled = override_state.and_then(|s| s.depth_test()).unwrap_or(true);
            let depth_write_enabled = override_state.and_then(|s| s.depth_write()).unwrap_or(!alpha_blend);
            DepthStencilState {
                format,
                depth_write_enabled: Some(depth_write_enabled),
                depth_compare: Some(if depth_test_enabled {
                    CompareFunction::Less
                } else {
                    CompareFunction::Always
                }),
                stencil: StencilState::default(),
                bias: DepthBiasState {
                    constant: override_state.and_then(|s| s.depth_bias()).unwrap_or(0),
                    slope_scale: override_state.and_then(|s| s.depth_bias_slope_scale()).unwrap_or(0.0),
                    clamp: 0.0,
                },
            }
        });
        let cull = if effective_double_sided || kind == MaterialPipelineKind::Stylized {
            None
        } else {
            Some(Face::Back)
        };

        let pipeline = res
            .gpu
            .create_render_pipeline(&RenderPipelineDescriptor {
                label: Some("render_graph_builtin_override"),
                layout: Some(&pipeline_layout),
                vertex: VertexState {
                    module: &shader_module,
                    entry_point: Some("vs_main"),
                    buffers: std::slice::from_ref(&vertex_layout),
                    compilation_options: PipelineCompilationOptions::default(),
                },
                fragment: Some(FragmentState {
                    module: &shader_module,
                    entry_point: Some("fs_main"),
                    targets: color_targets,
                    compilation_options: PipelineCompilationOptions::default(),
                }),
                primitive: PrimitiveState {
                    topology: primitive_topology_to_rhi(topology),
                    front_face: FrontFace::Ccw,
                    cull_mode: cull,
                    ..Default::default()
                },
                depth_stencil,
                multisample: MultisampleState {
                    count: target.sample_count.max(1),
                    ..Default::default()
                },
                multiview_mask: None,
                cache: None,
            })
            .ok()?;

        let mut guard = self.cache.lock().unwrap_or_else(PoisonError::into_inner);
        guard.builtin_pipelines.insert(key, pipeline.clone());
        Some(pipeline)
    }
}
