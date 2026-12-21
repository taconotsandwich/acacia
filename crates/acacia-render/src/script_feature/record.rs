use std::sync::Arc;

use acacia_ecs::{Resource, World};
use acacia_rhi::TextureFormat;

use crate::context::{RenderPassContext, RenderResources};
use crate::filters::{
    BlurAxis, ColorMatrixAlphaMode, ColorMatrixSpec, FilterRegion, FilterTarget, FilterUniformSlot, SeparableBlurSpec,
    add_color_matrix_pass, add_separable_blur_pass,
};
use crate::frame_target::{FRAME_TARGET_GRAPH_OUTPUT, graph_output_format};
use crate::graph::RhiRenderGraph;
use crate::material::MaterialPassTag;
use crate::resource::VirtualResourceDesc;

use super::codec::ScriptPassBuffer;
use super::types::{
    AcaciaRenderTarget, BlitPass, BlurPass, ClearTargetPass, DrawMaterialPass, PassCommand, ScriptPassError, TargetKind,
};

type MaterialPassDrawerFn =
    Arc<dyn Fn(&mut RenderPassContext<'_>, &World, &RenderResources<'_>, &MaterialPassTag, Option<u32>) + Send + Sync>;

/// Optional engine hook invoked by declared [`DrawMaterialPass`] commands.
#[derive(Clone, Default)]
pub struct ScriptMaterialPassDrawer {
    drawers: Vec<MaterialPassDrawerFn>,
}

impl Resource for ScriptMaterialPassDrawer {}

impl ScriptMaterialPassDrawer {
    pub fn register(
        &mut self,
        drawer: impl Fn(&mut RenderPassContext<'_>, &World, &RenderResources<'_>, &MaterialPassTag, Option<u32>)
        + Send
        + Sync
        + 'static,
    ) {
        self.drawers.push(Arc::new(drawer));
    }

    pub(crate) fn draw(
        &self,
        ctx: &mut RenderPassContext<'_>,
        world: &World,
        resources: &RenderResources<'_>,
        tag: &MaterialPassTag,
        culling_mask: Option<u32>,
    ) {
        for drawer in &self.drawers {
            drawer(ctx, world, resources, tag, culling_mask);
        }
    }
}

/// Record every pass in `buffer` natively into `graph`.
pub fn record_script_passes(
    graph: &mut RhiRenderGraph,
    world: &World,
    buffer: &ScriptPassBuffer,
) -> Result<(), ScriptPassError> {
    for (index, command) in buffer.commands.iter().enumerate() {
        match command {
            PassCommand::ClearTarget(pass) => record_clear_target(graph, pass, index)?,
            PassCommand::Blit(pass) => record_blit(graph, world, pass, index)?,
            PassCommand::Blur(pass) => record_blur(graph, world, pass, index)?,
            PassCommand::DrawMaterialPass(pass) => record_draw_material_pass(graph, pass, index)?,
        }
    }
    Ok(())
}

fn resolve_target_name(graph: &RhiRenderGraph, target: &AcaciaRenderTarget) -> Result<String, ScriptPassError> {
    match &target.kind {
        TargetKind::CameraColor => Ok(graph.scene_color().to_owned()),
        TargetKind::CameraDepth => Ok("depth".to_owned()),
        TargetKind::CameraLdr => Ok("ldr".to_owned()),
        TargetKind::FrameOutput => Ok(graph
            .output
            .map(|id| graph.resources[id.0 as usize].name.clone())
            .unwrap_or_else(|| FRAME_TARGET_GRAPH_OUTPUT.to_owned())),
        TargetKind::Named(name) => {
            if name.trim().is_empty() {
                return Err(ScriptPassError::InvalidTargetName {
                    name: name.as_ref().to_owned(),
                });
            }
            Ok(name.as_ref().to_owned())
        }
    }
}

