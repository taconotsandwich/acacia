use super::shader_stages;
use acacia_rhi::ShaderStages;

#[test]
fn shader_stages_maps_each_flag_independently() {
    assert_eq!(shader_stages(ShaderStages::empty()), wgpu::ShaderStages::empty());
    assert_eq!(shader_stages(ShaderStages::VERTEX), wgpu::ShaderStages::VERTEX);
    assert_eq!(shader_stages(ShaderStages::FRAGMENT), wgpu::ShaderStages::FRAGMENT);
    assert_eq!(shader_stages(ShaderStages::COMPUTE), wgpu::ShaderStages::COMPUTE);
    assert_eq!(
        shader_stages(ShaderStages::VERTEX | ShaderStages::FRAGMENT | ShaderStages::COMPUTE),
        wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT | wgpu::ShaderStages::COMPUTE
    );
}
