use std::any::Any;
use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use acacia_core::{AssetId, Color, CompareFunction, FrontFace, MaterialPipelineKind};
use acacia_ecs::World;
use acacia_gpu::api::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindingResource, Buffer, BufferBinding, BufferInitDescriptor,
    FragmentState, PipelineCompilationOptions, RenderPipeline, RenderPipelineDescriptor, ShaderModule,
    ShaderModuleDescriptor, TextureView, VertexState,
};
use acacia_gpu::{GpuBindGroupLayoutId, GpuBufferId, GpuDevice, GpuDeviceId, GpuError};
use acacia_loader::AssetServer;
use acacia_mesh::{Mesh, SurfaceVertex};
use acacia_render::engine::{
    PassBuilder, PassGlobals, RenderGraphBlitInvocation, RenderGraphDrawMeshInvocation,
    RenderGraphMaterialExecutorBackend, RenderGraphRendererListInvocation, RenderPassContext, RenderResources,
    primitive_topology_to_rhi,
};
use acacia_render::filters::{
    ColorMatrixAlphaMode, ColorMatrixSpec, FilterGpu, FilterGpuCell, FilterRegion, FilterUniformSlot,
    record_color_matrix,
};
use acacia_render::material::{MaterialPass, MaterialPassTag, MaterialPropertyKind};
use acacia_render::{PrimitiveTopology, RenderSortCriteria, RenderStateBlock, RenderTargetSettings, RendererListDesc};
use acacia_render3d::{InstanceData, InstanceTable, MaterialId, MeshGpuStore};
use acacia_rhi::{
    BlendState, BufferUsages, ColorTargetState, ColorWrites, DepthBiasState, DepthStencilState, Face, IndexFormat,
    MultisampleState, PrimitiveState, PrimitiveTopology as RhiPrimitiveTopology, StencilState,
    TextureFormat as RhiTextureFormat,
};
use acacia_shader::ShaderVariantCache;
use bytemuck::Zeroable;
use glam::{Mat4, Vec3};

use crate::camera_uniforms::{CameraUniformBuffer, CameraUniforms};
use crate::draw::{AuthoredDrawCommand, DefaultMaterialBindGroups, DrawCommand, DrawLists, MaterialBindGroupStore};
use crate::features::AcaciaOpaqueFeature;
use crate::lighting_group::{LightingInputs, LightingVariant};
use crate::lit::{LitMaterial, LitPipelineRes};
use crate::material::{AlphaMode, MaterialPassMask, MaterialStore};
use crate::opaque_batches::draw::{CompactBufferIds, declare_opaque_batch_reads};
use crate::project_material::{
    AuthoredMaterialAsset, AuthoredMaterialGpuStore, AuthoredMaterialStore, blend_state, cull_mode,
};
use crate::stylized::{StylizedMaterial, StylizedPipelineRes};
use crate::unlit::{UnlitMaterial, UnlitPipelineRes};

