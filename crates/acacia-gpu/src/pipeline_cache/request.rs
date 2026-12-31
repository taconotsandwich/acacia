use acacia_rhi::BindGroupLayoutEntry;

use crate::{GpuDevice, GpuError, api};
use std::sync::Arc;
pub(super) type ShaderIdentity = ([u8; 32], [u8; 32], [u8; 32]);

#[derive(Clone, PartialEq, Eq)]
enum ConstantBits {
    Bool(bool),
    I32(i32),
    U32(u32),
    F32(u32),
    F16(u16),
}

fn constant_bits(values: &[acacia_rhi::PipelineConstant]) -> Vec<(u32, ConstantBits)> {
    values
        .iter()
        .map(|value| {
            (
                value.id,
                match value.value {
                    acacia_rhi::PipelineConstantValue::Bool(value) => ConstantBits::Bool(value),
                    acacia_rhi::PipelineConstantValue::I32(value) => ConstantBits::I32(value),
                    acacia_rhi::PipelineConstantValue::U32(value) => ConstantBits::U32(value),
                    acacia_rhi::PipelineConstantValue::F16(value) => ConstantBits::F16(value),
                    acacia_rhi::PipelineConstantValue::F32(value) => ConstantBits::F32(value.to_bits()),
                },
            )
        })
        .collect()
}

#[derive(Clone, PartialEq)]
pub(super) struct RenderKey {
    layouts: Vec<Arc<[BindGroupLayoutEntry]>>,
    vertex: ShaderIdentity,
    vertex_constants: Vec<(u32, ConstantBits)>,
    fragment_constants: Option<Vec<(u32, ConstantBits)>>,
    depth_bias: Option<(u32, u32)>,
    fragment: Option<ShaderIdentity>,
    descriptor: acacia_rhi::RenderPipelineDescriptor,
}

impl RenderKey {
    pub(super) fn uses_shaders(&self, identities: &[ShaderIdentity]) -> bool {
        identities.contains(&self.vertex) || self.fragment.is_some_and(|shader| identities.contains(&shader))
    }
}

#[derive(Clone)]
pub struct RenderPipelineRequest {
    pub(super) key: RenderKey,
    pub(super) descriptor: acacia_rhi::RenderPipelineDescriptor,
    _vertex: api::ShaderModule,
    _fragment: Option<api::ShaderModule>,
    _layouts: Vec<api::BindGroupLayout>,
}

impl RenderPipelineRequest {
    pub fn new(desc: &api::RenderPipelineDescriptor<'_>) -> Result<Self, GpuError> {
        let descriptor = desc.to_rhi().map_err(GpuError::Command)?;
        let layout = desc
            .layout
            .ok_or_else(|| GpuError::Command("pipeline requires a layout".into()))?;
        // Labels and store-local/native object handles do not identify a variant.
        // Replace handles in the comparison copy; shader digests and structural
        // layouts above it supply their full identity.
        let mut comparison = descriptor.clone();
        comparison.label = None;
        comparison.bind_group_layouts.clear();
        comparison.vertex.shader = acacia_rhi::ShaderHandle::PLACEHOLDER;
        if let Some(fragment) = &mut comparison.fragment {
            fragment.shader = acacia_rhi::ShaderHandle::PLACEHOLDER;
        }
        let vertex_constants = constant_bits(&comparison.vertex.constants);
        comparison.vertex.constants.clear();
        let fragment_constants = comparison.fragment.as_mut().map(|state| {
            let values = constant_bits(&state.constants);
            state.constants.clear();
            values
        });
        let depth_bias = comparison.depth_stencil.as_mut().map(|state| {
            let bits = (state.bias.slope_scale.to_bits(), state.bias.clamp.to_bits());
            state.bias.slope_scale = 0.0;
            state.bias.clamp = 0.0;
            bits
        });
        let key = RenderKey {
            layouts: layout.retained.iter().map(|layout| layout.entries.clone()).collect(),
            vertex: desc.vertex.module.identity,
            vertex_constants,
            fragment_constants,
            depth_bias,
            fragment: desc.fragment.map(|state| state.module.identity),
            descriptor: comparison,
        };
        Ok(Self {
            key,
            descriptor,
            _vertex: desc.vertex.module.clone(),
            _fragment: desc.fragment.map(|state| state.module.clone()),
            _layouts: layout.retained.clone(),
        })
    }

    pub(super) fn check_device(&self, gpu: &GpuDevice) -> Result<(), GpuError> {
        if self._vertex.on_device(gpu)
            && self._fragment.as_ref().is_none_or(|shader| shader.on_device(gpu))
            && self._layouts.iter().all(|layout| layout.on_device(gpu))
        {
            Ok(())
        } else {
            Err(GpuError::Command(
                "pipeline uses a destroyed object or another device".into(),
            ))
        }
    }

    pub fn resolve(&self, gpu: &GpuDevice) -> Result<api::RenderPipeline, GpuError> {
        gpu.pipelines.resolve_render(gpu, self)
    }
}

#[derive(Clone, PartialEq)]
pub(super) struct ComputeKey {
    layouts: Vec<Arc<[BindGroupLayoutEntry]>>,
    shader: ShaderIdentity,
    constants: Vec<(u32, ConstantBits)>,
    descriptor: acacia_rhi::ComputePipelineDescriptor,
}

impl ComputeKey {
    pub(super) fn uses_shaders(&self, identities: &[ShaderIdentity]) -> bool {
        identities.contains(&self.shader)
    }
}

pub(super) struct ComputeRequest {
    pub key: ComputeKey,
    pub descriptor: acacia_rhi::ComputePipelineDescriptor,
    pub _shader: api::ShaderModule,
    pub _layouts: Vec<api::BindGroupLayout>,
}

impl ComputeRequest {
    pub fn check_device(&self, gpu: &GpuDevice) -> Result<(), GpuError> {
        if self._shader.on_device(gpu) && self._layouts.iter().all(|layout| layout.on_device(gpu)) {
            Ok(())
        } else {
            Err(GpuError::Command(
                "pipeline uses a destroyed object or another device".into(),
            ))
        }
    }

    pub fn new(desc: &api::ComputePipelineDescriptor<'_>) -> Result<Self, GpuError> {
        let descriptor = desc.to_rhi().map_err(GpuError::Command)?;
        let layout = desc
            .layout
            .ok_or_else(|| GpuError::Command("pipeline requires a layout".into()))?;
        let mut comparison = descriptor.clone();
        comparison.label = None;
        comparison.bind_group_layouts.clear();
        comparison.shader = acacia_rhi::ShaderHandle::PLACEHOLDER;
        let constants = constant_bits(&comparison.constants);
        comparison.constants.clear();
        let key = ComputeKey {
            layouts: layout.retained.iter().map(|layout| layout.entries.clone()).collect(),
            shader: desc.module.identity,
            constants,
            descriptor: comparison,
        };
        Ok(Self {
            key,
            descriptor,
            _shader: desc.module.clone(),
            _layouts: layout.retained.clone(),
        })
    }
}

#[cfg(test)]
#[path = "../tests/pipeline_cache/request.rs"]
mod tests;
