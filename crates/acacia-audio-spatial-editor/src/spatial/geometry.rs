//! The world-space math the gizmos draw and drag with.

use acacia_core::{NodePose2D, NodePose3D};
use glam::{Affine2, Mat4, Quat, Vec2, Vec3};

pub(crate) type Color = [f32; 4];

/// An sRGB color from byte channels at `alpha`: the gizmos draw in the
/// editor theme's viewport colors.
pub(crate) const fn srgb(red: u8, green: u8, blue: u8, alpha: f32) -> Color {
    [red as f32 / 255.0, green as f32 / 255.0, blue as f32 / 255.0, alpha]
}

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

/// Where a 3D node sits in the world. `position` and `rotation` serve audio
/// sources/listeners/emitters, while `scale` serves co-located `Zone3D` bounds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Pose {
    pub(crate) position: Vec3,
    pub(crate) rotation: Quat,
    pub(crate) scale: Vec3,
}

impl Pose {
    /// A 3D pose with unit scale at `position` and `rotation`.
    #[cfg(test)]
    pub(crate) const fn from_tr(position: Vec3, rotation: Quat) -> Self {
        Self {
            position,
            rotation,
            scale: Vec3::ONE,
        }
    }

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
        let (scale, rotation, position) = matrix.to_scale_rotation_translation();
        Self {
            position,
            rotation,
            scale,
        }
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

/// Where a 2D node sits in the XY world plane, preserving world `scale` for co-located `Zone2D`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Pose2D {
    pub(crate) position: Vec2,
    pub(crate) rotation: f32,
    pub(crate) scale: Vec2,
}

impl Pose2D {
    /// A 2D pose with unit scale.
    #[cfg(test)]
    pub(crate) const fn from_tr(position: Vec2, rotation: f32) -> Self {
        Self {
            position,
            rotation,
            scale: Vec2::ONE,
        }
    }

    /// Composes a 2D child-to-root transform chain into a world 2D pose.
    pub(crate) fn composed(chain: impl IntoIterator<Item = NodePose2D>) -> Self {
        let matrix = chain
            .into_iter()
            .fold(Affine2::IDENTITY, |matrix, local| local.to_affine() * matrix);
        let det = matrix.matrix2.determinant();
        let x_len = matrix.matrix2.x_axis.length();
        let y_len = matrix.matrix2.y_axis.length();
        let scale_x = if det < 0.0 { -x_len } else { x_len };
        let scale_y = y_len;
        let rotation = if x_len > 1e-6 {
            let signed_x = matrix.matrix2.x_axis / scale_x;
            signed_x.y.atan2(signed_x.x)
        } else {
            0.0
        };
        Self {
            position: matrix.translation,
            rotation,
            scale: Vec2::new(scale_x, scale_y),
        }
    }

    pub(crate) fn point(self, local: Vec2) -> Vec2 {
        self.position + Vec2::from_angle(self.rotation).rotate(local)
    }

    pub(crate) fn direction(self, local: Vec2) -> Vec2 {
        Vec2::from_angle(self.rotation).rotate(local)
    }

    pub(crate) fn to_3d(self) -> Pose {
        Pose {
            position: self.position.extend(0.0),
            rotation: Quat::from_rotation_z(self.rotation),
            scale: self.scale.extend(1.0),
        }
    }
}

/// Either a 2D or 3D world placement for a scene node.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum WorldPose {
    TwoD(Pose2D),
    ThreeD(Pose),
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
