use std::num::NonZeroU32;

use acacia_rhi::{PipelineConstant, PipelineConstantType, PipelineConstantValue};

use super::{
    BindGroupLayout, ColorTargetState, ComputePipeline, DepthStencilState, MultisampleState,
    PipelineLayout, PrimitiveState, RenderPipeline, ShaderModule, ShaderStage, VertexAttribute,
    VertexStepMode,
};

#[derive(Debug, Clone, Copy)]
pub struct PipelineCompilationOptions<'a> {
    pub constants: &'a [(&'a str, f64)],
    pub zero_initialize_workgroup_memory: bool,
}

impl Default for PipelineCompilationOptions<'_> {
    fn default() -> Self {
        Self {
            constants: &[],
            zero_initialize_workgroup_memory: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct VertexBufferLayout<'a> {
    pub array_stride: u64,
    pub step_mode: VertexStepMode,
    pub attributes: &'a [VertexAttribute],
}

impl VertexBufferLayout<'_> {
    fn to_rhi(self) -> acacia_rhi::VertexBufferLayout {
        acacia_rhi::VertexBufferLayout {
            array_stride: self.array_stride,
            step_mode: self.step_mode,
            attributes: self.attributes.to_vec(),
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct PipelineLayoutDescriptor<'a> {
    pub label: Option<&'a str>,
    pub bind_group_layouts: &'a [Option<&'a BindGroupLayout>],
    pub immediate_size: u32,
}

impl PipelineLayoutDescriptor<'_> {
    pub(crate) fn build(self) -> Result<PipelineLayout, String> {
        let bind_group_layouts = self
            .bind_group_layouts
            .iter()
            .enumerate()
            .map(|(index, layout)| {
                let layout = layout
                    .ok_or_else(|| format!("pipeline bind group layout {index} is absent"))?;
                if layout.is_destroyed() {
                    return Err(format!("pipeline bind group layout {index} is destroyed"));
                }
                Ok(layout.raw())
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok(PipelineLayout {
            bind_group_layouts,
            immediate_size: self.immediate_size,
            retained: self
                .bind_group_layouts
                .iter()
                .flatten()
                .map(|layout| (*layout).clone())
                .collect(),
        })
    }
}

#[derive(Debug, Clone, Copy)]
pub struct VertexState<'a> {
    pub module: &'a ShaderModule,
    pub entry_point: Option<&'a str>,
    pub compilation_options: PipelineCompilationOptions<'a>,
    pub buffers: &'a [VertexBufferLayout<'a>],
}

#[derive(Debug, Clone, Copy)]
pub struct FragmentState<'a> {
    pub module: &'a ShaderModule,
    pub entry_point: Option<&'a str>,
    pub compilation_options: PipelineCompilationOptions<'a>,
    pub targets: &'a [Option<ColorTargetState>],
}

#[derive(Debug, Clone, Copy)]
pub struct RenderPipelineDescriptor<'a> {
    pub label: Option<&'a str>,
    pub layout: Option<&'a PipelineLayout>,
    pub vertex: VertexState<'a>,
    pub primitive: PrimitiveState,
    pub depth_stencil: Option<DepthStencilState>,
    pub multisample: MultisampleState,
    pub fragment: Option<FragmentState<'a>>,
    pub multiview_mask: Option<NonZeroU32>,
    pub cache: Option<&'a PipelineCacheData>,
}

