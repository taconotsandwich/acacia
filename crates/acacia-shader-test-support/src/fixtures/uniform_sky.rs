use acacia_gpu::{GpuDevice, api};
use acacia_light3d::EnvironmentLighting;
use glam::Vec3;

pub(crate) fn uniform_sky(gpu: &GpuDevice, irradiance: f32) -> EnvironmentLighting {
    let mut coefficients = [[0.0f32; 4]; 9];
    coefficients[0] = [irradiance, irradiance, irradiance, 0.0];
    EnvironmentLighting {
        cube: crate::lighting::reflection_sky(gpu, Vec3::ZERO).cube,
        sh: gpu
            .create_buffer_init(&api::BufferInitDescriptor {
                label: Some("uniform fixture sky"),
                contents: bytemuck::cast_slice(&coefficients),
                usage: acacia_rhi::BufferUsages::UNIFORM,
            })
            .unwrap(),
        version: 1,
    }
}
