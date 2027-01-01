use acacia_core::engine::ToGlam;
mod compute;
mod filters;

use acacia_core::{AssetRef, Matrix4x4, Vector4};
pub use compute::ComputePassBuilder;
pub(crate) use filters::finite_rhi_color;
use filters::{clone_depth_access, execute_blit, push_unique, record_blur_axis, validate_depth, validate_param_name};

use std::any::Any;

use acacia_rhi::TextureFormat as RhiTextureFormat;

use crate::error::RenderGraphError;
use crate::filters::{BlurAxis, FilterGpuCell, FilterUniformSlot};
use crate::material::Material;
use crate::resource::{ResourceSizing, VirtualResourceDesc, VirtualResourceId};

use super::descriptors::{BlitDesc, BlurDesc, ClearDesc, DrawMeshDesc, RendererListDesc};
use super::graph::RenderGraph;
use super::handles::{GraphBufferHandle, GraphTextureHandle};
use super::hooks::{
    PassGlobals, PassKeywords, RenderGraphDrawMeshInvocation, RenderGraphMaterialExecutor,
    RenderGraphRendererListInvocation,
};

pub(crate) enum RasterOp {
    Blit {
        source: VirtualResourceId,
        destination: VirtualResourceId,
        tint: Vector4,
        material: Option<AssetRef<Material>>,
        pass_index: u32,
    },
    Blur {
        source: VirtualResourceId,
        destination: VirtualResourceId,
        sigma: f32,
    },
    DrawRendererList {
        desc: Box<RendererListDesc>,
    },
    DrawMesh {
        desc: DrawMeshDesc,
    },
}

pub(super) enum DepthAccess {
    Read(VirtualResourceId),
    Write { id: VirtualResourceId, clear: Option<f32> },
}

/// Pass builder for declaring inputs, outputs, shader globals, keywords, and
/// raster commands inside [`RenderGraph::add_raster_pass`].
pub struct RasterPassBuilder<'g> {
    graph: &'g mut RenderGraph,
    name: String,
    texture_reads: Vec<VirtualResourceId>,
    color_writes: Vec<(VirtualResourceId, Option<acacia_rhi::Color>)>,
    depth: Option<DepthAccess>,
    buffer_reads: Vec<VirtualResourceId>,
    buffer_writes: Vec<VirtualResourceId>,
    globals: PassGlobals,
    keywords: PassKeywords,
    allow_culling: bool,
    pending_clear: Option<ClearDesc>,
    ops: Vec<RasterOp>,
}

impl<'g> RasterPassBuilder<'g> {
    pub(crate) fn new(graph: &'g mut RenderGraph, name: String) -> Self {
        Self {
            graph,
            name,
            texture_reads: Vec::new(),
            color_writes: Vec::new(),
            depth: None,
            buffer_reads: Vec::new(),
            buffer_writes: Vec::new(),
            globals: PassGlobals::default(),
            keywords: PassKeywords::default(),
            allow_culling: true,
            pending_clear: None,
            ops: Vec::new(),
        }
    }

    /// Declare that this pass samples `handle`.
    pub fn read_texture(&mut self, handle: GraphTextureHandle) -> Result<(), RenderGraphError> {
        let id = self.graph.validate_texture_handle(handle)?;
        push_unique(&mut self.texture_reads, id);
        Ok(())
    }

    /// Declare that this pass renders into color attachment `handle` without clearing it.
    pub fn write_color(&mut self, handle: GraphTextureHandle) -> Result<(), RenderGraphError> {
        let id = self.graph.validate_color_texture_handle(handle)?;
        self.record_color_write(id, None);
        Ok(())
    }

    /// Declare that this pass renders into color attachment `handle`, clearing it to `color`,
    /// whose numbers are linear and may exceed `1`.
    pub fn write_color_cleared(&mut self, handle: GraphTextureHandle, color: Vector4) -> Result<(), RenderGraphError> {
        let color = finite_rhi_color(color)?;
        let id = self.graph.validate_color_texture_handle(handle)?;
        self.record_color_write(id, Some(color));
        Ok(())
    }