impl RenderPipelineDescriptor<'_> {
    pub(crate) fn to_rhi(self) -> Result<acacia_rhi::RenderPipelineDescriptor, String> {
        let layout = self
            .layout
            .ok_or_else(|| "Acacia pipelines require an explicit layout".to_string())?;
        let vertex = acacia_rhi::VertexState {
            shader: self.vertex.module.raw(),
            entry_point: self
                .vertex
                .module
                .entry(ShaderStage::Vertex, self.vertex.entry_point)?,
            buffers: self
                .vertex
                .buffers
                .iter()
                .copied()
                .map(VertexBufferLayout::to_rhi)
                .collect(),
            constants: pipeline_constants(
                self.vertex.module,
                self.vertex.compilation_options.constants,
            )?,
        };
        let fragment = self
            .fragment
            .map(|fragment| {
                Ok::<_, String>(acacia_rhi::FragmentState {
                    shader: fragment.module.raw(),
                    entry_point: fragment
                        .module
                        .entry(ShaderStage::Fragment, fragment.entry_point)?,
                    targets: fragment.targets.to_vec(),
                    constants: pipeline_constants(
                        fragment.module,
                        fragment.compilation_options.constants,
                    )?,
                })
            })
            .transpose()?;
        Ok(acacia_rhi::RenderPipelineDescriptor {
            label: self.label.map(str::to_string),
            bind_group_layouts: layout.bind_group_layouts.clone(),
            immediate_data_size: layout.immediate_size,
            vertex,
            primitive: self.primitive,
            depth_stencil: self.depth_stencil,
            multisample: self.multisample,
            fragment,
            multiview_mask: self.multiview_mask.map(NonZeroU32::get),
        })
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ComputePipelineDescriptor<'a> {
    pub label: Option<&'a str>,
    pub layout: Option<&'a PipelineLayout>,
    pub module: &'a ShaderModule,
    pub entry_point: Option<&'a str>,
    pub compilation_options: PipelineCompilationOptions<'a>,
    pub cache: Option<&'a PipelineCacheData>,
}

impl ComputePipelineDescriptor<'_> {
    pub(crate) fn to_rhi(self) -> Result<acacia_rhi::ComputePipelineDescriptor, String> {
        let layout = self
            .layout
            .ok_or_else(|| "Acacia pipelines require an explicit layout".to_string())?;
        Ok(acacia_rhi::ComputePipelineDescriptor {
            label: self.label.map(str::to_string),
            bind_group_layouts: layout.bind_group_layouts.clone(),
            immediate_data_size: layout.immediate_size,
            shader: self.module.raw(),
            entry_point: self.module.entry(ShaderStage::Compute, self.entry_point)?,
            constants: pipeline_constants(self.module, self.compilation_options.constants)?,
        })
    }
}

#[derive(Debug)]
pub struct PipelineCacheData;

fn pipeline_constants(
    shader: &ShaderModule,
    values: &[(&str, f64)],
) -> Result<Vec<PipelineConstant>, String> {
    let mut constants = values
        .iter()
        .map(|(name, value)| {
            let (id, ty) = shader
                .overrides
                .get(*name)
                .copied()
                .or_else(|| {
                    name.parse::<u32>().ok().and_then(|id| {
                        shader
                            .overrides
                            .values()
                            .find(|(known_id, _)| *known_id == id)
                            .map(|(_, ty)| (id, *ty))
                    })
                })
                .ok_or_else(|| format!("shader has no override named '{name}'"))?;
            Ok(PipelineConstant {
                id,
                value: constant_value(ty, *value)?,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    constants.sort_by_key(|constant| constant.id);
    if constants.windows(2).any(|pair| pair[0].id == pair[1].id) {
        return Err("pipeline constant is specified more than once".to_string());
    }
    Ok(constants)
}

fn constant_value(ty: PipelineConstantType, value: f64) -> Result<PipelineConstantValue, String> {
    if !value.is_finite() {
        return Err("pipeline constant is not finite".to_string());
    }
    match ty {
        PipelineConstantType::Bool if value == 0.0 || value == 1.0 => {
            Ok(PipelineConstantValue::Bool(value != 0.0))
        }
        PipelineConstantType::I32
            if value.fract() == 0.0 && value >= i32::MIN as f64 && value <= i32::MAX as f64 =>
        {
            Ok(PipelineConstantValue::I32(value as i32))
        }
        PipelineConstantType::U32
            if value.fract() == 0.0 && value >= 0.0 && value <= u32::MAX as f64 =>
        {
            Ok(PipelineConstantValue::U32(value as u32))
        }
        PipelineConstantType::F32 if value >= f32::MIN as f64 && value <= f32::MAX as f64 => {
            Ok(PipelineConstantValue::F32(value as f32))
        }
        PipelineConstantType::F16 => Err(
            "f16 pipeline constants must be baked into the shader artifact at build time"
                .to_string(),
        ),
        _ => Err(format!(
            "pipeline constant value {value} cannot represent {ty:?}"
        )),
    }
}

impl From<RenderPipeline> for acacia_rhi::RenderPipelineHandle {
    fn from(value: RenderPipeline) -> Self {
        value.raw()
    }
}

impl From<ComputePipeline> for acacia_rhi::ComputePipelineHandle {
    fn from(value: ComputePipeline) -> Self {
        value.raw()
    }
}
