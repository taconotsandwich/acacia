use acacia_core::engine::{MeshRefParts, ToGlam, mesh_ref_parts};
use std::any::Any;
use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use acacia_app::RenderLayerMask;
use acacia_core::{AlphaMode, AssetId, CompareFunction, FrontFace, MaterialPipelineKind, MeshRef, Vector4};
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
use acacia_render::{
    CullingResults, PrimitiveTopology, RenderGraphError, RenderSortCriteria, RenderStateBlock, RenderTargetSettings,
    RendererListDesc,
};
use acacia_render3d::{
    GpuMesh, InstanceData, InstanceTable, MaterialId, MeshGpuStore, ObjectUniformTable, RuntimeMeshHandle,
    RuntimeMeshRegistry, instance_low_flags, instance_override_slot,
};
use acacia_rhi::{
    BlendState, BufferUsages, ColorTargetState, ColorWrites, DepthBiasState, DepthStencilState, Face, GraphicsLimits,
    IndexFormat, MultisampleState, PrimitiveState, PrimitiveTopology as RhiPrimitiveTopology, StencilState,
    TextureFormat as RhiTextureFormat,
};
use acacia_shader::ShaderVariantCache;
use bytemuck::Zeroable;
use glam::{Mat4, Vec3};

use crate::camera_uniforms::{CameraUniformBuffer, CameraUniforms};
use crate::draw::{
    AuthoredDrawCommand, AuthoredObjectValues, DefaultMaterialBindGroups, DrawCommand, DrawLists,
    MaterialBindGroupStore, ObjectMaterialStore,
};
use crate::features::AcaciaOpaqueFeature;
use crate::lighting_group::{LightingInputs, LightingVariant};
use crate::lit::{LitMaterial, LitPipelineRes};
use crate::material::{MaterialPassMask, MaterialStore};
use crate::opaque_batches::draw::{CompactBufferIds, declare_opaque_batch_reads};
use crate::project_material::{
    AuthoredMaterialAsset, AuthoredMaterialGpuStore, AuthoredMaterialStore, blend_state, cull_mode,
};
use crate::stylized::{StylizedMaterial, StylizedPipelineRes};
use crate::unlit::{UnlitMaterial, UnlitPipelineRes};

pub(super) struct PreparedRendererList {
    lighting: LightingInputs,
    batch_buffers: Option<CompactBufferIds>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct StateOverrideKey {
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
pub(super) struct TargetFormats {
    color: Option<RhiTextureFormat>,
    depth: Option<RhiTextureFormat>,
    sample_count: u32,
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub(super) struct AuthoredPipelineKey {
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
pub(super) struct BuiltinPipelineKey {
    device: GpuDeviceId,
    kind: MaterialPipelineKind,
    alpha_blend: bool,
    double_sided: bool,
    target: TargetFormats,
    topology: PrimitiveTopology,
    state: StateOverrideKey,
}

#[derive(Default)]
pub(super) struct MaterialExecutorCache {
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

mod draws;
mod helpers;
mod pipelines;

use helpers::*;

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
            invocation.desc.view_matrix().to_glam(),
            invocation.desc.projection_matrix().to_glam(),
        ) else {
            return;
        };
        let default_lighting = LightingInputs::default();
        let lighting = prepared.map_or(&default_lighting, |p| &p.lighting);
        let lit_light_bg = lighting.bind(world, res, LightingVariant::Lights);

        if let Some(reference) = invocation.desc.override_state().and_then(|s| s.stencil_reference()) {
            ctx.pass().set_stencil_reference(reference);
        }

        let culling_mask = invocation.desc.culling_mask().map(RenderLayerMask::value);
        let culling_results = invocation.desc.culling_results();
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
                culling_results,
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
                MaterialId(override_material.id()),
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
                culling_results,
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
                culling_results,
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
                culling_results,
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
                culling_results,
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
                culling_results,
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
                culling_results,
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
                culling_results,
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
        let records = match draw_mesh_instance_records(res.gpu.limits(), desc.instance_count()) {
            Ok(records) => records,
            Err(error) => {
                tracing::warn!(
                    max_storage_buffer_binding_size = res.gpu.limits().max_storage_buffer_binding_size,
                    "draw_mesh: {error}: more instances than one storage binding holds"
                );
                return;
            }
        };
        let Some((vertex_buf, index_buf, index_count)) = resolve_mesh_buffers(world, res, desc.mesh()) else {
            tracing::warn!(mesh = ?desc.mesh(), "draw_mesh: the mesh is not uploaded or loaded");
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
            create_draw_mesh_instance_group(res.gpu, model_layout, desc.transform().to_glam(), records)
        else {
            return;
        };
        let lighting = LightingInputs::default();
        let lit_light_bg = lighting.bind(world, res, LightingVariant::Lights);
        let target = resolve_target_formats(world, res, invocation.color_targets, invocation.depth_target);
        let material_id = MaterialId(desc.material().id());

        if let Some(authored_store) = world.get_resource::<AuthoredMaterialStore>()
            && let Some(asset) = authored_store.get(material_id)
        {
            let Some(authored_gpu) = world.get_resource::<AuthoredMaterialGpuStore>() else {
                return;
            };
            let Some((material_layout_id, _)) = authored_gpu.shader_gpu_info(material_id) else {
                return;
            };
            let Some(pass_desc) = authored_pass(asset, desc.pass_index()) else {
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
            tracing::warn!(material = %material_id.0, "draw_mesh: material not found");
            return;
        };
        let pass_info = material.pass_info();
        let Some(pipeline) = self.resolve_builtin_pipeline(
            world,
            res,
            pass_info.pipeline,
            &crate::draw::DrawShader::Builtin,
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

        let material_id = MaterialId(invocation.material.id());
        if let Some(authored_store) = world.get_resource::<AuthoredMaterialStore>()
            && let Some(asset) = authored_store.get(material_id)
        {
            let Some(authored_gpu) = world.get_resource::<AuthoredMaterialGpuStore>() else {
                return;
            };
            let Some((material_layout_id, _)) = authored_gpu.shader_gpu_info(material_id) else {
                return;
            };
            let Some(pass_desc) = authored_pass(asset, invocation.pass_index) else {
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
                None,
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
            let base = unlit.base_color().to_linear();
            Vector4::new(
                base.x * invocation.tint.x,
                base.y * invocation.tint.y,
                base.z * invocation.tint.z,
                base.w * invocation.tint.w,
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
                [tint.x, 0.0, 0.0, 0.0],
                [0.0, tint.y, 0.0, 0.0],
                [0.0, 0.0, tint.z, 0.0],
            ],
            alpha_scale: tint.w,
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

#[cfg(test)]
#[path = "tests/render_graph_executor/mod.rs"]
mod tests;
