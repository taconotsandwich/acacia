use acacia_core::engine::ToGlam;
use acacia_ecs::World;
use acacia_gpu::api::ShaderArtifactPackage;
use acacia_render3d::render_camera_3d;
use glam::{Mat4, Vec2};

use super::uniforms::FroxelParamsGpu;

/// Bytes per froxel cell: `vec4<f32>` = 16 bytes.
pub(super) const BYTES_PER_CELL: u64 = 16;

/// The fallback uses the producer's uniform size; its fields are mirrored in WGSL.
pub(super) const SHADOW_UNIFORMS_BYTES: usize = std::mem::size_of::<acacia_light3d::shadow::ShadowBuffer>();

/// Resolve the active camera's projection matrix and near/far planes, mirroring
/// `active_camera_projection` in `ssao.rs`/`ssr.rs`.
pub(super) fn active_camera_projection(world: &World) -> (Mat4, f32, f32) {
    render_camera_3d(world)
        .map(|(_, camera, _)| {
            (
                camera.projection_matrix().to_glam(),
                camera.lens().near_clip,
                camera.lens().far_clip,
            )
        })
        .unwrap_or((Mat4::IDENTITY, 0.1, 100.0))
}

/// The froxel mapping of the active camera's view frustum.
pub(super) fn froxel_params(world: &World, grid_size: [u32; 3], viewport_size: [u32; 2]) -> FroxelParamsGpu {
    let (projection, near, far) = active_camera_projection(world);
    FroxelParamsGpu {
        grid_size: grid_size.into(),
        near,
        far,
        inv_proj: projection.inverse(),
        viewport_size: Vec2::new(viewport_size[0] as f32, viewport_size[1] as f32),
        _padding: Vec2::ZERO,
    }
}

/// Resolve the active camera's view matrix (or identity if no camera is
/// configured). Used by the scatter pass to convert view-space froxel
/// positions to world-space for shadow projection.
pub(super) fn active_camera_view(world: &World) -> Mat4 {
    render_camera_3d(world)
        .map(|(_, camera, transform)| camera.view_matrix(&transform).to_glam())
        .unwrap_or(Mat4::IDENTITY)
}

pub(super) struct VolumetricShaderPackages {
    pub(super) cluster_params: Option<ShaderArtifactPackage>,
    scatter: Option<ShaderArtifactPackage>,
    scatter_clustered: Option<ShaderArtifactPackage>,
    pub(super) integrate: Option<ShaderArtifactPackage>,
}

impl VolumetricShaderPackages {
    pub(super) fn from_world(world: &World) -> Self {
        let mut clustered = std::collections::BTreeSet::new();
        clustered.insert("CLUSTERED_LIGHTS".to_string());
        Self {
            cluster_params: crate::shader_package::fixed(world, "volumetric_cluster_params"),
            scatter: crate::shader_package::fixed(world, "volumetric_scatter"),
            scatter_clustered: crate::shader_package::variant(world, "volumetric_scatter", clustered),
            integrate: crate::shader_package::fixed(world, "volumetric_integrate"),
        }
    }

    pub(super) fn scatter(&self, clustered: bool) -> Option<&ShaderArtifactPackage> {
        if clustered {
            self.scatter_clustered.as_ref()
        } else {
            self.scatter.as_ref()
        }
    }
}

/// Byte size of the light cluster params (12 * u32 = 48 bytes), matching
/// `LightClusterParamsGpu` in `acacia-material::light_clusters`.
pub(super) const LIGHT_CLUSTER_PARAMS_BYTES: u64 = 48;