struct PreparedRendererList {
    lighting: LightingInputs,
    batch_buffers: Option<CompactBufferIds>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct StateOverrideKey {
    depth_test: Option<bool>,
    depth_write: Option<bool>,
    double_sided: Option<bool>,
    color_write: Option<bool>,
    depth_bias: Option<i32>,
    depth_bias_slope_bits: Option<u32>,
}

impl StateOverrideKey {
    fn from_block(block: Option<RenderStateBlock>) -> Self {
        match block {
            Some(state) => Self {
                depth_test: state.depth_test(),
                depth_write: state.depth_write(),
                double_sided: state.double_sided(),
                color_write: state.color_write(),
                depth_bias: state.depth_bias(),
                depth_bias_slope_bits: state.depth_bias_slope_scale().map(f32::to_bits),
            },
            None => Self {
                depth_test: None,
                depth_write: None,
                double_sided: None,
                color_write: None,
                depth_bias: None,
                depth_bias_slope_bits: None,
            },
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct TargetFormats {
    color: Option<RhiTextureFormat>,
    depth: Option<RhiTextureFormat>,
    sample_count: u32,
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct AuthoredPipelineKey {
    device: GpuDeviceId,
    shader_id: AssetId,
    descriptor_digest: [u8; 32],
    pass_index: u32,
    fullscreen: bool,
    target: TargetFormats,
    topology: PrimitiveTopology,
    state: StateOverrideKey,
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct BuiltinPipelineKey {
    device: GpuDeviceId,
    kind: MaterialPipelineKind,
    alpha_blend: bool,
    double_sided: bool,
    target: TargetFormats,
    topology: PrimitiveTopology,
    state: StateOverrideKey,
}

#[derive(Default)]
struct MaterialExecutorCache {
    authored_pipelines: HashMap<AuthoredPipelineKey, RenderPipeline>,
    builtin_pipelines: HashMap<BuiltinPipelineKey, RenderPipeline>,
    builtin_modules: HashMap<(GpuDeviceId, MaterialPipelineKind), ShaderModule>,
}

/// Native `acacia-material` backend for [`acacia_render::RenderGraph`] material
/// blits, renderer lists, and single-mesh draws.
pub struct MaterialRenderGraphExecutor {
    cache: Mutex<MaterialExecutorCache>,
    filter_cell: FilterGpuCell,
    blit_slot: FilterUniformSlot,
}

impl Default for MaterialRenderGraphExecutor {
    fn default() -> Self {
        Self::new()
    }
}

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
    fn resolve_authored_pipeline(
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
        let shader_package = shader_cache.library().package(asset.shader_asset.key()).ok()?;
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
    fn resolve_builtin_pipeline(
        &self,
        world: &World,
        res: &RenderResources<'_>,
        kind: MaterialPipelineKind,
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
                try_default_builtin_pipeline(world, kind, alpha_mode, effective_double_sided, target)
        {
            return Some(pipeline);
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

impl RenderGraphMaterialExecutorBackend for MaterialRenderGraphExecutor {
    fn prepare_renderer_list(
        &self,
        builder: &mut PassBuilder<'_>,
        desc: &RendererListDesc,
    ) -> Option<Box<dyn Any + Send + Sync>> {
        acacia_render3d::depend_on_skinned_deformation(builder);
        let lighting = LightingInputs::read(builder);
        let batch_buffers = if is_default_opaque_list(desc) {
            declare_opaque_batch_reads(builder)
        } else {
            None
        };
        Some(Box::new(PreparedRendererList {
            lighting,
            batch_buffers,
        }))
    }

    fn draw_renderer_list(
        &self,
        ctx: &mut RenderPassContext<'_>,
        world: &World,
        res: &RenderResources<'_>,
        invocation: &RenderGraphRendererListInvocation<'_>,
        prepared: Option<&(dyn Any + Send + Sync)>,
    ) {
        let prepared = prepared.and_then(|any| any.downcast_ref::<PreparedRendererList>());
        let target = resolve_target_formats(world, res, invocation.color_targets, invocation.depth_target);

        if is_default_opaque_list(invocation.desc)
            && invocation.globals.is_empty()
            && invocation.keywords.is_empty()
            && matches_default_hdr_target(world, target)
            && let Some(prepared) = prepared
        {
            AcaciaOpaqueFeature::execute_unlit_forward_draws(
                ctx,
                world,
                res,
                &prepared.lighting,
                prepared.batch_buffers,
            );
            return;
        }

        let Some(draw_lists) = world.get_resource::<DrawLists>() else {
            return;
        };
        let Some(camera_ub) = world.get_resource::<CameraUniformBuffer>() else {
            return;
        };
        let Some(table_bg) = crate::pbr_features::instance_table_group(world, res) else {
            return;
        };
        let instance_table = world.get_resource::<InstanceTable>();
        let Some((camera_bg, camera_pos)) = resolve_camera_bind_group(
            res,
            &camera_ub,
            invocation.desc.view_matrix(),
            invocation.desc.projection_matrix(),
        ) else {
            return;
        };
        let default_lighting = LightingInputs::default();
        let lighting = prepared.map_or(&default_lighting, |p| &p.lighting);
        let lit_light_bg = lighting.bind(world, res, LightingVariant::Lights);

        if let Some(reference) = invocation.desc.override_state().and_then(|s| s.stencil_reference()) {
            ctx.pass().set_stencil_reference(reference);
        }

        let culling_mask = invocation.desc.culling_mask();
        let sort_criteria = invocation.desc.sort_criteria();
        let override_state = invocation.desc.override_state();
        let pass_tag = invocation.desc.pass_tag();

        if let Some(override_material) = invocation.desc.override_material() {
            let mut geometries: Vec<GeometryCandidate> = Vec::new();
            collect_override_candidates(
                &draw_lists,
                pass_tag,
                instance_table.as_deref(),
                culling_mask,
                &mut geometries,
            );
            sort_geometry_candidates(&mut geometries, sort_criteria, camera_pos);
            if geometries.is_empty() {
                return;
            }
            self.draw_candidates_with_override_material(
                ctx,
                world,
                res,
                &geometries,
                MaterialId(override_material),
                invocation.desc.override_material_pass_index(),
                override_state,
                target,
                &camera_bg,
                lit_light_bg.as_ref(),
                table_bg,
                invocation.globals,
            );
            return;
        }

        if *pass_tag == MaterialPassTag::OPAQUE {
            self.draw_builtin_list(
                ctx,
                world,
                res,
                &draw_lists.unlit,
                instance_table.as_deref(),
                culling_mask,
                sort_criteria,
                camera_pos,
                target,
                override_state,
                &camera_bg,
                lit_light_bg.as_ref(),
                table_bg,
                MaterialPassMask::FORWARD,
            );
            self.draw_builtin_list(
                ctx,
                world,
                res,
                &draw_lists.lit,
                instance_table.as_deref(),
                culling_mask,
                sort_criteria,
                camera_pos,
                target,
                override_state,
                &camera_bg,
                lit_light_bg.as_ref(),
                table_bg,
                MaterialPassMask::FORWARD,
            );
            self.draw_builtin_list(
                ctx,
                world,
                res,
                &draw_lists.stylized,
                instance_table.as_deref(),
                culling_mask,
                sort_criteria,
                camera_pos,
                target,
                override_state,
                &camera_bg,
                lit_light_bg.as_ref(),
                table_bg,
                MaterialPassMask::FORWARD,
            );
            self.draw_authored_list(
                ctx,
                world,
                res,
                &draw_lists.authored_opaque,
                pass_tag,
                instance_table.as_deref(),
                culling_mask,
                sort_criteria,
                camera_pos,
                target,
                override_state,
                &camera_bg,
                lit_light_bg.as_ref(),
                table_bg,
                invocation.globals,
            );
        } else if *pass_tag == MaterialPassTag::TRANSPARENT {
            self.draw_builtin_list(
                ctx,
                world,
                res,
                &draw_lists.transparent,
                instance_table.as_deref(),
                culling_mask,
                sort_criteria,
                camera_pos,
                target,
                override_state,
                &camera_bg,
                lit_light_bg.as_ref(),
                table_bg,
                MaterialPassMask::TRANSPARENT,
            );
            self.draw_authored_list(
                ctx,
                world,
                res,
                &draw_lists.authored_transparent,
                pass_tag,
                instance_table.as_deref(),
                culling_mask,
                sort_criteria,
                camera_pos,
                target,
                override_state,
                &camera_bg,
                lit_light_bg.as_ref(),
                table_bg,
                invocation.globals,
            );
        } else {
            self.draw_authored_list(
                ctx,
                world,
                res,
                &draw_lists.authored_custom,
                pass_tag,
                instance_table.as_deref(),
                culling_mask,
                sort_criteria,
                camera_pos,
                target,
                override_state,
                &camera_bg,
                lit_light_bg.as_ref(),
                table_bg,
                invocation.globals,
            );
        }
    }

    fn draw_mesh(
        &self,
        ctx: &mut RenderPassContext<'_>,
        world: &World,
        res: &RenderResources<'_>,
        invocation: &RenderGraphDrawMeshInvocation<'_>,
    ) {
        let desc = invocation.desc;
        if desc.submesh_index() != 0 {
            tracing::warn!(
                submesh_index = desc.submesh_index(),
                "draw_mesh: submesh index out of range (mesh has 1 submesh)"
            );
            return;
        }
        let Some((vertex_buf, index_buf, index_count)) = resolve_mesh_buffers(world, res, desc.mesh()) else {
            tracing::warn!(mesh = %desc.mesh(), "draw_mesh: mesh asset is not uploaded or loaded");
            return;
        };
        if index_count == 0 {
            return;
        }

        let Some(camera_ub) = world.get_resource::<CameraUniformBuffer>() else {
            return;
        };
        let Ok(camera_bg) = res.bind_groups.get_group(camera_ub.bind_group) else {
            return;
        };
        let Some(lit_res) = world.get_resource::<LitPipelineRes>() else {
            return;
        };
        let Ok(model_layout) = res.bind_groups.get_layout(lit_res.model_bg_layout) else {
            return;
        };
        let Some(instance_bg) =
            create_draw_mesh_instance_group(res.gpu, model_layout, desc.transform(), desc.instance_count())
        else {
            return;
        };
        let lighting = LightingInputs::default();
        let lit_light_bg = lighting.bind(world, res, LightingVariant::Lights);
        let target = resolve_target_formats(world, res, invocation.color_targets, invocation.depth_target);
        let material_id = MaterialId(desc.material());

        if let Some(authored_store) = world.get_resource::<AuthoredMaterialStore>()
            && let Some(asset) = authored_store.get(material_id)
        {
            let Some(authored_gpu) = world.get_resource::<AuthoredMaterialGpuStore>() else {
                return;
            };
            let Some((material_layout_id, _)) = authored_gpu.shader_gpu_info(material_id) else {
                return;
            };
            let Some(pass_desc) = asset.shader.passes.get(desc.pass_index() as usize) else {
                tracing::warn!(
                    pass_index = desc.pass_index(),
                    "draw_mesh: authored material pass index out of range"
                );
                return;
            };
            let Some(pipeline) = self.resolve_authored_pipeline(
                world,
                res,
                asset,
                desc.pass_index(),
                pass_desc,
                material_layout_id,
                false,
                target,
                desc.topology(),
                None,
            ) else {
                return;
            };
            let Some(light_bg) = lit_light_bg.as_ref() else {
                return;
            };
            let Some(mat_bg) = resolve_authored_bind_group(
                world,
                res,
                material_id,
                asset,
                material_layout_id,
                invocation.globals,
                None,
                None,
            ) else {
                return;
            };
            let pass = ctx.pass();
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, camera_bg, &[]);
            pass.set_bind_group(1, light_bg, &[]);
            pass.set_bind_group(2, &instance_bg, &[]);
            pass.set_bind_group(3, &mat_bg, &[]);
            pass.set_vertex_buffer(0, vertex_buf.slice(..));
            pass.set_index_buffer(index_buf.slice(..), IndexFormat::Uint32);
            pass.draw_indexed(0..index_count, 0, 0..desc.instance_count());
            return;
        }

        let Some(material_store) = world.get_resource::<MaterialStore>() else {
            return;
        };
        let Some(material) = material_store.material(material_id) else {
            tracing::warn!(material = %desc.material(), "draw_mesh: material not found");
            return;
        };
        let pass_info = material.pass_info();
        let Some(pipeline) = self.resolve_builtin_pipeline(
            world,
            res,
            pass_info.pipeline,
            pass_info.alpha_mode,
            material.double_sided(),
            target,
            desc.topology(),
            None,
        ) else {
            return;
        };
        let Some(mat_bg) = resolve_builtin_bind_group(world, res, material_id, material) else {
            return;
        };
        let Some(unlit_res) = world.get_resource::<UnlitPipelineRes>() else {
            return;
        };
        let scene_bg = if pass_info.pipeline == MaterialPipelineKind::Unlit {
            &unlit_res.empty_bg
        } else {
            let Some(light_bg) = lit_light_bg.as_ref() else {
                return;
            };
            light_bg
        };
        let pass = ctx.pass();
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, camera_bg, &[]);
        pass.set_bind_group(1, scene_bg, &[]);
        pass.set_bind_group(2, &instance_bg, &[]);
        pass.set_bind_group(3, &mat_bg, &[]);
        pass.set_vertex_buffer(0, vertex_buf.slice(..));
        pass.set_index_buffer(index_buf.slice(..), IndexFormat::Uint32);
        pass.draw_indexed(0..index_count, 0, 0..desc.instance_count());
    }

    fn draw_fullscreen_blit(
        &self,
        ctx: &mut RenderPassContext<'_>,
        world: &World,
        res: &RenderResources<'_>,
        invocation: &RenderGraphBlitInvocation<'_>,
    ) {
        let Some(source_handle) = res.allocations.texture_handle(invocation.source) else {
            return;
        };
        let Ok(source_view) = res.textures.view(source_handle) else {
            return;
        };
        let Some(dest_handle) = res.allocations.attachment_handle(invocation.destination) else {
            return;
        };
        let Ok(dest_texture) = res.textures.texture(dest_handle) else {
            return;
        };

        let material_id = MaterialId(invocation.material);
        if let Some(authored_store) = world.get_resource::<AuthoredMaterialStore>()
            && let Some(asset) = authored_store.get(material_id)
        {
            let Some(authored_gpu) = world.get_resource::<AuthoredMaterialGpuStore>() else {
                return;
            };
            let Some((material_layout_id, _)) = authored_gpu.shader_gpu_info(material_id) else {
                return;
            };
            let Some(pass_desc) = asset.shader.passes.get(invocation.pass_index as usize) else {
                tracing::warn!(
                    pass_index = invocation.pass_index,
                    "blit: authored material pass index out of range"
                );
                return;
            };
            let target = TargetFormats {
                color: Some(dest_texture.format()),
                depth: None,
                sample_count: dest_texture.sample_count(),
            };
            let Some(pipeline) = self.resolve_authored_pipeline(
                world,
                res,
                asset,
                invocation.pass_index,
                pass_desc,
                material_layout_id,
                true,
                target,
                PrimitiveTopology::TriangleList,
                None,
            ) else {
                return;
            };
            let Some(camera_ub) = world.get_resource::<CameraUniformBuffer>() else {
                return;
            };
            let Ok(camera_bg) = res.bind_groups.get_group(camera_ub.bind_group) else {
                return;
            };
            let lighting = LightingInputs::default();
            let Some(light_bg) = lighting.bind(world, res, LightingVariant::Lights) else {
                return;
            };
            let Some(lit_res) = world.get_resource::<LitPipelineRes>() else {
                return;
            };
            let Ok(model_layout) = res.bind_groups.get_layout(lit_res.model_bg_layout) else {
                return;
            };
            let Some(instance_bg) = create_draw_mesh_instance_group(res.gpu, model_layout, Mat4::IDENTITY, 1) else {
                return;
            };
            let Some(mat_bg) = resolve_authored_bind_group(
                world,
                res,
                material_id,
                asset,
                material_layout_id,
                invocation.globals,
                Some(source_view),
                Some(invocation.tint),
            ) else {
                return;
            };
            let pass = ctx.pass();
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, camera_bg, &[]);
            pass.set_bind_group(1, &light_bg, &[]);
            pass.set_bind_group(2, &instance_bg, &[]);
            pass.set_bind_group(3, &mat_bg, &[]);
            pass.draw(0..3, 0..1);
            return;
        }

        let tint = if let Some(store) = world.get_resource::<MaterialStore>()
            && let Some(unlit) = store.get::<UnlitMaterial>(material_id)
        {
            let base = unlit.base_color();
            Color::new(
                base.r * invocation.tint.r,
                base.g * invocation.tint.g,
                base.b * invocation.tint.b,
                base.a * invocation.tint.a,
            )
        } else {
            invocation.tint
        };
        let Some(shaders) = world.get_resource::<ShaderVariantCache>() else {
            return;
        };
        let Ok(filters) = FilterGpu::resolve(Some(world), &self.filter_cell, res.gpu, &shaders) else {
            return;
        };
        let spec = ColorMatrixSpec {
            rows: [
                [tint.r, 0.0, 0.0, 0.0],
                [0.0, tint.g, 0.0, 0.0],
                [0.0, 0.0, tint.b, 0.0],
            ],
            alpha_scale: tint.a,
            saturation: 1.0,
            alpha_mode: ColorMatrixAlphaMode::HdrStraight,
            region: FilterRegion::full(),
        };
        if let Err(error) = record_color_matrix(
            ctx,
            res.gpu,
            &filters,
            &self.blit_slot,
            dest_texture.format(),
            dest_texture.sample_count(),
            source_view,
            None,
            &spec,
        ) {
            tracing::warn!("material blit failed: {error}");
        }
    }
}

impl MaterialRenderGraphExecutor {
    #[expect(
        clippy::too_many_arguments,
        reason = "internal draw helper forwards validated renderer-list state"
    )]
    fn draw_builtin_list(
        &self,
        ctx: &mut RenderPassContext<'_>,
        world: &World,
        res: &RenderResources<'_>,
        commands: &[DrawCommand],
        instance_table: Option<&InstanceTable>,
        culling_mask: Option<u32>,
        sort_criteria: RenderSortCriteria,
        camera_pos: Vec3,
        target: TargetFormats,
        override_state: Option<RenderStateBlock>,
        camera_bg: &BindGroup,
        lit_light_bg: Option<&BindGroup>,
        table_bg: &BindGroup,
        required_pass: MaterialPassMask,
    ) {
        let mut indices: Vec<usize> = commands
            .iter()
            .enumerate()
            .filter(|(_, cmd)| matches_culling_mask(instance_table, cmd.slot, culling_mask))
            .map(|(idx, _)| idx)
            .collect();
        if indices.is_empty() {
            return;
        }
        sort_indices(&mut indices, sort_criteria, camera_pos, |idx| {
            (commands[idx].sort_key.0, commands[idx].bounds_center)
        });
        let Some(unlit_res) = world.get_resource::<UnlitPipelineRes>() else {
            return;
        };

        let pass = ctx.pass();
        for idx in indices {
            let cmd = &commands[idx];
            let Some(mat_bg_id) = cmd.material_bind_group_for(required_pass) else {
                continue;
            };
            let Ok(mat_bg) = res.bind_groups.get_group(mat_bg_id) else {
                continue;
            };
            let Some(pipeline) = self.resolve_builtin_pipeline(
                world,
                res,
                cmd.pipeline_kind,
                cmd.alpha_mode,
                cmd.double_sided,
                target,
                PrimitiveTopology::TriangleList,
                override_state,
            ) else {
                continue;
            };
            let scene_bg = if cmd.pipeline_kind == MaterialPipelineKind::Unlit {
                &unlit_res.empty_bg
            } else {
                let Some(light_bg) = lit_light_bg else {
                    continue;
                };
                light_bg
            };
            let Ok(vb) = res.buffers.get(cmd.vertex_buffer()) else {
                continue;
            };
            let Ok(ib) = res.buffers.get(cmd.gpu_mesh.index_buffer) else {
                continue;
            };
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, camera_bg, &[]);
            pass.set_bind_group(1, scene_bg, &[]);
            pass.set_bind_group(2, table_bg, &[]);
            pass.set_bind_group(3, mat_bg, &[]);
            pass.set_vertex_buffer(0, vb.slice(..));
            pass.set_index_buffer(ib.slice(..), IndexFormat::Uint32);
            pass.draw_indexed(0..cmd.gpu_mesh.index_count, 0, cmd.instance_range());
        }
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "internal draw helper forwards validated renderer-list state"
    )]
    fn draw_authored_list(
        &self,
        ctx: &mut RenderPassContext<'_>,
        world: &World,
        res: &RenderResources<'_>,
        commands: &[AuthoredDrawCommand],
        pass_tag: &MaterialPassTag,
        instance_table: Option<&InstanceTable>,
        culling_mask: Option<u32>,
        sort_criteria: RenderSortCriteria,
        camera_pos: Vec3,
        target: TargetFormats,
        override_state: Option<RenderStateBlock>,
        camera_bg: &BindGroup,
        lit_light_bg: Option<&BindGroup>,
        table_bg: &BindGroup,
        globals: &PassGlobals,
    ) {
        let Some(light_bg) = lit_light_bg else {
            return;
        };
        let Some(authored_store) = world.get_resource::<AuthoredMaterialStore>() else {
            return;
        };
        let Some(authored_gpu) = world.get_resource::<AuthoredMaterialGpuStore>() else {
            return;
        };

        let mut indices: Vec<usize> = commands
            .iter()
            .enumerate()
            .filter(|(_, cmd)| cmd.tag == *pass_tag && matches_culling_mask(instance_table, cmd.slot, culling_mask))
            .map(|(idx, _)| idx)
            .collect();
        if indices.is_empty() {
            return;
        }
        sort_indices(&mut indices, sort_criteria, camera_pos, |idx| {
            (commands[idx].sort_key.0, commands[idx].bounds_center)
        });

        let pass = ctx.pass();
        for idx in indices {
            let cmd = &commands[idx];
            let Some(asset) = authored_store.get(cmd.material_id) else {
                continue;
            };
            let Some((material_layout_id, _)) = authored_gpu.shader_gpu_info(cmd.material_id) else {
                continue;
            };
            let Some(mat_bg) = resolve_authored_bind_group(
                world,
                res,
                cmd.material_id,
                asset,
                material_layout_id,
                globals,
                None,
                None,
            ) else {
                continue;
            };
            let Ok(vb) = res.buffers.get(cmd.vertex_buffer()) else {
                continue;
            };
            let Ok(ib) = res.buffers.get(cmd.gpu_mesh.index_buffer) else {
                continue;
            };
            pass.set_bind_group(0, camera_bg, &[]);
            pass.set_bind_group(1, light_bg, &[]);
            pass.set_bind_group(2, table_bg, &[]);
            pass.set_bind_group(3, &mat_bg, &[]);
            pass.set_vertex_buffer(0, vb.slice(..));
            pass.set_index_buffer(ib.slice(..), IndexFormat::Uint32);
            for (pass_index, pass_desc) in asset.shader.passes.iter().enumerate() {
                if pass_desc.tag != *pass_tag {
                    continue;
                }
                let Some(pipeline) = self.resolve_authored_pipeline(
                    world,
                    res,
                    asset,
                    pass_index as u32,
                    pass_desc,
                    material_layout_id,
                    false,
                    target,
                    PrimitiveTopology::TriangleList,
                    override_state,
                ) else {
                    continue;
                };
                pass.set_pipeline(&pipeline);
                pass.draw_indexed(0..cmd.gpu_mesh.index_count, 0, cmd.instance_range());
            }
        }
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "internal override-material helper forwards validated renderer-list state"
    )]
    fn draw_candidates_with_override_material(
        &self,
        ctx: &mut RenderPassContext<'_>,
        world: &World,
        res: &RenderResources<'_>,
        candidates: &[GeometryCandidate],
        override_material: MaterialId,
        pass_index: u32,
        override_state: Option<RenderStateBlock>,
        target: TargetFormats,
        camera_bg: &BindGroup,
        lit_light_bg: Option<&BindGroup>,
        table_bg: &BindGroup,
        globals: &PassGlobals,
    ) {
        if let Some(authored_store) = world.get_resource::<AuthoredMaterialStore>()
            && let Some(asset) = authored_store.get(override_material)
        {
            let Some(light_bg) = lit_light_bg else {
                return;
            };
            let Some(authored_gpu) = world.get_resource::<AuthoredMaterialGpuStore>() else {
                return;
            };
            let Some((material_layout_id, _)) = authored_gpu.shader_gpu_info(override_material) else {
                return;
            };
            let Some(pass_desc) = asset.shader.passes.get(pass_index as usize) else {
                return;
            };
            let Some(pipeline) = self.resolve_authored_pipeline(
                world,
                res,
                asset,
                pass_index,
                pass_desc,
                material_layout_id,
                false,
                target,
                PrimitiveTopology::TriangleList,
                override_state,
            ) else {
                return;
            };
            let Some(mat_bg) = resolve_authored_bind_group(
                world,
                res,
                override_material,
                asset,
                material_layout_id,
                globals,
                None,
                None,
            ) else {
                return;
            };
            let pass = ctx.pass();
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, camera_bg, &[]);
            pass.set_bind_group(1, light_bg, &[]);
            pass.set_bind_group(2, table_bg, &[]);
            pass.set_bind_group(3, &mat_bg, &[]);
            for geom in candidates {
                let Ok(vb) = res.buffers.get(geom.vertex_buffer) else {
                    continue;
                };
                let Ok(ib) = res.buffers.get(geom.index_buffer) else {
                    continue;
                };
                pass.set_vertex_buffer(0, vb.slice(..));
                pass.set_index_buffer(ib.slice(..), IndexFormat::Uint32);
                pass.draw_indexed(0..geom.index_count, 0, geom.instance_range.clone());
            }
            return;
        }

