use acacia_core::engine::ToGlam;
use acacia_core::{Matrix4x4, Vector4};

use crate::error::RenderGraphError;
use crate::resource::VirtualResourceId;

use super::super::descriptors::ComputeDispatchDesc;
use super::super::graph::RenderGraph;
use super::super::handles::{RenderBufferHandle, RenderTextureHandle};
use super::super::hooks::{PassGlobals, PassKeywords, RenderGraphComputeBridge, RenderGraphComputeInvocation};
use super::filters::{push_unique, validate_param_name};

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

    /// Bind a per-pass `Vector4` global.
    pub fn set_global_vector(&mut self, name: &str, value: Vector4) -> Result<(), RenderGraphError> {
        validate_param_name(name)?;
        if !value.is_finite() {
            return Err(RenderGraphError::InvalidParameterValue { name: name.to_owned() });
        }
        self.globals.set_vector(name, value.to_glam());
        Ok(())
    }

    /// Bind a per-pass `Matrix4x4` global.
    pub fn set_global_matrix(&mut self, name: &str, value: Matrix4x4) -> Result<(), RenderGraphError> {
        validate_param_name(name)?;
        if !value.is_finite() {
            return Err(RenderGraphError::InvalidParameterValue { name: name.to_owned() });
        }
        self.globals.set_matrix(name, value.to_glam());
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
        let texture_writes: Vec<(String, VirtualResourceId)> = self
            .texture_writes
            .iter()
            .map(|&id| (self.graph.rhi.resources[id.0 as usize].name.clone(), id))
            .collect();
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
            for &(_, id) in &texture_writes {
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
