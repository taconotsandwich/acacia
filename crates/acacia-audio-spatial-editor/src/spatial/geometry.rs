//! The world-space math the gizmos draw and drag with.

use acacia_core::NodePose3D;
use glam::{Mat4, Quat, Vec3};

pub(crate) type Color = [f32; 4];

/// A pointer's ray through the scene.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Ray {
    origin: Vec3,
    direction: Vec3,
}

impl Ray {
    /// `None` for a ray with no direction.
    pub(crate) fn new(origin: [f32; 3], direction: [f32; 3]) -> Option<Self> {
        Some(Self {
            origin: Vec3::from_array(origin),
            direction: Vec3::from_array(direction).try_normalize()?,
        })
    }

    pub(crate) fn origin(self) -> Vec3 {
        self.origin
    }

    pub(crate) fn direction(self) -> Vec3 {
        self.direction
    }

    /// How far `point` is from the ray.
    pub(crate) fn distance_to(self, point: Vec3) -> f32 {
        let along = (point - self.origin).dot(self.direction).max(0.0);
        (self.origin + self.direction * along).distance(point)
    }

    /// How far along the line from `origin` in the unit direction `axis` the
    /// point nearest the ray lies. `None` when the ray runs along the line.
    pub(crate) fn nearest_on_line(self, origin: Vec3, axis: Vec3) -> Option<f32> {
        let between = self.origin - origin;
        let cosine = self.direction.dot(axis);
        let denominator = 1.0 - cosine * cosine;
        (denominator > 1e-6).then(|| (between.dot(axis) - cosine * between.dot(self.direction)) / denominator)
    }

    /// Where the ray crosses the plane through `origin` facing `normal`.
    pub(crate) fn on_plane(self, origin: Vec3, normal: Vec3) -> Option<Vec3> {
        let denominator = normal.dot(self.direction);
        if denominator.abs() < 1e-6 {
            return None;
        }
        let along = (origin - self.origin).dot(normal) / denominator;
        (along >= 0.0).then(|| self.origin + self.direction * along)
    }
}

/// Where a component sits in the world. The audio runtime reads a node's
/// position and rotation and no scale, and so do its gizmos.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Pose {
    pub(crate) position: Vec3,
    pub(crate) rotation: Quat,
}

impl Pose {
    /// The transforms of a node and then of its ancestors, composed the way
    /// the scene view composes them.
    pub(crate) fn composed(chain: impl IntoIterator<Item = NodePose3D>) -> Self {
        let matrix = chain.into_iter().fold(Mat4::IDENTITY, |matrix, local| {
            NodePose3D {
                rotation: local.rotation.normalize(),
                ..local
            }
            .to_mat4()
                * matrix
        });
        let (_, rotation, position) = matrix.to_scale_rotation_translation();
        Self { position, rotation }
    }

    pub(crate) fn point(self, local: Vec3) -> Vec3 {
        self.position + self.rotation * local
    }

    pub(crate) fn direction(self, local: Vec3) -> Vec3 {
        self.rotation * local
    }

    /// The world `point` in this pose's space.
    pub(crate) fn local(self, point: Vec3) -> Vec3 {
        self.rotation.inverse() * (point - self.position)
    }
}

/// One line of a gizmo.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Segment {
    pub(crate) from: Vec3,
    pub(crate) to: Vec3,
    pub(crate) color: Color,
}

/// A small cross at `at`, of the size a handle `eye` away reads at.
pub(crate) fn cross(at: Vec3, eye: Option<Vec3>, color: Color, out: &mut Vec<Segment>) {
    let size = eye.map_or(0.1, |eye| eye.distance(at) * 0.012);
    for axis in [Vec3::X, Vec3::Y, Vec3::Z] {
        out.push(Segment {
            from: at - axis * size,
            to: at + axis * size,
            color,
        });
    }
}