    /// Declare that this pass depth-tests against `handle` without modifying it.
    pub fn read_depth(&mut self, handle: GraphTextureHandle) -> Result<(), RenderGraphError> {
        let id = self.graph.validate_depth_texture_handle(handle)?;
        self.depth = Some(DepthAccess::Read(id));
        Ok(())
    }

    /// Declare that this pass writes to depth attachment `handle`.
    pub fn write_depth(&mut self, handle: GraphTextureHandle) -> Result<(), RenderGraphError> {
        let id = self.graph.validate_depth_texture_handle(handle)?;
        self.depth = Some(DepthAccess::Write { id, clear: None });
        Ok(())
    }

    /// Declare that this pass clears depth attachment `handle` to `depth` and writes to it.
    pub fn write_depth_cleared(&mut self, handle: GraphTextureHandle, depth: f32) -> Result<(), RenderGraphError> {
        validate_depth(depth)?;
        let id = self.graph.validate_depth_texture_handle(handle)?;
        self.depth = Some(DepthAccess::Write { id, clear: Some(depth) });
        Ok(())
    }

    /// Declare that this pass reads buffer `handle`.
    pub fn read_buffer(&mut self, handle: GraphBufferHandle) -> Result<(), RenderGraphError> {
        let id = self.graph.validate_buffer_handle(handle)?;
        push_unique(&mut self.buffer_reads, id);
        Ok(())
    }

    /// Declare that this pass writes buffer `handle`.
    pub fn write_buffer(&mut self, handle: GraphBufferHandle) -> Result<(), RenderGraphError> {
        let id = self.graph.validate_buffer_handle(handle)?;
        push_unique(&mut self.buffer_writes, id);
        Ok(())
    }

    /// Bind a per-pass scalar float global.
    pub fn set_global_float(&mut self, name: &str, value: f32) -> Result<(), RenderGraphError> {
        validate_param_name(name)?;
        if !value.is_finite() {
            return Err(RenderGraphError::InvalidParameterValue { name: name.to_owned() });
        }
        self.globals.set_float(name.to_owned(), value);
        Ok(())
    }

    /// Bind a per-pass `Vector4` global.
    pub fn set_global_vector(&mut self, name: &str, value: Vector4) -> Result<(), RenderGraphError> {
        validate_param_name(name)?;
        if !value.is_finite() {
            return Err(RenderGraphError::InvalidParameterValue { name: name.to_owned() });
        }
        self.globals.set_vector(name.to_owned(), value.to_glam());
        Ok(())
    }

    /// Bind a per-pass `Matrix4x4` global.
    pub fn set_global_matrix(&mut self, name: &str, value: Matrix4x4) -> Result<(), RenderGraphError> {
        validate_param_name(name)?;
        if !value.is_finite() {
            return Err(RenderGraphError::InvalidParameterValue { name: name.to_owned() });
        }
        self.globals.set_matrix(name.to_owned(), value.to_glam());
        Ok(())
    }

    /// Bind a per-pass sampled texture global and register it as a pass read.
    pub fn set_global_texture(&mut self, name: &str, texture: GraphTextureHandle) -> Result<(), RenderGraphError> {
        validate_param_name(name)?;
        let id = self.graph.validate_texture_handle(texture)?;
        push_unique(&mut self.texture_reads, id);
        self.globals.set_texture(name.to_owned(), id);
        Ok(())
    }

    /// Enable or disable a shader keyword for this pass.
    pub fn set_keyword(&mut self, name: &str, enabled: bool) -> Result<(), RenderGraphError> {
        validate_param_name(name)?;
        self.keywords.set(name, enabled);
        Ok(())
    }

    /// Control whether dead-pass elimination may cull this pass if its outputs are unread.
    pub fn allow_pass_culling(&mut self, allow: bool) {
        self.allow_culling = allow;
    }