        let Some(material_store) = world.get_resource::<MaterialStore>() else {
            return;
        };
        let Some(material) = material_store.material(override_material) else {
            return;
        };
        let pass_info = material.pass_info();
        let Some(pipeline) = self.resolve_builtin_pipeline(
            world,
            res,
            pass_info.pipeline,
            pass_info.alpha_mode,
            material.double_sided(),
            target,
            PrimitiveTopology::TriangleList,
            override_state,
        ) else {
            return;
        };
        let Some(mat_bg) = resolve_builtin_bind_group(world, res, override_material, material) else {
            return;
        };
        let Some(unlit_res) = world.get_resource::<UnlitPipelineRes>() else {
            return;
        };
        let scene_bg = if pass_info.pipeline == MaterialPipelineKind::Unlit {
            &unlit_res.empty_bg
        } else {
            let Some(light_bg) = lit_light_bg else {
                return;
            };
            light_bg
        };
        let pass = ctx.pass();
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, camera_bg, &[]);
        pass.set_bind_group(1, scene_bg, &[]);
        pass.set_bind_group(2, table_bg, &[]);
        pass.set_bind_group(3, &mat_bg, &[]);
        for geom in candidates {
            let Ok(vb) = res.buffers.get(geom.vertex_buffer) else {
                continue;
            };
            let Ok(ib) = res.buffers.get(geom.index_buffer) else {
                continue;
            };
            pass.set_vertex_buffer(0, vb.slice(..));
            pass.set_index_buffer(ib.slice(..), IndexFormat::Uint32);
            pass.draw_indexed(0..geom.index_count, 0, geom.instance_range.clone());
        }
    }
}

