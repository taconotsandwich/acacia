//! The world-space math the gizmos draw and drag with.

use glam::{Mat4, Quat, Vec3};

/// Segments drawn for each circle.
const CIRCLE_SEGMENTS: usize = 48;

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
        (denominator > 1e-6)
            .then(|| (between.dot(axis) - cosine * between.dot(self.direction)) / denominator)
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

/// One node's authored transform.
#[derive(Clone, Copy, Debug, PartialEq, serde::Deserialize)]
pub(crate) struct LocalTransform {
    pub(crate) position: [f32; 3],
    pub(crate) rotation: [f32; 4],
    pub(crate) scale: [f32; 3],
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
    pub(crate) fn composed(chain: impl IntoIterator<Item = LocalTransform>) -> Self {
        let matrix = chain.into_iter().fold(Mat4::IDENTITY, |matrix, local| {
            Mat4::from_scale_rotation_translation(
                Vec3::from_array(local.scale),
                Quat::from_array(local.rotation).normalize(),
                Vec3::from_array(local.position),
            ) * matrix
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

/// The circle of `radius` around `center` in the plane of the unit vectors
/// `u` and `v`.
pub(crate) fn circle(
    center: Vec3,
    u: Vec3,
    v: Vec3,
    radius: f32,
    color: Color,
    out: &mut Vec<Segment>,
) {
    let point = |step: usize| {
        let angle = step as f32 / CIRCLE_SEGMENTS as f32 * std::f32::consts::TAU;
        center + (u * angle.cos() + v * angle.sin()) * radius
    };
    out.extend((0..CIRCLE_SEGMENTS).map(|step| Segment {
        from: point(step),
        to: point(step + 1),
        color,
    }));
}

/// Three circles of `radius` around `center`, across the pose's axes.
pub(crate) fn wire_sphere(
    center: Vec3,
    pose: Pose,
    radius: f32,
    color: Color,
    out: &mut Vec<Segment>,
) {
    let [x, y, z] = [Vec3::X, Vec3::Y, Vec3::Z].map(|axis| pose.direction(axis));
    for (u, v) in [(x, y), (x, z), (y, z)] {
        circle(center, u, v, radius, color, out);
    }
}

/// The twelve edges of a box of `half_extents` around `center`, turned by
/// `rotation`.
pub(crate) fn wire_box(
    center: Vec3,
    half_extents: Vec3,
    rotation: Quat,
    color: Color,
    out: &mut Vec<Segment>,
) {
    let corner = |index: usize| {
        let sign = |bit: usize| if index & bit == 0 { -1.0 } else { 1.0 };
        center + rotation * (half_extents * Vec3::new(sign(1), sign(2), sign(4)))
    };
    for from in 0..8 {
        for bit in [1, 2, 4] {
            if from & bit == 0 {
                out.push(Segment {
                    from: corner(from),
                    to: corner(from | bit),
                    color,
                });
            }
        }
    }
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