    /// Clear the pass's declared color and/or depth attachments at pass start.
    pub fn clear(&mut self, desc: ClearDesc) -> Result<(), RenderGraphError> {
        if let Some(color) = desc.color() {
            finite_rhi_color(color)?;
        }
        if let Some(depth) = desc.depth() {
            validate_depth(depth)?;
        }
        self.pending_clear = Some(match self.pending_clear {
            Some(prev) => {
                let mut merged = prev;
                if let Some(color) = desc.color() {
                    merged = merged.with_color(color);
                }
                if let Some(depth) = desc.depth() {
                    merged = merged.with_depth(depth);
                }
                merged
            }
            None => desc,
        });
        Ok(())
    }

    /// Record a fullscreen texture blit (optionally tinted or shaded with a material).
    pub fn blit(&mut self, desc: BlitDesc) -> Result<(), RenderGraphError> {
        finite_rhi_color(desc.tint())?;
        let source = self.graph.validate_color_texture_handle(desc.source())?;
        let destination = self.graph.validate_color_texture_handle(desc.destination())?;
        if source == destination {
            let target = self.graph.rhi.resources[source.0 as usize].name.clone();
            return Err(RenderGraphError::SameSourceAndDestination { target });
        }
        push_unique(&mut self.texture_reads, source);
        self.record_color_write(destination, None);
        self.ops.push(RasterOp::Blit {
            source,
            destination,
            tint: desc.tint(),
            material: desc.material(),
            pass_index: desc.pass_index(),
        });
        Ok(())
    }

    /// Record a separable Gaussian blur from `desc.source()` into `desc.destination()`.
    pub fn blur(&mut self, desc: BlurDesc) -> Result<(), RenderGraphError> {
        if !desc.sigma().is_finite() || desc.sigma() <= 0.0 {
            return Err(RenderGraphError::InvalidSigma { sigma: desc.sigma() });
        }
        let source = self.graph.validate_color_texture_handle(desc.source())?;
        let destination = self.graph.validate_color_texture_handle(desc.destination())?;
        if source == destination {
            let target = self.graph.rhi.resources[source.0 as usize].name.clone();
            return Err(RenderGraphError::SameSourceAndDestination { target });
        }
        push_unique(&mut self.texture_reads, source);
        self.record_color_write(destination, None);
        self.ops.push(RasterOp::Blur {
            source,
            destination,
            sigma: desc.sigma(),
        });
        Ok(())
    }

    /// Record a scene renderer list draw pass.
    pub fn draw_renderer_list(&mut self, desc: RendererListDesc) -> Result<(), RenderGraphError> {
        if let Some(state) = desc.override_state()
            && let Some(slope) = state.depth_bias_slope_scale()
            && !slope.is_finite()
        {
            return Err(RenderGraphError::InvalidParameterValue {
                name: "depth_bias_slope_scale".to_owned(),
            });
        }
        if let Some(view) = desc.view_matrix()
            && !view.is_finite()
        {
            return Err(RenderGraphError::InvalidParameterValue {
                name: "view_matrix".to_owned(),
            });
        }
        if let Some(proj) = desc.projection_matrix()
            && !proj.is_finite()
        {
            return Err(RenderGraphError::InvalidParameterValue {
                name: "projection_matrix".to_owned(),
            });
        }
        self.ops.push(RasterOp::DrawRendererList { desc: Box::new(desc) });
        Ok(())
    }

    /// Record a single mesh draw call.
    pub fn draw_mesh(&mut self, desc: DrawMeshDesc) -> Result<(), RenderGraphError> {
        if desc.mesh().is_nil() || desc.material().is_nil() {
            return Err(RenderGraphError::InvalidHandle);
        }
        if !desc.transform().is_finite() {
            return Err(RenderGraphError::InvalidParameterValue {
                name: "transform".to_owned(),
            });
        }
        if desc.instance_count() == 0 {
            return Err(RenderGraphError::InvalidInstanceCount { count: 0 });
        }
        self.ops.push(RasterOp::DrawMesh { desc });
        Ok(())
    }

