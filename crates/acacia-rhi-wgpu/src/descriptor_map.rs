use acacia_core::CompareFunction;
use acacia_rhi::ShaderStages;

pub(crate) fn shader_stages(value: ShaderStages) -> wgpu::ShaderStages {
    let mut stages = wgpu::ShaderStages::empty();
    if value.contains(ShaderStages::VERTEX) {
        stages |= wgpu::ShaderStages::VERTEX;
    }
    if value.contains(ShaderStages::FRAGMENT) {
        stages |= wgpu::ShaderStages::FRAGMENT;
    }
    if value.contains(ShaderStages::COMPUTE) {
        stages |= wgpu::ShaderStages::COMPUTE;
    }
    stages
}

pub(crate) fn compare_function(value: CompareFunction) -> wgpu::CompareFunction {
    match value {
        CompareFunction::Never => wgpu::CompareFunction::Never,
        CompareFunction::Less => wgpu::CompareFunction::Less,
        CompareFunction::Equal => wgpu::CompareFunction::Equal,
        CompareFunction::LessEqual => wgpu::CompareFunction::LessEqual,
        CompareFunction::Greater => wgpu::CompareFunction::Greater,
        CompareFunction::NotEqual => wgpu::CompareFunction::NotEqual,
        CompareFunction::GreaterEqual => wgpu::CompareFunction::GreaterEqual,
        CompareFunction::Always => wgpu::CompareFunction::Always,
    }
}

pub(crate) fn extent(value: acacia_rhi::Extent3d) -> wgpu::Extent3d {
    wgpu::Extent3d {
        width: value.width,
        height: value.height,
        depth_or_array_layers: value.depth_or_array_layers,
    }
}

#[cfg(test)]
#[path = "tests/descriptor_map/mod.rs"]
mod tests;
