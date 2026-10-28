//! Lighting on the GPU: direct light on surfaces and the indirect lighting
//! data.

mod direct;
mod indirect;
pub(crate) mod readback;

pub(crate) use indirect::reflection_assets::sky as reflection_sky;

/// An explicit uniform sky for fixtures that exercise visibility or occlusion.
pub(crate) fn uniform_sky(
    gpu: &acacia_gpu::GpuDevice,
    irradiance: f32,
) -> acacia_light3d::EnvironmentLighting {
    let mut coefficients = [[0.0f32; 4]; 9];
    coefficients[0] = [irradiance, irradiance, irradiance, 0.0];
    acacia_light3d::EnvironmentLighting {
        cube: indirect::reflection_assets::sky(gpu, glam::Vec3::ZERO).cube,
        sh: gpu
            .create_buffer_init(&acacia_gpu::api::BufferInitDescriptor {
                label: Some("uniform fixture sky"),
                contents: bytemuck::cast_slice(&coefficients),
                usage: acacia_gpu::BufferUsages::UNIFORM,
            })
            .unwrap(),
        version: 1,
    }
}