    fn record_color_write(&mut self, id: VirtualResourceId, clear: Option<acacia_rhi::Color>) {
        if let Some((_, existing_clear)) = self.color_writes.iter_mut().find(|(res, _)| *res == id) {
            if clear.is_some() {
                *existing_clear = clear;
            }
        } else {
            self.color_writes.push((id, clear));
        }
    }

    pub(crate) fn commit(mut self) -> Result<(), RenderGraphError> {
        if let Some(clear) = self.pending_clear {
            if let Some(color) = clear.color() {
                if self.color_writes.is_empty() {
                    return Err(RenderGraphError::IncompatibleTarget {
                        target: self.name,
                        reason: "clear color requires at least one color output on the pass",
                    });
                }
                let rhi_color = finite_rhi_color(color)?;
                for (_, existing_clear) in &mut self.color_writes {
                    if existing_clear.is_none() {
                        *existing_clear = Some(rhi_color);
                    }
                }
            }
            if let Some(depth_value) = clear.depth() {
                match &mut self.depth {
                    Some(DepthAccess::Write { clear, .. }) => {
                        if clear.is_none() {
                            *clear = Some(depth_value);
                        }
                    }
                    _ => {
                        return Err(RenderGraphError::IncompatibleTarget {
                            target: self.name,
                            reason: "clear depth requires a writable depth output on the pass",
                        });
                    }
                }
            }
        }

        let has_blur = self.ops.iter().any(|op| matches!(op, RasterOp::Blur { .. }));
        if !has_blur {
            let ops = std::mem::take(&mut self.ops);
            self.commit_single_pass(
                self.name.clone(),
                self.texture_reads.clone(),
                self.color_writes.clone(),
                self.depth.as_ref().map(clone_depth_access),
                self.buffer_reads.clone(),
                self.buffer_writes.clone(),
                self.allow_culling,
                ops,
            )?;
            return Ok(());
        }

        // Split around separable blur operations so each blur lowers into its
        // horizontal and vertical passes while preserving op ordering.
        let ops = std::mem::take(&mut self.ops);
        let total_ops = ops.len();
        let mut batch: Vec<RasterOp> = Vec::new();
        let mut segment_index = 0usize;
        let mut first_segment = true;

        for (op_index, op) in ops.into_iter().enumerate() {
            let is_last = op_index + 1 == total_ops;
            match op {
                RasterOp::Blur {
                    source,
                    destination,
                    sigma,
                } => {
                    if !batch.is_empty() {
                        let seg_name = format!("{}_{}", self.name, segment_index);
                        segment_index += 1;
                        let writes = if first_segment {
                            self.color_writes.clone()
                        } else {
                            self.color_writes.iter().map(|(id, _)| (*id, None)).collect()
                        };
                        let depth = self.depth.as_ref().map(|d| match d {
                            DepthAccess::Write { id, clear } if first_segment => {
                                DepthAccess::Write { id: *id, clear: *clear }
                            }
                            DepthAccess::Write { id, .. } => DepthAccess::Write { id: *id, clear: None },
                            DepthAccess::Read(id) => DepthAccess::Read(*id),
                        });
                        self.commit_single_pass(
                            seg_name,
                            self.texture_reads.clone(),
                            writes,
                            depth,
                            self.buffer_reads.clone(),
                            self.buffer_writes.clone(),
                            true,
                            std::mem::take(&mut batch),
                        )?;
                    }
                    let pass_prefix = if total_ops == 1 {
                        self.name.clone()
                    } else {
                        let prefix = format!("{}_{}", self.name, segment_index);
                        segment_index += 1;
                        prefix
                    };
                    self.commit_blur_pair(&pass_prefix, op_index, source, destination, sigma, is_last)?;
                    first_segment = false;
                }
                other => batch.push(other),
            }
        }

        if !batch.is_empty() {
            let seg_name = format!("{}_{}", self.name, segment_index);
            let writes = if first_segment {
                self.color_writes.clone()
            } else {
                self.color_writes.iter().map(|(id, _)| (*id, None)).collect()
            };
            let depth = self.depth.as_ref().map(|d| match d {
                DepthAccess::Write { id, clear } if first_segment => DepthAccess::Write { id: *id, clear: *clear },
                DepthAccess::Write { id, .. } => DepthAccess::Write { id: *id, clear: None },
                DepthAccess::Read(id) => DepthAccess::Read(*id),
            });
            self.commit_single_pass(
                seg_name,
                self.texture_reads.clone(),
                writes,
                depth,
                self.buffer_reads.clone(),
                self.buffer_writes.clone(),
                self.allow_culling,
                batch,
            )?;
        }

        Ok(())
    }

