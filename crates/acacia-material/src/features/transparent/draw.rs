use acacia_ecs::World;
use acacia_gpu::api::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindingResource, Buffer, BufferBinding, RenderPass, RenderPipeline,
};
use acacia_gpu::{GpuBindGroupId, GpuBufferId, GpuError};
use acacia_render::{RenderPassContext, RenderResources};
use acacia_render3d::{RenderPassDispatcher, dispatch_indirect_draws};
use acacia_rhi::IndexFormat;

use crate::camera_uniforms::CameraUniformBuffer;
use crate::draw::DefaultMaterialBindGroups;
use crate::lighting_group::{LightingGroups, LightingInputs, LightingVariant};
use crate::lit::LitPipelineRes;
use crate::opaque_batches::BatchPipelineSpec;
use crate::opaque_batches::compact::fallback_model_layout;
use crate::opaque_batches::draw::{CompactBufferIds, graph_buffer, object_override_buffer};
use crate::opaque_batches::transparent::keys::slice_byte_range;
use crate::opaque_batches::transparent::{TransparentGroupPlan, TransparentPlan, build_draw_steps};
use crate::pbr::{PbrPass, PbrPipelineRes, PbrVariantKey};
use crate::stylized::StylizedPipelineRes;
use crate::unlit::UnlitPipelineRes;
use crate::vertex_media::VertexMediaInputs;
use acacia_core::AlphaMode;

pub(super) fn draw_transparent_plan(
    ctx: &mut RenderPassContext<'_>,
    world: &World,
    res: &RenderResources<'_>,
    lighting: &LightingInputs,
    media_inputs: &VertexMediaInputs,
    buffers: CompactBufferIds,
    plan: &TransparentPlan,
) {
    let Some(unlit_pipeline) = world.get_resource::<UnlitPipelineRes>() else {
        tracing::warn!("transparent: UnlitPipelineRes missing");
        return;
    };
    let Some(camera_ub) = world.get_resource::<CameraUniformBuffer>() else {
        tracing::warn!("transparent: CameraUniformBuffer missing");
        return;
    };
    let (Some(indirect_args_buf), Some(compacted_buf)) = (
        graph_buffer(res, buffers.indirect),
        graph_buffer(res, buffers.compacted),
    ) else {
        tracing::warn!("transparent: GPU sort buffers missing");
        return;
    };

    let owned_layout;
    let model_layout = match world
        .get_resource::<DefaultMaterialBindGroups>()
        .and_then(|defaults| res.bind_groups.get_layout(defaults.model_layout).ok())
    {
        Some(layout) => layout,
        None => {
            owned_layout = match fallback_model_layout(res.gpu) {
                Ok(layout) => layout,
                Err(error) => {
                    tracing::warn!("transparent: model bind group layout missing: {error}");
                    return;
                }
            };
            &owned_layout
        }
    };

    let Ok(media_bg) = camera_ub.media.bind(camera_ub.buffer, media_inputs, res) else {
        tracing::warn!("transparent: camera bind group lookup failed");
        return;
    };
    let authored_camera = res.bind_groups.get_group(camera_ub.bind_group).ok();
    let lit_pipeline = world.get_resource::<LitPipelineRes>();
    let pbr_pipeline = world.get_resource::<PbrPipelineRes>();
    let stylized_pipeline = world.get_resource::<StylizedPipelineRes>();
    let cookies_active = world
        .get_resource::<crate::light_cookies::LightCookies3D>()
        .is_some_and(|cookies| cookies.is_active());
    let lit_light_bg = lighting.bind(world, res, LightingVariant::Lights);

    let override_buf = object_override_buffer(world, res, compacted_buf);
    let whole_model_bg = match res.gpu.create_bind_group(&BindGroupDescriptor {
        lifetime: acacia_rhi::BindGroupLifetime::Transient,
        label: Some("transparent.compacted_instances.whole"),
        layout: model_layout,
        entries: &[
            BindGroupEntry {
                binding: 0,
                resource: override_buf.as_entire_binding(),
            },
            BindGroupEntry {
                binding: 1,
                resource: compacted_buf.as_entire_binding(),
            },
        ],
    }) {
        Ok(bg) => bg,
        Err(error) => {
            tracing::warn!("transparent: failed to bind compacted instances: {error}");
            return;
        }
    };

    let draw_ctx = DrawCtx {
        world,
        res,
        unlit_pipeline: &unlit_pipeline,
        lit_pipeline: lit_pipeline.as_deref(),
        pbr_pipeline: pbr_pipeline.as_deref(),
        stylized_pipeline: stylized_pipeline.as_deref(),
        media_bg: &media_bg,
        authored_camera,
        graph_empty: world
            .get_resource::<DefaultMaterialBindGroups>()
            .and_then(|g| res.bind_groups.get_group(g.empty).ok()),
        lit_light_bg: lit_light_bg.as_ref(),
        cookies_active,
        multi_draw_indirect: res.gpu.supports_multi_draw_indirect(),
        indirect_args_buf,
    };

    let slice_bind_group = |slot_offset: u32, max_slots: u32| -> Result<BindGroup, GpuError> {
        let (byte_offset, byte_size) = slice_byte_range(slot_offset, max_slots);
        res.gpu.create_bind_group(&BindGroupDescriptor {
            lifetime: acacia_rhi::BindGroupLifetime::Transient,
            label: Some("transparent.compacted_instances.slice"),
            layout: model_layout,
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: override_buf.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::Buffer(BufferBinding {
                        buffer: compacted_buf,
                        offset: byte_offset,
                        size: Some(byte_size.get()),
                    }),
                },
            ],
        })
    };

    let steps = build_draw_steps(plan);
    let pass = ctx.pass();
    if steps.iter().any(|step| step.slice.is_none()) {
        pass.set_bind_group(2, &whole_model_bg, &[]);
    }

    let mut state = ActiveDrawState {
        lighting: LightingGroups::new(lighting),
        ..Default::default()
    };
    for step in steps {
        if let Some((slot_offset, max_slots)) = step.slice {
            let Ok(bg) = slice_bind_group(slot_offset, max_slots) else {
                return;
            };
            pass.set_bind_group(2, &bg, &[]);
        }
        draw_group_range(
            &draw_ctx,
            pass,
            &mut state,
            &plan.groups[step.group_index],
            step.indirect_offset_bytes,
            step.indirect_count,
        );
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SceneBindingKind {
    ShaderGraph,
    Unlit,
    LitOrStylized,
    Pbr(LightingVariant),
    Authored,
}

#[derive(Default)]
struct ActiveDrawState<'a> {
    /// The lighting groups of the plan's PBR programs.
    lighting: LightingGroups<'a>,
    pipeline: Option<RenderPipeline>,
    scene: Option<SceneBindingKind>,
    material: Option<GpuBindGroupId>,
    vertex_buffer: Option<GpuBufferId>,
    index_buffer: Option<GpuBufferId>,
}