struct GeometryCandidate {
    vertex_buffer: GpuBufferId,
    index_buffer: GpuBufferId,
    index_count: u32,
    instance_range: std::ops::Range<u32>,
    sort_key: u64,
    bounds_center: Vec3,
}

fn is_default_opaque_list(desc: &RendererListDesc) -> bool {
    *desc.pass_tag() == MaterialPassTag::OPAQUE
        && desc.sort_criteria() == RenderSortCriteria::CommonOpaque
        && desc.culling_mask().is_none()
        && desc.override_material().is_none()
        && desc.override_state().is_none()
        && desc.view_matrix().is_none()
        && desc.projection_matrix().is_none()
}

fn resolve_target_formats(
    world: &World,
    res: &RenderResources<'_>,
    color_targets: &[acacia_render::VirtualResourceId],
    depth_target: Option<acacia_render::VirtualResourceId>,
) -> TargetFormats {
    let settings = world
        .get_resource::<RenderTargetSettings>()
        .map(|s| *s)
        .unwrap_or_default();
    let mut sample_count = settings.sample_count();
    let color = color_targets.first().and_then(|&id| {
        let handle = res.allocations.attachment_handle(id)?;
        let tex = res.textures.texture(handle).ok()?;
        sample_count = tex.sample_count();
        Some(tex.format())
    });
    let depth = depth_target.and_then(|id| {
        let handle = res.allocations.attachment_handle(id)?;
        let tex = res.textures.texture(handle).ok()?;
        if color.is_none() {
            sample_count = tex.sample_count();
        }
        Some(tex.format())
    });
    TargetFormats {
        color,
        depth,
        sample_count: sample_count.max(1),
    }
}

