use std::any::Any;

use acacia_core::Color;
use acacia_ecs::World;
use acacia_gpu::GpuDevice;
use acacia_rhi::TextureFormat as RhiTextureFormat;
use acacia_shader::ShaderVariantCache;
use glam::{Mat4, Vec4};

use crate::context::{RenderPassContext, RenderResources};
use crate::error::RenderGraphError;
use crate::filters::{
    BlurAxis, ColorMatrixAlphaMode, ColorMatrixSpec, FilterGpu, FilterGpuCell, FilterRegion, FilterUniformSlot,
    SeparableBlurSpec, record_color_matrix, record_separable_blur,
};
use crate::resource::{ResourceSizing, VirtualResourceDesc, VirtualResourceId};

use super::descriptors::{BlitDesc, BlurDesc, ClearDesc, ComputeDispatchDesc, DrawMeshDesc, RendererListDesc};
use super::graph::RenderGraph;
use super::handles::{RenderBufferHandle, RenderTextureHandle};
use super::hooks::{
    PassGlobals, PassKeywords, RenderGraphBlitInvocation, RenderGraphCompositeBlitHook, RenderGraphComputeBridge,
    RenderGraphComputeInvocation, RenderGraphDrawMeshInvocation, RenderGraphMaterialExecutor,
    RenderGraphRendererListInvocation,
};

pub(crate) enum RasterOp {
    Blit {
        source: VirtualResourceId,
        destination: VirtualResourceId,
        tint: Color,
        material: Option<acacia_core::AssetId>,
        pass_index: u32,
    },
    Blur {
        source: VirtualResourceId,
        destination: VirtualResourceId,
        sigma: f32,
    },
    DrawRendererList {
        desc: RendererListDesc,
    },
    DrawMesh {
        desc: DrawMeshDesc,
    },
}

enum DepthAccess {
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
    pub fn read_texture(&mut self, handle: RenderTextureHandle) -> Result<(), RenderGraphError> {
        let id = self.graph.validate_texture_handle(handle)?;
        push_unique(&mut self.texture_reads, id);
        Ok(())
    }

    /// Declare that this pass renders into color attachment `handle` without clearing it.
    pub fn write_color(&mut self, handle: RenderTextureHandle) -> Result<(), RenderGraphError> {
        let id = self.graph.validate_color_texture_handle(handle)?;
        self.record_color_write(id, None);
        Ok(())
    }

    /// Declare that this pass renders into color attachment `handle`, clearing it to `color`.
    pub fn write_color_cleared(&mut self, handle: RenderTextureHandle, color: Color) -> Result<(), RenderGraphError> {
        validate_color(color)?;
        let id = self.graph.validate_color_texture_handle(handle)?;
        self.record_color_write(id, Some(to_rhi_color(color)));
        Ok(())
    }

    /// Declare that this pass depth-tests against `handle` without modifying it.
    pub fn read_depth(&mut self, handle: RenderTextureHandle) -> Result<(), RenderGraphError> {
        let id = self.graph.validate_depth_texture_handle(handle)?;
        self.depth = Some(DepthAccess::Read(id));
        Ok(())
    }

    /// Declare that this pass writes to depth attachment `handle`.
    pub fn write_depth(&mut self, handle: RenderTextureHandle) -> Result<(), RenderGraphError> {
        let id = self.graph.validate_depth_texture_handle(handle)?;
        self.depth = Some(DepthAccess::Write { id, clear: None });
        Ok(())
    }

    /// Declare that this pass clears depth attachment `handle` to `depth` and writes to it.
    pub fn write_depth_cleared(&mut self, handle: RenderTextureHandle, depth: f32) -> Result<(), RenderGraphError> {
        validate_depth(depth)?;
        let id = self.graph.validate_depth_texture_handle(handle)?;
        self.depth = Some(DepthAccess::Write { id, clear: Some(depth) });
        Ok(())
    }

    /// Declare that this pass reads buffer `handle`.
    pub fn read_buffer(&mut self, handle: RenderBufferHandle) -> Result<(), RenderGraphError> {
        let id = self.graph.validate_buffer_handle(handle)?;
        push_unique(&mut self.buffer_reads, id);
        Ok(())
    }

    /// Declare that this pass writes buffer `handle`.
    pub fn write_buffer(&mut self, handle: RenderBufferHandle) -> Result<(), RenderGraphError> {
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
        self.globals.set_float(name, value);
        Ok(())
    }

    /// Bind a per-pass `Vec4` global.
    pub fn set_global_vector(&mut self, name: &str, value: Vec4) -> Result<(), RenderGraphError> {
        validate_param_name(name)?;
        if !value.is_finite() {
            return Err(RenderGraphError::InvalidParameterValue { name: name.to_owned() });
        }
        self.globals.set_vector(name, value);
        Ok(())
    }