    fn commit_blur_pair(
        &mut self,
        prefix: &str,
        op_index: usize,
        source: VirtualResourceId,
        destination: VirtualResourceId,
        sigma: f32,
        apply_keep: bool,
    ) -> Result<(), RenderGraphError> {
        let mid_format = match self.graph.rhi.resources[source.0 as usize].desc {
            VirtualResourceDesc::Texture { format, .. } => format,
            _ => match self.graph.rhi.resources[destination.0 as usize].desc {
                VirtualResourceDesc::Texture { format, .. } => format,
                _ => RhiTextureFormat::Rgba16Float,
            },
        };
        let mid_name = format!(
            "__rg_blur_{}_{}_{}_h",
            self.graph.id,
            self.graph.rhi.pass_count(),
            op_index
        );
        let mid_id = self.graph.rhi.declare_virtual_resource(
            &mid_name,
            VirtualResourceDesc::Texture {
                format: mid_format,
                sizing: ResourceSizing::Matching {
                    resource: source,
                    scale: 1.0,
                },
                dimension: acacia_rhi::TextureDimension::D2,
                depth_or_array_layers: 1,
                mip_levels: 1,
                sample_count: None,
                default_clear_color: None,
            },
        )?;

        let (_, _, width, height) = self.graph.rhi.viewport_rect();
        let fallback_size = (width.max(1), height.max(1));
        let h_label = format!("{prefix}_h");
        let v_label = format!("{prefix}_v");
        let h_cell = FilterGpuCell::new();
        let v_cell = FilterGpuCell::new();
        let h_slot = FilterUniformSlot::new("render_graph_blur_h");
        let v_slot = FilterUniformSlot::new("render_graph_blur_v");

        self.graph.rhi.try_add_pass(&h_label, |b| {
            b.read_existing_texture(source);
            b.write_existing_color(mid_id, None);
            let label = h_label.clone();
            b.set_execute_with_world(move |ctx, world, res| {
                record_blur_axis(
                    ctx,
                    world,
                    res,
                    &h_cell,
                    &h_slot,
                    source,
                    mid_id,
                    BlurAxis::Horizontal,
                    sigma,
                    fallback_size,
                    &label,
                );
            });
            Ok(())
        })?;

        let keep = apply_keep && !self.allow_culling;
        self.graph.rhi.try_add_pass(&v_label, |b| {
            b.read_existing_texture(mid_id);
            b.write_existing_color(destination, None);
            if keep {
                b.keep();
            }
            let label = v_label.clone();
            b.set_execute_with_world(move |ctx, world, res| {
                record_blur_axis(
                    ctx,
                    world,
                    res,
                    &v_cell,
                    &v_slot,
                    mid_id,
                    destination,
                    BlurAxis::Vertical,
                    sigma,
                    fallback_size,
                    &label,
                );
            });
            Ok(())
        })?;

        Ok(())
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "internal pass commit gathers validated pass declarations"
    )]
    fn commit_single_pass(
        &mut self,
        pass_name: String,
        texture_reads: Vec<VirtualResourceId>,
        color_writes: Vec<(VirtualResourceId, Option<acacia_rhi::Color>)>,
        depth: Option<DepthAccess>,
        buffer_reads: Vec<VirtualResourceId>,
        buffer_writes: Vec<VirtualResourceId>,
        allow_culling: bool,
        ops: Vec<RasterOp>,
    ) -> Result<(), RenderGraphError> {
        let color_targets: Vec<VirtualResourceId> = color_writes.iter().map(|(id, _)| *id).collect();
        let depth_target = depth.as_ref().map(|d| match d {
            DepthAccess::Read(id) | DepthAccess::Write { id, .. } => *id,
        });
        let globals = self.globals.clone();
        let keywords = self.keywords.clone();
        let native_output_rect = self.graph.rhi.native_output_rect();
        let output_upscale = self.graph.rhi.output_upscale();
        let graph_output = self.graph.rhi.output;
        let material_executor = self.graph.material_executor.clone();
        let label = pass_name.clone();

        self.graph.rhi.try_add_pass(&pass_name, |b| {
            for &id in &texture_reads {
                b.read_existing_texture(id);
            }
            for &(id, clear) in &color_writes {
                b.write_existing_color(id, clear);
            }
            if let Some(depth_access) = depth {
                match depth_access {
                    DepthAccess::Read(id) => b.read_existing_depth(id),
                    DepthAccess::Write { id, clear } => b.write_existing_depth(id, clear),
                }
            }
            for &id in &buffer_reads {
                b.read_existing_buffer(id);
            }
            for &id in &buffer_writes {
                b.write_existing_buffer(id);
            }
            if !allow_culling {
                b.keep();
            }

            let prepared_lists: Vec<Option<Box<dyn Any + Send + Sync>>> = ops
                .iter()
                .map(|op| match op {
                    RasterOp::DrawRendererList { desc } => material_executor
                        .as_ref()
                        .and_then(|executor| executor.prepare_renderer_list(b, desc)),
                    _ => None,
                })
                .collect();

            if !ops.is_empty() {
                let filter_cell = FilterGpuCell::new();
                let blit_slot = FilterUniformSlot::new("render_graph_blit");
                b.set_execute_with_world(move |ctx, world, res| {
                    for (op, prepared) in ops.iter().zip(prepared_lists.iter()) {
                        match op {
                            RasterOp::Blit {
                                source,
                                destination,
                                tint,
                                material,
                                pass_index,
                            } => {
                                execute_blit(
                                    ctx,
                                    world,
                                    res,
                                    &filter_cell,
                                    &blit_slot,
                                    *source,
                                    *destination,
                                    *tint,
                                    *material,
                                    *pass_index,
                                    &globals,
                                    &keywords,
                                    graph_output == Some(*destination),
                                    native_output_rect,
                                    output_upscale,
                                    &label,
                                );
                            }
                            RasterOp::Blur { .. } => {}
                            RasterOp::DrawRendererList { desc } => {
                                if let Some(executor) = world.get_resource::<RenderGraphMaterialExecutor>() {
                                    let invocation = RenderGraphRendererListInvocation {
                                        desc,
                                        color_targets: &color_targets,
                                        depth_target,
                                        globals: &globals,
                                        keywords: &keywords,
                                    };
                                    executor.draw_renderer_list(ctx, world, res, &invocation, prepared.as_deref());
                                } else {
                                    tracing::warn!(
                                        "{label}: RenderGraphMaterialExecutor unavailable for renderer list"
                                    );
                                }
                            }
                            RasterOp::DrawMesh { desc } => {
                                if let Some(executor) = world.get_resource::<RenderGraphMaterialExecutor>() {
                                    let invocation = RenderGraphDrawMeshInvocation {
                                        desc,
                                        color_targets: &color_targets,
                                        depth_target,
                                        globals: &globals,
                                        keywords: &keywords,
                                    };
                                    executor.draw_mesh(ctx, world, res, &invocation);
                                } else {
                                    tracing::warn!("{label}: RenderGraphMaterialExecutor unavailable for draw_mesh");
                                }
                            }
                        }
                    }
                });
            }
            Ok(())
        })?;
        Ok(())
    }
}