fn matches_default_hdr_target(world: &World, target: TargetFormats) -> bool {
    let Some(unlit) = world.get_resource::<UnlitPipelineRes>() else {
        return true;
    };
    target.color == Some(unlit.target.hdr_format)
        && target.depth == Some(unlit.target.depth_format)
        && target.sample_count == unlit.target.sample_count
}

fn try_default_builtin_pipeline(
    world: &World,
    kind: MaterialPipelineKind,
    alpha_mode: AlphaMode,
    double_sided: bool,
    target: TargetFormats,
) -> Option<RenderPipeline> {
    if !matches_default_hdr_target(world, target) {
        return None;
    }
    match kind {
        MaterialPipelineKind::Unlit => world
            .get_resource::<UnlitPipelineRes>()
            .and_then(|res| res.pipeline_for(alpha_mode, double_sided).ok()),
        MaterialPipelineKind::Lit => world
            .get_resource::<LitPipelineRes>()
            .and_then(|res| res.pipeline_for(alpha_mode).ok()),
        MaterialPipelineKind::Stylized => world
            .get_resource::<StylizedPipelineRes>()
            .and_then(|res| res.pipeline_for(alpha_mode).ok()),
        MaterialPipelineKind::Pbr => None,
    }
}

fn resolve_camera_bind_group(
    res: &RenderResources<'_>,
    camera_ub: &CameraUniformBuffer,
    view_override: Option<Mat4>,
    proj_override: Option<Mat4>,
) -> Option<(BindGroup, Vec3)> {
    let base = camera_ub.snapshot().unwrap_or(CameraUniforms {
        view: Mat4::IDENTITY.to_cols_array_2d(),
        proj: Mat4::IDENTITY.to_cols_array_2d(),
        view_proj: Mat4::IDENTITY.to_cols_array_2d(),
        inv_view_proj: Mat4::IDENTITY.to_cols_array_2d(),
        camera_position: [0.0; 3],
        near: 0.1,
        far: 1000.0,
        frame_index: 0,
        _pad_before_vec3: [0.0; 2],
        _padding: [0.0; 3],
        pre_exposure: 1.0,
        unjittered_view_proj: Mat4::IDENTITY.to_cols_array_2d(),
        prev_view_proj: Mat4::IDENTITY.to_cols_array_2d(),
        jitter: [0.0; 2],
        prev_jitter: [0.0; 2],
    });
    if view_override.is_none() && proj_override.is_none() {
        let bg = res.bind_groups.get_group(camera_ub.bind_group).ok()?.clone();
        return Some((bg, Vec3::from_array(base.camera_position)));
    }
    let view = view_override.unwrap_or_else(|| Mat4::from_cols_array_2d(&base.view));
    let proj = proj_override.unwrap_or_else(|| Mat4::from_cols_array_2d(&base.proj));
    let view_proj = proj * view;
    let inv_view_proj = view_proj.inverse();
    let cam_pos = view.inverse().w_axis.truncate();
    let overridden = CameraUniforms {
        view: view.to_cols_array_2d(),
        proj: proj.to_cols_array_2d(),
        view_proj: view_proj.to_cols_array_2d(),
        inv_view_proj: inv_view_proj.to_cols_array_2d(),
        camera_position: cam_pos.to_array(),
        unjittered_view_proj: view_proj.to_cols_array_2d(),
        ..base
    };
    let buffer = res
        .gpu
        .create_buffer_init(&BufferInitDescriptor {
            label: Some("render_graph_override_camera"),
            contents: bytemuck::bytes_of(&overridden),
            usage: BufferUsages::UNIFORM,
        })
        .ok()?;
    let layout = res.bind_groups.get_layout(camera_ub.layout).ok()?;
    let bg = res
        .gpu
        .create_bind_group(&BindGroupDescriptor {
            label: Some("render_graph_override_camera_bg"),
            layout,
            entries: &[BindGroupEntry {
                binding: 0,
                resource: BindingResource::Buffer(BufferBinding {
                    buffer: &buffer,
                    offset: 0,
                    size: None,
                }),
            }],
        })
        .ok()?;
    Some((bg, cam_pos))
}