struct DrawCtx<'a> {
    world: &'a World,
    res: &'a RenderResources<'a>,
    unlit_pipeline: &'a UnlitPipelineRes,
    lit_pipeline: Option<&'a LitPipelineRes>,
    pbr_pipeline: Option<&'a PbrPipelineRes>,
    stylized_pipeline: Option<&'a StylizedPipelineRes>,
    media_bg: &'a BindGroup,
    graph_empty: Option<&'a BindGroup>,
    authored_camera: Option<&'a BindGroup>,
    lit_light_bg: Option<&'a BindGroup>,
    cookies_active: bool,
    multi_draw_indirect: bool,
    indirect_args_buf: &'a Buffer,
}

fn resolve_builtin_pipeline(ctx: &DrawCtx<'_>, spec: &BatchPipelineSpec) -> Option<(RenderPipeline, SceneBindingKind)> {
    let (lookup, label) = match spec {
        BatchPipelineSpec::ShaderGraph { pipeline, .. } => (
            ctx.res
                .pipelines
                .get_render(*pipeline)
                .map(|pipeline| (pipeline, SceneBindingKind::ShaderGraph)),
            "shader graph",
        ),
        BatchPipelineSpec::Unlit {
            double_sided, shader, ..
        } => (
            ctx.unlit_pipeline
                .family(shader)
                .and_then(|family| family.pipeline_for(AlphaMode::Blend, *double_sided))
                .map(|pipeline| (pipeline, SceneBindingKind::Unlit)),
            "unlit",
        ),
        BatchPipelineSpec::Lit { crossfade, .. } => (
            ctx.lit_pipeline?
                .pipeline_for_with_crossfade(AlphaMode::Blend, *crossfade)
                .map(|pipeline| (pipeline, SceneBindingKind::LitOrStylized)),
            "lit",
        ),
        BatchPipelineSpec::Pbr {
            crossfade,
            double_sided,
            shader,
        } => (
            ctx.pbr_pipeline?
                .lookup_for(
                    shader,
                    PbrVariantKey {
                        pass: PbrPass::Transparent,
                        crossfade: *crossfade,
                        double_sided: *double_sided,
                    },
                    ctx.cookies_active,
                )
                .map(|selection| {
                    if ctx.cookies_active
                        && let Some(variant) = selection.lighting
                        && let Some(group) = ctx.world.get_resource::<crate::lighting_group::LightingGroup>()
                    {
                        group.log_cookie_budget_drops(ctx.res.gpu, false, variant);
                    }
                    let scene = selection
                        .lighting
                        .map_or(SceneBindingKind::Unlit, SceneBindingKind::Pbr);
                    (selection.pipeline, scene)
                }),
            "pbr",
        ),
        BatchPipelineSpec::Stylized { crossfade, .. } => (
            ctx.stylized_pipeline?
                .pipeline_for_with_crossfade(AlphaMode::Blend, *crossfade)
                .map(|pipeline| (pipeline, SceneBindingKind::LitOrStylized)),
            "stylized",
        ),
        BatchPipelineSpec::Authored { .. } => return None,
    };
    match lookup {
        Ok(resolved) => Some(resolved),
        Err(GpuError::PipelineNotReady) => None,
        Err(error) => {
            tracing::warn!("transparent: {label} pipeline lookup failed: {error}");
            None
        }
    }
}