fn require_existing_texture_format(
    graph: &RhiRenderGraph,
    world: &World,
    name: &str,
) -> Result<TextureFormat, ScriptPassError> {
    let Some(id) = graph.resource_id(name) else {
        return Err(ScriptPassError::UnknownTarget {
            target: name.to_owned(),
        });
    };
    match &graph.resources[id.0 as usize].desc {
        VirtualResourceDesc::Texture { format, .. } => Ok(*format),
        VirtualResourceDesc::ImportedTexture { handle } => world
            .get_resource::<acacia_gpu::TextureStore>()
            .and_then(|store| store.texture(*handle).ok().map(|texture| texture.format()))
            .or_else(|| graph_output_format(graph, world))
            .ok_or_else(|| ScriptPassError::UnknownTarget {
                target: name.to_owned(),
            }),
        VirtualResourceDesc::Buffer { .. }
        | VirtualResourceDesc::ImportedBuffer { .. }
        | VirtualResourceDesc::ImportedGpuBuffer { .. }
        | VirtualResourceDesc::PendingComputeBuffer { .. } => Err(ScriptPassError::IncompatibleTarget {
            target: name.to_owned(),
            reason: "target is a buffer, not a texture",
        }),
        VirtualResourceDesc::PendingRenderTexture { .. } => Err(ScriptPassError::UnknownTarget {
            target: name.to_owned(),
        }),
    }
}

fn require_color_target(target: &AcaciaRenderTarget, name: &str) -> Result<(), ScriptPassError> {
    if matches!(target.kind, TargetKind::CameraDepth) {
        return Err(ScriptPassError::IncompatibleTarget {
            target: name.to_owned(),
            reason: "depth target cannot be used as a color attachment or color source",
        });
    }
    Ok(())
}

fn pass_label(name: &str, default_prefix: &str, index: usize) -> String {
    if name.trim().is_empty() {
        format!("{default_prefix}_{index}")
    } else {
        name.to_owned()
    }
}

fn record_clear_target(
    graph: &mut RhiRenderGraph,
    pass: &ClearTargetPass,
    index: usize,
) -> Result<(), ScriptPassError> {
    let target_name = resolve_target_name(graph, pass.target())?;
    let Some(res_id) = graph.resource_id(&target_name) else {
        return Err(ScriptPassError::UnknownTarget { target: target_name });
    };
    let label = pass_label(pass.name(), "script_clear_target", index);

    if matches!(pass.target().kind, TargetKind::CameraDepth) || pass.clear_depth() {
        let format = match &graph.resources[res_id.0 as usize].desc {
            VirtualResourceDesc::Texture { format, .. } => *format,
            VirtualResourceDesc::ImportedTexture { .. } | VirtualResourceDesc::PendingRenderTexture { .. } => {
                TextureFormat::Depth32Float
            }
            VirtualResourceDesc::Buffer { .. }
            | VirtualResourceDesc::ImportedBuffer { .. }
            | VirtualResourceDesc::ImportedGpuBuffer { .. }
            | VirtualResourceDesc::PendingComputeBuffer { .. } => {
                return Err(ScriptPassError::IncompatibleTarget {
                    target: target_name,
                    reason: "target is a buffer, not a texture",
                });
            }
        };
        if matches!(pass.target().kind, TargetKind::CameraDepth) {
            graph
                .try_add_pass(&label, |b| {
                    b.write_depth(&target_name, format);
                    b.clear_depth_attachment();
                    Ok(())
                })
                .map_err(crate::engine::script_pass_error_from_render_graph)?;
            return Ok(());
        }
    }

    let color = pass.color();
    let rhi_color = acacia_rhi::Color {
        r: f64::from(color.r),
        g: f64::from(color.g),
        b: f64::from(color.b),
        a: f64::from(color.a),
    };
    graph
        .try_add_pass(&label, |b| {
            let id = b.try_write_to_cleared(&target_name)?;
            b.set_color_clear(id, rhi_color);
            Ok(())
        })
        .map_err(crate::engine::script_pass_error_from_render_graph)?;
    Ok(())
}

fn resolve_filter_destination(
    graph: &RhiRenderGraph,
    world: &World,
    source_name: &str,
    source_format: TextureFormat,
    destination: &AcaciaRenderTarget,
    dest_name: &str,
) -> Result<FilterTarget, ScriptPassError> {
    require_color_target(destination, dest_name)?;
    if graph.resource_id(dest_name).is_some() {
        let format = require_existing_texture_format(graph, world, dest_name)?;
        return Ok(FilterTarget::Existing {
            name: dest_name.to_owned(),
            format,
        });
    }
    match destination.kind {
        TargetKind::Named(_) => Ok(FilterTarget::ColorMatching {
            name: dest_name.to_owned(),
            format: source_format,
            matching: source_name.to_owned(),
        }),
        _ => Err(ScriptPassError::UnknownTarget {
            target: dest_name.to_owned(),
        }),
    }
}