    /// Bind a per-pass `Mat4` global.
    pub fn set_global_matrix(&mut self, name: &str, value: Mat4) -> Result<(), RenderGraphError> {
        validate_param_name(name)?;
        if !value.is_finite() {
            return Err(RenderGraphError::InvalidParameterValue { name: name.to_owned() });
        }
        self.globals.set_matrix(name, value);
        Ok(())
    }

    /// Bind a per-pass sampled texture global and register it as a pass read.
    pub fn set_global_texture(&mut self, name: &str, texture: RenderTextureHandle) -> Result<(), RenderGraphError> {
        validate_param_name(name)?;
        let id = self.graph.validate_texture_handle(texture)?;
        push_unique(&mut self.texture_reads, id);
        self.globals.set_texture(name, id);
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
            validate_color(color)?;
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
        validate_color(desc.tint())?;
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
        self.ops.push(RasterOp::DrawRendererList { desc });
        Ok(())
    }

    /// Record a single mesh draw call.
    pub fn draw_mesh(&mut self, desc: DrawMeshDesc) -> Result<(), RenderGraphError> {
        if desc.mesh() == acacia_core::AssetId::NIL || desc.material() == acacia_core::AssetId::NIL {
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
                let rhi_color = to_rhi_color(color);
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

/// Pass builder for declaring inputs, outputs, shader globals, keywords, and
/// compute dispatches inside [`RenderGraph::add_compute_pass`].
pub struct ComputePassBuilder<'g> {
    graph: &'g mut RenderGraph,
    name: String,
    texture_reads: Vec<VirtualResourceId>,
    texture_writes: Vec<VirtualResourceId>,
    buffer_reads: Vec<VirtualResourceId>,
    buffer_writes: Vec<VirtualResourceId>,
    globals: PassGlobals,
    keywords: PassKeywords,
    allow_culling: bool,
    dispatches: Vec<ComputeDispatchDesc>,
}

impl<'g> ComputePassBuilder<'g> {
    pub(crate) fn new(graph: &'g mut RenderGraph, name: String) -> Self {
        Self {
            graph,
            name,
            texture_reads: Vec::new(),
            texture_writes: Vec::new(),
            buffer_reads: Vec::new(),
            buffer_writes: Vec::new(),
            globals: PassGlobals::default(),
            keywords: PassKeywords::default(),
            allow_culling: true,
            dispatches: Vec::new(),
        }
    }

    /// Declare that this pass samples `handle`.
    pub fn read_texture(&mut self, handle: RenderTextureHandle) -> Result<(), RenderGraphError> {
        let id = self.graph.validate_texture_handle(handle)?;
        push_unique(&mut self.texture_reads, id);
        Ok(())
    }

    /// Declare that this pass writes storage texture `handle`.
    pub fn write_texture(&mut self, handle: RenderTextureHandle) -> Result<(), RenderGraphError> {
        let id = self.graph.validate_color_texture_handle(handle)?;
        push_unique(&mut self.texture_writes, id);
        Ok(())
    }

    /// Declare that this pass reads buffer `handle`.
    pub fn read_buffer(&mut self, handle: RenderBufferHandle) -> Result<(), RenderGraphError> {
        let id = self.graph.validate_buffer_handle(handle)?;
        push_unique(&mut self.buffer_reads, id);
        Ok(())
    }

    /// Declare that this pass writes buffer `handle`.
    pub fn write_buffer(&mut self, handle: RenderBufferHandle) -> Result<(), RenderGraphError> {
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
        self.globals.set_float(name, value);
        Ok(())
    }

    /// Bind a per-pass `Vec4` global.
    pub fn set_global_vector(&mut self, name: &str, value: Vec4) -> Result<(), RenderGraphError> {
        validate_param_name(name)?;
        if !value.is_finite() {
            return Err(RenderGraphError::InvalidParameterValue { name: name.to_owned() });
        }
        self.globals.set_vector(name, value);
        Ok(())
    }

    /// Bind a per-pass `Mat4` global.
    pub fn set_global_matrix(&mut self, name: &str, value: Mat4) -> Result<(), RenderGraphError> {
        validate_param_name(name)?;
        if !value.is_finite() {
            return Err(RenderGraphError::InvalidParameterValue { name: name.to_owned() });
        }
        self.globals.set_matrix(name, value);
        Ok(())
    }

    /// Bind a per-pass sampled texture global and register it as a pass read.
    pub fn set_global_texture(&mut self, name: &str, texture: RenderTextureHandle) -> Result<(), RenderGraphError> {
        validate_param_name(name)?;
        let id = self.graph.validate_texture_handle(texture)?;
        push_unique(&mut self.texture_reads, id);
        self.globals.set_texture(name, id);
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

    /// Record a compute shader dispatch.
    pub fn dispatch(&mut self, desc: ComputeDispatchDesc) -> Result<(), RenderGraphError> {
        if desc.shader() == 0 {
            return Err(RenderGraphError::InvalidHandle);
        }
        if desc.kernel().trim().is_empty() {
            return Err(RenderGraphError::InvalidKernelName {
                name: desc.kernel().to_owned(),
            });
        }
        if desc.groups_x() == 0 || desc.groups_y() == 0 || desc.groups_z() == 0 {
            return Err(RenderGraphError::InvalidWorkgroups {
                x: desc.groups_x(),
                y: desc.groups_y(),
                z: desc.groups_z(),
            });
        }
        self.dispatches.push(desc);
        Ok(())
    }

    pub(crate) fn commit(self) -> Result<(), RenderGraphError> {
        let texture_reads = self.texture_reads;
        let texture_writes = self.texture_writes;
        let buffer_reads = self.buffer_reads;
        let buffer_writes = self.buffer_writes;
        let globals = self.globals;
        let keywords = self.keywords;
        let dispatches = self.dispatches;
        let allow_culling = self.allow_culling;
        let label = self.name.clone();

        self.graph.rhi.try_add_compute_pass(&self.name, |b| {
            for &id in &texture_reads {
                b.read_existing_texture(id);
            }
            for &id in &texture_writes {
                b.write_existing_compute_texture(id);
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
            if !dispatches.is_empty() {
                b.set_compute_execute_with_world(move |ctx, world, res| {
                    let Some(bridge) = world.get_resource::<RenderGraphComputeBridge>() else {
                        tracing::warn!("{label}: RenderGraphComputeBridge unavailable for compute dispatch");
                        return;
                    };
                    for desc in &dispatches {
                        let invocation = RenderGraphComputeInvocation {
                            desc,
                            texture_reads: &texture_reads,
                            texture_writes: &texture_writes,
                            buffer_reads: &buffer_reads,
                            buffer_writes: &buffer_writes,
                            globals: &globals,
                            keywords: &keywords,
                        };
                        bridge.dispatch(ctx, world, res, &invocation);
                    }
                });
            }
            Ok(())
        })?;
        Ok(())
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "internal blit executor receives resolved resources and pass state"
)]
fn execute_blit(
    ctx: &mut RenderPassContext<'_>,
    world: &World,
    res: &RenderResources<'_>,
    filter_cell: &FilterGpuCell,
    blit_slot: &FilterUniformSlot,
    source: VirtualResourceId,
    destination: VirtualResourceId,
    tint: Color,
    material: Option<acacia_core::AssetId>,
    pass_index: u32,
    globals: &PassGlobals,
    keywords: &PassKeywords,
    is_graph_output: bool,
    native_output_rect: (u32, u32, u32, u32),
    label: &str,
) {
    if let Some(material_id) = material {
        if let Some(executor) = world.get_resource::<RenderGraphMaterialExecutor>() {
            let invocation = RenderGraphBlitInvocation {
                source,
                destination,
                tint,
                material: material_id,
                pass_index,
                globals,
                keywords,
            };
            executor.draw_fullscreen_blit(ctx, world, res, &invocation);
        } else {
            tracing::warn!("{label}: RenderGraphMaterialExecutor unavailable for material blit");
        }
        return;
    }

    if is_graph_output
        && tint == Color::WHITE
        && globals.is_empty()
        && keywords.is_empty()
        && let Some(composite) = world.get_resource::<RenderGraphCompositeBlitHook>()
        && composite.try_blit(ctx, world, res, source, destination, native_output_rect)
    {
        return;
    }

    let Some(source_handle) = res.allocations.texture_handle(source) else {
        tracing::warn!("{label}: blit source handle unavailable");
        return;
    };
    let Ok(source_view) = res.textures.view(source_handle) else {
        tracing::warn!("{label}: blit source view unavailable");
        return;
    };
    let Some(dest_handle) = res.allocations.attachment_handle(destination) else {
        tracing::warn!("{label}: blit destination handle unavailable");
        return;
    };
    let Ok(dest_texture) = res.textures.texture(dest_handle) else {
        tracing::warn!("{label}: blit destination texture unavailable");
        return;
    };
    let Some(filters) = resolve_world_filters(world, filter_cell, res.gpu) else {
        return;
    };
    let mut region = FilterRegion::full();
    if is_graph_output {
        region = region
            .with_viewport([
                native_output_rect.0 as f32,
                native_output_rect.1 as f32,
                native_output_rect.2 as f32,
                native_output_rect.3 as f32,
            ])
            .with_scissor([
                native_output_rect.0,
                native_output_rect.1,
                native_output_rect.2,
                native_output_rect.3,
            ]);
    }
    let spec = ColorMatrixSpec {
        rows: [
            [tint.r, 0.0, 0.0, 0.0],
            [0.0, tint.g, 0.0, 0.0],
            [0.0, 0.0, tint.b, 0.0],
        ],
        alpha_scale: tint.a,
        saturation: 1.0,
        alpha_mode: ColorMatrixAlphaMode::HdrStraight,
        region,
    };
    if let Err(error) = record_color_matrix(
        ctx,
        res.gpu,
        &filters,
        blit_slot,
        dest_texture.format(),
        dest_texture.sample_count(),
        source_view,
        None,
        &spec,
    ) {
        tracing::warn!("{label}: blit failed: {error}");
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "internal separable blur executor receives resolved axis and pass resources"
)]
fn record_blur_axis(
    ctx: &mut RenderPassContext<'_>,
    world: &World,
    res: &RenderResources<'_>,
    filter_cell: &FilterGpuCell,
    uniform_slot: &FilterUniformSlot,
    source: VirtualResourceId,
    destination: VirtualResourceId,
    axis: BlurAxis,
    sigma: f32,
    fallback_size: (u32, u32),
    label: &str,
) {
    let Some(source_handle) = res.allocations.texture_handle(source) else {
        tracing::warn!("{label}: blur source handle unavailable");
        return;
    };
    let Ok(source_view) = res.textures.view(source_handle) else {
        tracing::warn!("{label}: blur source view unavailable");
        return;
    };
    let Some(dest_handle) = res.allocations.attachment_handle(destination) else {
        tracing::warn!("{label}: blur destination handle unavailable");
        return;
    };
    let Ok(dest_texture) = res.textures.texture(dest_handle) else {
        tracing::warn!("{label}: blur destination texture unavailable");
        return;
    };
    let surface_size = res
        .textures
        .texture(source_handle)
        .map(|tex| (tex.width().max(1), tex.height().max(1)))
        .unwrap_or(fallback_size);
    let Some(filters) = resolve_world_filters(world, filter_cell, res.gpu) else {
        return;
    };
    let spec = SeparableBlurSpec::gaussian(axis, surface_size, sigma);
    if let Err(error) = record_separable_blur(
        ctx,
        res.gpu,
        &filters,
        uniform_slot,
        dest_texture.format(),
        dest_texture.sample_count(),
        source_view,
        None,
        &spec,
    ) {
        tracing::warn!("{label}: blur failed: {error}");
    }
}

fn resolve_world_filters(world: &World, cell: &FilterGpuCell, gpu: &GpuDevice) -> Option<FilterGpu> {
    let Some(shaders) = world.get_resource::<ShaderVariantCache>() else {
        tracing::warn!("render graph filter pass requires ShaderVariantCache");
        return None;
    };
    match FilterGpu::resolve(Some(world), cell, gpu, &shaders) {
        Ok(filters) => Some(filters),
        Err(error) => {
            tracing::warn!("render graph filter shaders unavailable: {error}");
            None
        }
    }
}

fn clone_depth_access(access: &DepthAccess) -> DepthAccess {
    match access {
        DepthAccess::Read(id) => DepthAccess::Read(*id),
        DepthAccess::Write { id, clear } => DepthAccess::Write { id: *id, clear: *clear },
    }
}

fn push_unique(list: &mut Vec<VirtualResourceId>, id: VirtualResourceId) {
    if !list.contains(&id) {
        list.push(id);
    }
}

pub(crate) fn validate_color(color: Color) -> Result<(), RenderGraphError> {
    if !color.r.is_finite() || !color.g.is_finite() || !color.b.is_finite() || !color.a.is_finite() {
        return Err(RenderGraphError::InvalidColor);
    }
    Ok(())
}

fn validate_depth(depth: f32) -> Result<(), RenderGraphError> {
    if !depth.is_finite() || !(0.0..=1.0).contains(&depth) {
        return Err(RenderGraphError::InvalidDepth { depth });
    }
    Ok(())
}

fn validate_param_name(name: &str) -> Result<(), RenderGraphError> {
    if name.trim().is_empty() {
        return Err(RenderGraphError::InvalidParameterName { name: name.to_owned() });
    }
    Ok(())
}

pub(crate) fn to_rhi_color(color: Color) -> acacia_rhi::Color {
    acacia_rhi::Color {
        r: f64::from(color.r),
        g: f64::from(color.g),
        b: f64::from(color.b),
        a: f64::from(color.a),
    }
}