fn draw_group_range(
    ctx: &DrawCtx<'_>,
    pass: &mut RenderPass<'_>,
    state: &mut ActiveDrawState<'_>,
    group: &TransparentGroupPlan,
    indirect_offset: u64,
    indirect_count: u32,
) {
    let Ok(mat_bg) = ctx.res.bind_groups.get_group(group.key.material_bind_group) else {
        return;
    };
    let Ok(vb) = ctx.res.buffers.get(group.key.vertex_buffer) else {
        return;
    };
    let Ok(ib) = ctx.res.buffers.get(group.key.index_buffer) else {
        return;
    };

    match &group.key.pipeline {
        BatchPipelineSpec::Authored { pipelines } => {
            let (Some(camera), Some(light)) = (ctx.authored_camera, ctx.lit_light_bg) else {
                return;
            };
            if state.scene != Some(SceneBindingKind::Authored) {
                pass.set_bind_group(0, camera, &[]);
                pass.set_bind_group(1, light, &[]);
                state.scene = Some(SceneBindingKind::Authored);
            }
            bind_group_geometry(pass, state, group, mat_bg, vb, ib);
            for handle in pipelines.iter() {
                let Ok(pipeline) = ctx.res.pipelines.get_render(*handle) else {
                    continue;
                };
                if state.pipeline.as_ref() != Some(&pipeline) {
                    pass.set_pipeline(&pipeline);
                    state.pipeline = Some(pipeline);
                }
                let mut dispatcher = RenderPassDispatcher::new(pass, ctx.indirect_args_buf);
                dispatch_indirect_draws(
                    &mut dispatcher,
                    ctx.multi_draw_indirect,
                    indirect_offset,
                    indirect_count,
                );
            }
        }
        spec => {
            let Some((pipeline, scene_kind)) = resolve_builtin_pipeline(ctx, spec) else {
                return;
            };
            let scene_bg = match scene_kind {
                SceneBindingKind::ShaderGraph => {
                    let Some(empty) = ctx.graph_empty else {
                        return;
                    };
                    empty
                }
                SceneBindingKind::Unlit => &ctx.unlit_pipeline.empty_bg,
                SceneBindingKind::Pbr(variant) => {
                    let Some(bg) = state.lighting.get(ctx.world, ctx.res, variant) else {
                        return;
                    };
                    bg
                }
                SceneBindingKind::LitOrStylized => {
                    let Some(bg) = ctx.lit_light_bg else {
                        return;
                    };
                    bg
                }
                SceneBindingKind::Authored => unreachable!(),
            };
            if state.pipeline.as_ref() != Some(&pipeline) {
                pass.set_pipeline(&pipeline);
                state.pipeline = Some(pipeline);
            }
            if state.scene != Some(scene_kind) {
                pass.set_bind_group(0, ctx.media_bg, &[]);
                pass.set_bind_group(1, scene_bg, &[]);
                state.scene = Some(scene_kind);
            }
            bind_group_geometry(pass, state, group, mat_bg, vb, ib);
            let mut dispatcher = RenderPassDispatcher::new(pass, ctx.indirect_args_buf);
            dispatch_indirect_draws(
                &mut dispatcher,
                ctx.multi_draw_indirect,
                indirect_offset,
                indirect_count,
            );
        }
    }
}

fn bind_group_geometry(
    pass: &mut RenderPass<'_>,
    state: &mut ActiveDrawState<'_>,
    group: &TransparentGroupPlan,
    mat_bg: &BindGroup,
    vb: &Buffer,
    ib: &Buffer,
) {
    if state.material != Some(group.key.material_bind_group) {
        pass.set_bind_group(3, mat_bg, &[]);
        state.material = Some(group.key.material_bind_group);
    }
    if state.vertex_buffer != Some(group.key.vertex_buffer) {
        pass.set_vertex_buffer(0, vb.slice(..));
        state.vertex_buffer = Some(group.key.vertex_buffer);
    }
    if state.index_buffer != Some(group.key.index_buffer) {
        pass.set_index_buffer(ib.slice(..), IndexFormat::Uint32);
        state.index_buffer = Some(group.key.index_buffer);
    }
}
