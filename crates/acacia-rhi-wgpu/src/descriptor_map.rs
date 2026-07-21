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

pub(crate) fn compare_function(value: acacia_rhi::CompareFunction) -> wgpu::CompareFunction {
    match value {
        acacia_rhi::CompareFunction::Never => wgpu::CompareFunction::Never,
        acacia_rhi::CompareFunction::Less => wgpu::CompareFunction::Less,
        acacia_rhi::CompareFunction::Equal => wgpu::CompareFunction::Equal,
        acacia_rhi::CompareFunction::LessEqual => wgpu::CompareFunction::LessEqual,
        acacia_rhi::CompareFunction::Greater => wgpu::CompareFunction::Greater,
        acacia_rhi::CompareFunction::NotEqual => wgpu::CompareFunction::NotEqual,
        acacia_rhi::CompareFunction::GreaterEqual => wgpu::CompareFunction::GreaterEqual,
        acacia_rhi::CompareFunction::Always => wgpu::CompareFunction::Always,
    }
}

pub(crate) fn extent(value: acacia_rhi::Extent3d) -> wgpu::Extent3d {
    wgpu::Extent3d {
        width: value.width,
        height: value.height,
        depth_or_array_layers: value.depth_or_array_layers,
    }
}