fn matches_culling_mask(table: Option<&InstanceTable>, slot: u32, culling_mask: Option<u32>) -> bool {
    let Some(mask) = culling_mask else {
        return true;
    };
    let Some(table) = table else {
        return true;
    };
    if (slot as usize) >= table.len() {
        return false;
    }
    (table.record(slot).layer_mask & mask) != 0
}

fn sort_indices(
    indices: &mut [usize],
    criteria: RenderSortCriteria,
    camera_pos: Vec3,
    key_of: impl Fn(usize) -> (u64, Vec3),
) {
    match criteria {
        RenderSortCriteria::None => {}
        RenderSortCriteria::CommonOpaque => {
            indices.sort_by(|&a, &b| {
                let (ka, pa) = key_of(a);
                let (kb, pb) = key_of(b);
                ka.cmp(&kb).then_with(|| {
                    let da = pa.distance_squared(camera_pos);
                    let db = pb.distance_squared(camera_pos);
                    da.total_cmp(&db)
                })
            });
        }
        RenderSortCriteria::FrontToBack => {
            indices.sort_by(|&a, &b| {
                let (_, pa) = key_of(a);
                let (_, pb) = key_of(b);
                pa.distance_squared(camera_pos)
                    .total_cmp(&pb.distance_squared(camera_pos))
            });
        }
        RenderSortCriteria::CommonTransparent | RenderSortCriteria::BackToFront => {
            indices.sort_by(|&a, &b| {
                let (_, pa) = key_of(a);
                let (_, pb) = key_of(b);
                pb.distance_squared(camera_pos)
                    .total_cmp(&pa.distance_squared(camera_pos))
            });
        }
        _ => {}
    }
}

fn sort_geometry_candidates(candidates: &mut [GeometryCandidate], criteria: RenderSortCriteria, camera_pos: Vec3) {
    match criteria {
        RenderSortCriteria::None => {}
        RenderSortCriteria::CommonOpaque => {
            candidates.sort_by(|a, b| {
                a.sort_key.cmp(&b.sort_key).then_with(|| {
                    a.bounds_center
                        .distance_squared(camera_pos)
                        .total_cmp(&b.bounds_center.distance_squared(camera_pos))
                })
            });
        }
        RenderSortCriteria::FrontToBack => {
            candidates.sort_by(|a, b| {
                a.bounds_center
                    .distance_squared(camera_pos)
                    .total_cmp(&b.bounds_center.distance_squared(camera_pos))
            });
        }
        RenderSortCriteria::CommonTransparent | RenderSortCriteria::BackToFront => {
            candidates.sort_by(|a, b| {
                b.bounds_center
                    .distance_squared(camera_pos)
                    .total_cmp(&a.bounds_center.distance_squared(camera_pos))
            });
        }
        _ => {}
    }
}

fn collect_override_candidates(
    draw_lists: &DrawLists,
    pass_tag: &MaterialPassTag,
    table: Option<&InstanceTable>,
    culling_mask: Option<u32>,
    out: &mut Vec<GeometryCandidate>,
) {
    let push_builtin = |list: &[DrawCommand], out: &mut Vec<GeometryCandidate>| {
        for cmd in list {
            if matches_culling_mask(table, cmd.slot, culling_mask) {
                out.push(GeometryCandidate {
                    vertex_buffer: cmd.vertex_buffer(),
                    index_buffer: cmd.gpu_mesh.index_buffer,
                    index_count: cmd.gpu_mesh.index_count,
                    instance_range: cmd.instance_range(),
                    sort_key: cmd.sort_key.0,
                    bounds_center: cmd.bounds_center,
                });
            }
        }
    };
    let push_authored =
        |list: &[AuthoredDrawCommand], filter_tag: Option<&MaterialPassTag>, out: &mut Vec<GeometryCandidate>| {
            for cmd in list {
                if filter_tag.is_some_and(|tag| cmd.tag != *tag) {
                    continue;
                }
                if matches_culling_mask(table, cmd.slot, culling_mask) {
                    out.push(GeometryCandidate {
                        vertex_buffer: cmd.vertex_buffer(),
                        index_buffer: cmd.gpu_mesh.index_buffer,
                        index_count: cmd.gpu_mesh.index_count,
                        instance_range: cmd.instance_range(),
                        sort_key: cmd.sort_key.0,
                        bounds_center: cmd.bounds_center,
                    });
                }
            }
        };

    if *pass_tag == MaterialPassTag::OPAQUE {
        push_builtin(&draw_lists.unlit, out);
        push_builtin(&draw_lists.lit, out);
        push_builtin(&draw_lists.gbuffer, out);
        push_builtin(&draw_lists.stylized, out);
        push_builtin(&draw_lists.forward_pbr, out);
        push_builtin(&draw_lists.transmissive, out);
        push_authored(&draw_lists.authored_opaque, None, out);
    } else if *pass_tag == MaterialPassTag::TRANSPARENT {
        push_builtin(&draw_lists.transparent, out);
        push_authored(&draw_lists.authored_transparent, None, out);
    } else {
        push_authored(&draw_lists.authored_custom, Some(pass_tag), out);
    }
}

