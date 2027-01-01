use acacia_core::Frustum;
use acacia_core::engine::{ToGlam, ToScript};
use acacia_ecs::WorldTransform3D;
use acacia_render3d::Camera3D;
use glam::Vec3;

const NO_CAMERA: (Option<f32>, bool) = (None, true);

/// The active 3D camera reduced to what the particle simulation needs: the
/// world position LOD distances are measured from, and the frustum emitters are
/// tested against.
pub(crate) struct CameraView3D {
    position: Vec3,
    frustum: Frustum,
}

impl CameraView3D {
    /// Resolve the camera particle LOD and culling are measured against: the
    /// highest-priority enabled [`Camera3D`] that also has a world transform.
    ///
    /// Deliberately the same selection rule as
    /// [`acacia_render3d::frustum_cull_system`], so an emitter is culled against
    /// the very camera the mesh renderers are culled against.
    pub(crate) fn resolve<'a>(cameras: impl IntoIterator<Item = (&'a Camera3D, &'a WorldTransform3D)>) -> Option<Self> {
        let (camera, transform) = cameras.into_iter().max_by_key(|(camera, _)| camera.priority())?;
        Some(Self {
            position: transform.position().to_glam(),
            frustum: camera.frustum(transform),
        })
    }
}

/// LOD distance and frustum visibility for one 3D emitter whose bounding sphere
/// is `center` (its world position) with `radius` (see
/// [`emitter_bounding_radius`]).
pub(crate) fn emitter_lod_inputs_3d(view: Option<&CameraView3D>, center: Vec3, radius: f32) -> (Option<f32>, bool) {
    let Some(view) = view else {
        return NO_CAMERA;
    };
    (
        Some((center - view.position).length()),
        view.frustum.contains_sphere(center.to_script(), radius),
    )
}