fn record_blit(
    graph: &mut RhiRenderGraph,
    world: &World,
    pass: &BlitPass,
    index: usize,
) -> Result<(), ScriptPassError> {
    let source_name = resolve_target_name(graph, pass.source())?;
    let dest_name = resolve_target_name(graph, pass.destination())?;
    require_color_target(pass.source(), &source_name)?;
    require_color_target(pass.destination(), &dest_name)?;
    if source_name == dest_name {
        return Err(ScriptPassError::SameSourceAndDestination { target: source_name });
    }
    let source_format = require_existing_texture_format(graph, world, &source_name)?;
    let target = resolve_filter_destination(
        graph,
        world,
        &source_name,
        source_format,
        pass.destination(),
        &dest_name,
    )?;
    let label = pass_label(pass.name(), "script_blit", index);
    let tint = pass.tint();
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
    add_color_matrix_pass(
        graph,
        &label,
        &source_name,
        target,
        None,
        spec,
        FilterUniformSlot::new("script_blit"),
    );
    if pass.publish_scene_color()
        && let Some(id) = graph.resource_id(&dest_name)
    {
        graph.scene_color = Some(id);
    }
    Ok(())
}

fn record_blur(
    graph: &mut RhiRenderGraph,
    world: &World,
    pass: &BlurPass,
    index: usize,
) -> Result<(), ScriptPassError> {
    let source_name = resolve_target_name(graph, pass.source())?;
    let dest_name = resolve_target_name(graph, pass.destination())?;
    require_color_target(pass.source(), &source_name)?;
    require_color_target(pass.destination(), &dest_name)?;
    if source_name == dest_name {
        return Err(ScriptPassError::SameSourceAndDestination { target: source_name });
    }
    let source_format = require_existing_texture_format(graph, world, &source_name)?;
    let dest_target = resolve_filter_destination(
        graph,
        world,
        &source_name,
        source_format,
        pass.destination(),
        &dest_name,
    )?;
    let label = pass_label(pass.name(), "script_blur", index);
    let mid_name = format!("{label}__h");
    let (_, _, width, height) = graph.viewport_rect();
    let surface_size = (width.max(1), height.max(1));

    let horizontal = SeparableBlurSpec::gaussian(BlurAxis::Horizontal, surface_size, pass.sigma());
    add_separable_blur_pass(
        graph,
        &format!("{label}_h"),
        &source_name,
        FilterTarget::ColorMatching {
            name: mid_name.clone(),
            format: source_format,
            matching: source_name.clone(),
        },
        None,
        horizontal,
        FilterUniformSlot::new("script_blur_h"),
    );

    let vertical = SeparableBlurSpec::gaussian(BlurAxis::Vertical, surface_size, pass.sigma());
    add_separable_blur_pass(
        graph,
        &format!("{label}_v"),
        &mid_name,
        dest_target,
        None,
        vertical,
        FilterUniformSlot::new("script_blur_v"),
    );
    if pass.publish_scene_color()
        && let Some(id) = graph.resource_id(&dest_name)
    {
        graph.scene_color = Some(id);
    }
    Ok(())
}

fn record_draw_material_pass(
    graph: &mut RhiRenderGraph,
    pass: &DrawMaterialPass,
    index: usize,
) -> Result<(), ScriptPassError> {
    let dest_name = resolve_target_name(graph, pass.destination())?;
    require_color_target(pass.destination(), &dest_name)?;
    if graph.resource_id(&dest_name).is_none() {
        return Err(ScriptPassError::UnknownTarget { target: dest_name });
    }
    let depth_name = match pass.depth() {
        Some(depth) => {
            let name = resolve_target_name(graph, depth)?;
            if graph.resource_id(&name).is_none() {
                return Err(ScriptPassError::UnknownTarget { target: name });
            }
            Some(name)
        }
        None => None,
    };
    let label = pass_label(pass.name(), "script_draw_material_pass", index);
    let tag = pass.tag().clone();
    let culling_mask = pass.culling_mask();
    graph
        .try_add_pass(&label, |b| {
            b.try_write_to(&dest_name)?;
            if let Some(depth) = &depth_name {
                b.try_read_depth(depth)?;
            }
            b.set_execute_with_world(move |ctx, world, resources| {
                if let Some(drawer) = world.get_resource::<ScriptMaterialPassDrawer>() {
                    drawer.draw(ctx, world, resources, &tag, culling_mask);
                }
            });
            Ok(())
        })
        .map_err(crate::engine::script_pass_error_from_render_graph)?;
    Ok(())
}