fn resolve_mesh_buffers(world: &World, res: &RenderResources<'_>, mesh_id: AssetId) -> Option<(Buffer, Buffer, u32)> {
    if let Some(store) = world.get_resource::<MeshGpuStore>()
        && let Some(gpu_mesh) = store.get(mesh_id)
    {
        let vb = res.buffers.get(gpu_mesh.vertex_buffer).ok()?.clone();
        let ib = res.buffers.get(gpu_mesh.index_buffer).ok()?.clone();
        return Some((vb, ib, gpu_mesh.index_count));
    }
    let server = world.get_resource::<AssetServer>()?;
    let handle = server.get_handle::<Mesh>(mesh_id)?;
    let mesh = handle.get()?;
    let vertex_data = acacia_mesh::engine::interleaved_vertex_data(&mesh);
    let index_data = bytemuck::cast_slice::<u32, u8>(mesh.indices());
    let vb = res
        .gpu
        .create_buffer_init(&BufferInitDescriptor {
            label: Some("render_graph_draw_mesh_vb"),
            contents: &vertex_data,
            usage: BufferUsages::VERTEX,
        })
        .ok()?;
    let ib = res
        .gpu
        .create_buffer_init(&BufferInitDescriptor {
            label: Some("render_graph_draw_mesh_ib"),
            contents: index_data,
            usage: BufferUsages::INDEX,
        })
        .ok()?;
    Some((vb, ib, mesh.index_count() as u32))
}

fn create_draw_mesh_instance_group(
    gpu: &GpuDevice,
    model_layout: &acacia_gpu::api::BindGroupLayout,
    transform: Mat4,
    instance_count: u32,
) -> Option<BindGroup> {
    let mut record = InstanceData::zeroed();
    record.model_matrix = transform.to_cols_array_2d();
    record.previous_model_matrix = transform.to_cols_array_2d();
    record.layer_mask = u32::MAX;
    let records = vec![record; instance_count.max(1) as usize];
    let buffer = gpu
        .create_buffer_init(&BufferInitDescriptor {
            label: Some("render_graph_draw_mesh_instance"),
            contents: bytemuck::cast_slice(&records),
            usage: BufferUsages::STORAGE,
        })
        .ok()?;
    gpu.create_bind_group(&BindGroupDescriptor {
        label: Some("render_graph_draw_mesh_instance_bg"),
        layout: model_layout,
        entries: &[BindGroupEntry {
            binding: 1,
            resource: BindingResource::Buffer(BufferBinding {
                buffer: &buffer,
                offset: 0,
                size: None,
            }),
        }],
    })
    .ok()
}

fn resolve_builtin_bind_group(
    world: &World,
    res: &RenderResources<'_>,
    material_id: MaterialId,
    material: &dyn crate::material::Material,
) -> Option<BindGroup> {
    if let Some(store) = world.get_resource::<MaterialBindGroupStore>()
        && let Some(bg_id) = store.get_cached(material_id)
        && let Ok(bg) = res.bind_groups.get_group(bg_id)
    {
        return Some(bg.clone());
    }
    let defaults = world.get_resource::<DefaultMaterialBindGroups>()?;
    let white_view = res.textures.view(defaults.white_texture).ok()?;
    let sampler = res.samplers.get(defaults.material_sampler).ok()?;
    let layout = res
        .bind_groups
        .get_layout(defaults.layout_for_pipeline(material.pass_info().pipeline))
        .ok()?;

    if let Some(unlit) = material.as_any().downcast_ref::<UnlitMaterial>() {
        let mut uniforms = unlit.to_uniforms();
        uniforms.has_texture = 0;
        let buffer = create_uniform_buffer(res.gpu, "rg_unlit_mat", bytemuck::bytes_of(&uniforms)).ok()?;
        return create_single_texture_bg(res.gpu, layout, &buffer, white_view, sampler).ok();
    }
    if let Some(lit) = material.as_any().downcast_ref::<LitMaterial>() {
        let mut uniforms = lit.to_uniforms();
        uniforms.has_texture = 0;
        let buffer = create_uniform_buffer(res.gpu, "rg_lit_mat", bytemuck::bytes_of(&uniforms)).ok()?;
        return create_single_texture_bg(res.gpu, layout, &buffer, white_view, sampler).ok();
    }
    if let Some(stylized) = material.as_any().downcast_ref::<StylizedMaterial>() {
        let uniforms = stylized.to_uniforms_with_texture_flags(0);
        let buffer = create_uniform_buffer(res.gpu, "rg_stylized_mat", bytemuck::bytes_of(&uniforms)).ok()?;
        let mut entries = Vec::with_capacity(17);
        entries.push(BindGroupEntry {
            binding: 0,
            resource: BindingResource::Buffer(BufferBinding {
                buffer: &buffer,
                offset: 0,
                size: None,
            }),
        });
        for slot in 0..8u32 {
            let base = slot * 2 + 1;
            entries.push(BindGroupEntry {
                binding: base,
                resource: BindingResource::TextureView(white_view),
            });
            entries.push(BindGroupEntry {
                binding: base + 1,
                resource: BindingResource::Sampler(sampler),
            });
        }
        return res
            .gpu
            .create_bind_group(&BindGroupDescriptor {
                label: Some("rg_stylized_mat_bg"),
                layout,
                entries: &entries,
            })
            .ok();
    }
    None
}

fn create_uniform_buffer(gpu: &GpuDevice, label: &str, bytes: &[u8]) -> Result<Buffer, GpuError> {
    gpu.create_buffer_init(&BufferInitDescriptor {
        label: Some(label),
        contents: bytes,
        usage: BufferUsages::UNIFORM,
    })
}

