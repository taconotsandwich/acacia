use acacia_core::engine::ToGlam;
use acacia_core::{Matrix4x4, Vector4};
use acacia_gpu::ComputeInput;
use acacia_gpu::engine::compute_input_to_parts;

use crate::error::RenderGraphError;
use crate::resource::VirtualResourceId;

use super::super::descriptors::ComputeDispatchDesc;
use super::super::graph::RenderGraph;
use super::super::handles::{GraphBufferHandle, GraphTextureHandle};
use super::super::hooks::{PassGlobals, RenderGraphComputeBridge, RenderGraphComputeInvocation};
use super::filters::push_unique;

/// What an error calls the value of a compute input: an input holds no name.
const INPUT_VALUE: &str = "compute input";

/// Pass builder for declaring inputs, outputs, shader inputs, and compute
/// dispatches inside [`RenderGraph::add_compute_pass`].
pub struct ComputePassBuilder<'g> {
    graph: &'g mut RenderGraph,
    name: String,
    texture_reads: Vec<VirtualResourceId>,
    texture_writes: Vec<VirtualResourceId>,
    buffer_reads: Vec<VirtualResourceId>,
    buffer_writes: Vec<VirtualResourceId>,
    globals: PassGlobals<ComputeInput>,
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
            allow_culling: true,
            dispatches: Vec::new(),
        }
    }

    /// Declare that this pass samples `handle`.
    pub fn read_texture(&mut self, handle: GraphTextureHandle) -> Result<(), RenderGraphError> {
        let id = self.graph.validate_texture_handle(handle)?;
        push_unique(&mut self.texture_reads, id);
        Ok(())
    }

    /// Declare that this pass writes storage texture `handle`.
    pub fn write_texture(&mut self, handle: GraphTextureHandle) -> Result<(), RenderGraphError> {
        let id = self.graph.validate_color_texture_handle(handle)?;
        push_unique(&mut self.texture_writes, id);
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

    /// Set the scalar float `input` for this pass. The pass must dispatch the
    /// shader that `input` is from.
    pub fn set_global_float(&mut self, input: ComputeInput, value: f32) -> Result<(), RenderGraphError> {
        if !value.is_finite() {
            return Err(RenderGraphError::InvalidParameterValue {
                name: INPUT_VALUE.to_owned(),
            });
        }
        self.globals.set_float(input, value);
        Ok(())
    }

    /// Set the `Vector4` `input` for this pass. The pass must dispatch the
    /// shader that `input` is from.
    pub fn set_global_vector(&mut self, input: ComputeInput, value: Vector4) -> Result<(), RenderGraphError> {
        if !value.is_finite() {
            return Err(RenderGraphError::InvalidParameterValue {
                name: INPUT_VALUE.to_owned(),
            });
        }
        self.globals.set_vector(input, value.to_glam());
        Ok(())
    }

    /// Set the `Matrix4x4` `input` for this pass. The pass must dispatch the
    /// shader that `input` is from.
    pub fn set_global_matrix(&mut self, input: ComputeInput, value: Matrix4x4) -> Result<(), RenderGraphError> {
        if !value.is_finite() {
            return Err(RenderGraphError::InvalidParameterValue {
                name: INPUT_VALUE.to_owned(),
            });
        }
        self.globals.set_matrix(input, value.to_glam());
        Ok(())
    }

    /// Bind `texture` to the sampled texture `input` for this pass and register
    /// it as a pass read. The pass must dispatch the shader that `input` is from.
    pub fn set_global_texture(
        &mut self,
        input: ComputeInput,
        texture: GraphTextureHandle,
    ) -> Result<(), RenderGraphError> {
        let id = self.graph.validate_texture_handle(texture)?;
        push_unique(&mut self.texture_reads, id);
        self.globals.set_texture(input, id);
        Ok(())
    }

    /// Control whether dead-pass elimination may cull this pass if its outputs are unread.
    pub fn allow_pass_culling(&mut self, allow: bool) {
        self.allow_culling = allow;
    }

    /// Record a compute shader dispatch.
    pub fn dispatch(&mut self, desc: ComputeDispatchDesc) -> Result<(), RenderGraphError> {
        desc.check()?;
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
        let dispatches = self.dispatches;
        if globals.keys().any(|input| {
            let (shader, _) = compute_input_to_parts(*input);
            dispatches.iter().all(|desc| desc.shader != shader)
        }) {
            return Err(RenderGraphError::ForeignInput);
        }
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
