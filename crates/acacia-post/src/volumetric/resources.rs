/// Bytes per froxel cell: `vec4<f32>` = 16 bytes.
const BYTES_PER_CELL: u64 = 16;

/// Byte size of the WGSL `ShadowUniforms` struct used by the scatter shader.
/// Matches the Rust `ShadowBuffer` struct in `acacia-render::shadow` (5488
/// bytes). Used to size the zeroed fallback buffer when shadow infrastructure
/// is absent.
const SHADOW_UNIFORMS_BYTES: usize = 5488;

/// Resolve the active camera's projection matrix and near/far planes, mirroring
/// `active_camera_projection` in `ssao.rs`/`ssr.rs`.
fn active_camera_projection(world: &World) -> (Mat4, f32, f32) {
    let mut selected: Option<(i32, Mat4, f32, f32)> = None;
    world.query_each::<(&Camera3D, &GlobalTransform3D), IncludeInactive, ()>(|(_, (camera, _))| {
        if !camera.enabled {
            return;
        }
        if selected
            .as_ref()
            .is_some_and(|(priority, _, _, _)| *priority >= camera.priority)
        {
            return;
        }
        selected = Some((
            camera.priority,
            camera.projection_matrix(),
            camera.near(),
            camera.far(),
        ));
    });

    selected
        .map(|(_, proj, near, far)| (proj, near, far))
        .unwrap_or((Mat4::IDENTITY, 0.1, 100.0))
}

/// Resolve the active camera's view matrix (or identity if no camera is
/// configured). Used by the scatter pass to convert view-space froxel
/// positions to world-space for shadow projection.
fn active_camera_view(world: &World) -> Mat4 {
    let mut selected: Option<(i32, Mat4)> = None;
    world.query_each::<(&Camera3D, &GlobalTransform3D), IncludeInactive, ()>(|(_, (camera, transform))| {
        if !camera.enabled {
            return;
        }
        if selected
            .as_ref()
            .is_some_and(|(priority, _)| *priority >= camera.priority)
        {
            return;
        }
        selected = Some((camera.priority, camera.view_matrix(transform)));
    });

    selected.map(|(_, view)| view).unwrap_or(Mat4::IDENTITY)
}

struct VolumetricShaderPackages {
    cluster_params: Option<ShaderArtifactPackage>,
    scatter: Option<ShaderArtifactPackage>,
    scatter_clustered: Option<ShaderArtifactPackage>,
    integrate: Option<ShaderArtifactPackage>,
}

impl VolumetricShaderPackages {
    fn from_world(world: &World) -> Self {
        let mut clustered = std::collections::BTreeSet::new();
        clustered.insert("CLUSTERED_LIGHTS".to_string());
        Self {
            cluster_params: crate::shader_package::fixed(world, "volumetric_cluster_params"),
            scatter: crate::shader_package::fixed(world, "volumetric_scatter"),
            scatter_clustered: crate::shader_package::variant(
                world,
                "volumetric_scatter",
                clustered,
            ),
            integrate: crate::shader_package::fixed(world, "volumetric_integrate"),
        }
    }

    fn scatter(&self, clustered: bool) -> Option<&ShaderArtifactPackage> {
        if clustered {
            self.scatter_clustered.as_ref()
        } else {
            self.scatter.as_ref()
        }
    }
}

/// Byte size of the WGSL `ForwardPlusParams` struct (12 * u32 = 48 bytes),
/// matching `ForwardPlusParamsGpu` in `acacia-material::forward_plus`.
const FORWARD_PLUS_PARAMS_BYTES: u64 = 48;