fn create_single_texture_bg(
    gpu: &GpuDevice,
    layout: &acacia_gpu::api::BindGroupLayout,
    buffer: &Buffer,
    texture_view: &TextureView,
    sampler: &acacia_gpu::api::Sampler,
) -> Result<BindGroup, GpuError> {
    gpu.create_bind_group(&BindGroupDescriptor {
        label: Some("render_graph_builtin_mat_bg"),
        layout,
        entries: &[
            BindGroupEntry {
                binding: 0,
                resource: BindingResource::Buffer(BufferBinding {
                    buffer,
                    offset: 0,
                    size: None,
                }),
            },
            BindGroupEntry {
                binding: 1,
                resource: BindingResource::TextureView(texture_view),
            },
            BindGroupEntry {
                binding: 2,
                resource: BindingResource::Sampler(sampler),
            },
        ],
    })
}

#[expect(
    clippy::too_many_arguments,
    reason = "authored material bind group override resolves shader properties, globals, and optional blit source"
)]
fn resolve_authored_bind_group(
    world: &World,
    res: &RenderResources<'_>,
    material_id: MaterialId,
    asset: &AuthoredMaterialAsset,
    material_layout_id: GpuBindGroupLayoutId,
    globals: &PassGlobals,
    blit_source: Option<&TextureView>,
    blit_tint: Option<Color>,
) -> Option<BindGroup> {
    if globals.is_empty() && blit_source.is_none() && blit_tint.is_none() {
        let authored_gpu = world.get_resource::<AuthoredMaterialGpuStore>()?;
        let gpu_mat = authored_gpu.get(material_id)?;
        return res.bind_groups.get_group(gpu_mat.bind_group).ok().cloned();
    }

    let layout = res.bind_groups.get_layout(material_layout_id).ok()?;
    let defaults = world.get_resource::<DefaultMaterialBindGroups>()?;
    let fallback_view = res.textures.view(defaults.white_texture).ok()?;
    let fallback_sampler = res.samplers.get(defaults.material_sampler).ok()?;

    let mut uniform_words = asset.uniform_words.clone();
    patch_authored_uniforms(&asset.shader.properties, &mut uniform_words, globals, blit_tint);

    let uniform_buffer = if asset.shader.uniform_size > 0 {
        let bytes = bytemuck::cast_slice(uniform_words.as_slice());
        Some(create_uniform_buffer(res.gpu, "rg_authored_override_uniform", bytes).ok()?)
    } else {
        None
    };

    let explicit_source_binding = blit_source.and_then(|_| {
        asset
            .instance
            .textures
            .iter()
            .find(|tex| {
                matches!(
                    tex.name.as_str(),
                    "source" | "source_texture" | "main_tex" | "_MainTex" | "input"
                )
            })
            .or_else(|| asset.instance.textures.first())
            .map(|tex| tex.binding)
    });

    let mut entries: Vec<BindGroupEntry<'_>> = Vec::new();
    if let Some(buffer) = uniform_buffer.as_ref() {
        entries.push(BindGroupEntry {
            binding: 0,
            resource: BindingResource::Buffer(BufferBinding {
                buffer,
                offset: 0,
                size: None,
            }),
        });
    }

    let material_textures = world.get_resource::<MaterialBindGroupStore>();
    for (tex_desc, handle) in asset.instance.textures.iter().zip(&asset.textures) {
        let override_view = globals
            .textures
            .iter()
            .find(|(name, _)| name == &tex_desc.name)
            .and_then(|&(_, vid)| res.allocations.texture_handle(vid))
            .and_then(|gpu_tex| res.textures.view(gpu_tex).ok());
        let view = if let Some(view) = override_view {
            view
        } else if explicit_source_binding == Some(tex_desc.binding)
            && let Some(src) = blit_source
        {
            src
        } else if let (Some(store), Some(handle)) = (material_textures.as_deref(), handle.as_ref())
            && let Some(gpu_tex) = store.cached_base_texture(handle)
            && let Ok(view) = res.textures.view(gpu_tex)
        {
            view
        } else {
            fallback_view
        };
        entries.push(BindGroupEntry {
            binding: tex_desc.binding,
            resource: BindingResource::TextureView(view),
        });
    }

    for sampler in &asset.shader.samplers {
        entries.push(BindGroupEntry {
            binding: sampler.binding,
            resource: BindingResource::Sampler(fallback_sampler),
        });
    }
    entries.sort_by_key(|entry| entry.binding);

    res.gpu
        .create_bind_group(&BindGroupDescriptor {
            label: Some("rg_authored_override_bg"),
            layout,
            entries: &entries,
        })
        .ok()
}

fn patch_authored_uniforms(
    properties: &[acacia_render::material::MaterialProperty],
    uniform_words: &mut [u32],
    globals: &PassGlobals,
    blit_tint: Option<Color>,
) {
    for prop in properties {
        let offset = (prop.offset / 4) as usize;
        match prop.kind {
            MaterialPropertyKind::Float => {
                if let Some(&(_, value)) = globals.floats.iter().find(|(k, _)| k == prop.name())
                    && let Some(slot) = uniform_words.get_mut(offset)
                {
                    *slot = value.to_bits();
                }
            }
            MaterialPropertyKind::Vec4 | MaterialPropertyKind::Color => {
                if let Some(&(_, vec)) = globals.vectors.iter().find(|(k, _)| k == prop.name())
                    && let Some(slice) = uniform_words.get_mut(offset..offset + 4)
                {
                    let arr = vec.to_array();
                    for (dst, src) in slice.iter_mut().zip(arr) {
                        *dst = src.to_bits();
                    }
                } else if let Some(tint) = blit_tint
                    && matches!(prop.name(), "tint" | "color" | "base_color")
                    && let Some(slice) = uniform_words.get_mut(offset..offset + 4)
                {
                    let arr = [tint.r, tint.g, tint.b, tint.a];
                    for (dst, src) in slice.iter_mut().zip(arr) {
                        *dst = src.to_bits();
                    }
                }
            }
            MaterialPropertyKind::Vec3 => {
                if let Some(&(_, vec)) = globals.vectors.iter().find(|(k, _)| k == prop.name())
                    && let Some(slice) = uniform_words.get_mut(offset..offset + 3)
                {
                    let arr = vec.to_array();
                    for (dst, src) in slice.iter_mut().zip(&arr[..3]) {
                        *dst = src.to_bits();
                    }
                }
            }
            MaterialPropertyKind::Vec2 => {
                if let Some(&(_, vec)) = globals.vectors.iter().find(|(k, _)| k == prop.name())
                    && let Some(slice) = uniform_words.get_mut(offset..offset + 2)
                {
                    let arr = vec.to_array();
                    for (dst, src) in slice.iter_mut().zip(&arr[..2]) {
                        *dst = src.to_bits();
                    }
                }
            }
            MaterialPropertyKind::Int
            | MaterialPropertyKind::UInt
            | MaterialPropertyKind::Bool
            | MaterialPropertyKind::Texture => {}
        }
    }
}

#[cfg(test)]
#[path = "tests/render_graph_executor/mod.rs"]
mod tests;
