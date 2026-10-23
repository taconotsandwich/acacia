use encase::ShaderSize;
use glam::{Mat4, UVec3, Vec2};

/// GPU-side `FroxelParams` matching the WGSL struct in `shaders/common/froxel.wgsl`.
///
/// WGSL uniform layout:
///   - `grid_size: vec3<u32>` at offset 0 (size 12, align 16).
///   - `near: f32` at offset 12 (packs into the vec3 trailing slot).
///   - `far: f32` at offset 16.
///   - 12 bytes padding so `inv_proj: mat4x4<f32>` lands at offset 32 (align 16).
///   - `inv_proj: mat4x4<f32>` at offsets 32..96.
///   - `viewport_size: vec2<f32>` at offset 96.
///   - `_padding: vec2<f32>` at offset 104.
///   - Total: 112 bytes.
#[derive(Clone, Copy, encase::ShaderType)]
pub(super) struct FroxelParamsGpu {
    pub(super) grid_size: UVec3,
    pub(super) near: f32,
    pub(super) far: f32,
    pub(super) inv_proj: Mat4,
    pub(super) viewport_size: Vec2,
    pub(super) _padding: Vec2,
}

const _: () = assert!(FroxelParamsGpu::SHADER_SIZE.get() == 112);

/// GPU-side `VolumetricParams` matching `volumetric_scatter.wgsl`.
/// FroxelParams (112) + inv_view mat4x4 (64) + 5 trailing f32 scalars,
/// padded to 208 bytes. `shadow_enabled` is a 0.0/1.0 float so the shader can branch
/// without exposing a bool through the uniform interface.
#[derive(Clone, Copy, encase::ShaderType)]
pub(super) struct VolumetricParamsGpu {
    pub(super) froxel: FroxelParamsGpu,
    pub(super) inv_view: Mat4,
    pub(super) density: f32,
    pub(super) scattering: f32,
    pub(super) absorption: f32,
    pub(super) shadow_enabled: f32,
    pub(super) anisotropy: f32,
}

const _: () = assert!(VolumetricParamsGpu::SHADER_SIZE.get() == 208);

/// GPU-side `IntegrateParams` matching `volumetric_integrate.wgsl`:
/// FroxelParams (112) + `pre_exposure` f32 at 112, padded to 128 bytes.
/// `pre_exposure` scales the integrated light into `hdr`'s pre-exposed units.
#[derive(Clone, Copy, encase::ShaderType)]
pub(super) struct IntegrateParamsGpu {
    pub(super) froxel: FroxelParamsGpu,
    pub(super) pre_exposure: f32,
}

const _: () = assert!(IntegrateParamsGpu::SHADER_SIZE.get() == 128);

impl FroxelParamsGpu {
    pub(super) fn encode(&self) -> [u8; Self::SHADER_SIZE.get() as usize] {
        // Encase skips alignment gaps; clear them so uploads are deterministic.
        let mut bytes = [0; Self::SHADER_SIZE.get() as usize];
        encase::UniformBuffer::new(bytes.as_mut_slice())
            .write(self)
            .expect("fixed uniform buffer matches shader size");
        bytes
    }
}

impl VolumetricParamsGpu {
    pub(super) fn encode(&self) -> [u8; Self::SHADER_SIZE.get() as usize] {
        // Encase skips alignment gaps; clear them so uploads are deterministic.
        let mut bytes = [0; Self::SHADER_SIZE.get() as usize];
        encase::UniformBuffer::new(bytes.as_mut_slice())
            .write(self)
            .expect("fixed uniform buffer matches shader size");
        bytes
    }
}

impl IntegrateParamsGpu {
    pub(super) fn encode(&self) -> [u8; Self::SHADER_SIZE.get() as usize] {
        // Encase skips alignment gaps; clear them so uploads are deterministic.
        let mut bytes = [0; Self::SHADER_SIZE.get() as usize];
        encase::UniformBuffer::new(bytes.as_mut_slice())
            .write(self)
            .expect("fixed uniform buffer matches shader size");
        bytes
    }
}
