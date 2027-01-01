use acacia_core::Vector3;
use acacia_core::engine::{ToGlam, ToScript, glam_slice};
use std::sync::Arc;

use glam::{Quat, Vec3};
use parry3d::math::{Pose, Rotation, Vector};
use parry3d::query::{PointQuery, Ray, RayCast};
use parry3d::shape::{Ball, Capsule, ConvexPolyhedron, Cuboid, Cylinder};

use crate::ZoneError;
use crate::validation::{check_non_negative_scalar, check_positive_scalar, invalid_shape, invalid_transform};

/// The geometric region a 3D zone covers.
#[derive(Debug, Clone, PartialEq, Default)]
#[non_exhaustive]
pub enum ZoneShape3D {
    #[default]
    Global,
    #[non_exhaustive]
    Box { size: Vector3 },
    #[non_exhaustive]
    Sphere { radius: f32 },
    #[non_exhaustive]
    Capsule { radius: f32, half_height: f32 },
    #[non_exhaustive]
    Cylinder { radius: f32, half_height: f32 },
    #[non_exhaustive]
    ConvexHull { points: Vec<Vector3> },
}

impl ZoneShape3D {
    /// A box centred on the zone, `size` from edge to edge.
    pub const fn cuboid(size: Vector3) -> Self {
        Self::Box { size }
    }

    /// A sphere centred on the zone.
    pub const fn sphere(radius: f32) -> Self {
        Self::Sphere { radius }
    }

    /// A capsule along the zone's Y axis, its caps `half_height` from the
    /// centre.
    pub const fn capsule(radius: f32, half_height: f32) -> Self {
        Self::Capsule { radius, half_height }
    }

    /// A flat-capped cylinder along the zone's Y axis, twice `half_height`
    /// tall.
    pub const fn cylinder(radius: f32, half_height: f32) -> Self {
        Self::Cylinder { radius, half_height }
    }

    /// The convex hull of at least four points that are not all in one plane.
    pub fn convex_hull(points: impl Into<Vec<Vector3>>) -> Self {
        Self::ConvexHull { points: points.into() }
    }

    /// Validate intrinsic authored dimensions and hull point clouds.
    pub fn validate(&self) -> Result<(), ZoneError> {
        match self {
            Self::Global => Ok(()),
            Self::Box { size } => {
                check_positive_scalar(size.x, "ZoneShape3D", "size")?;
                check_positive_scalar(size.y, "ZoneShape3D", "size")?;
                check_positive_scalar(size.z, "ZoneShape3D", "size")
            }
            Self::Sphere { radius } => check_positive_scalar(*radius, "ZoneShape3D", "radius"),
            Self::Capsule { radius, half_height } => {
                check_positive_scalar(*radius, "ZoneShape3D", "radius")?;
                check_non_negative_scalar(*half_height, "ZoneShape3D", "half_height")
            }
            Self::Cylinder { radius, half_height } => {
                check_positive_scalar(*radius, "ZoneShape3D", "radius")?;
                check_positive_scalar(*half_height, "ZoneShape3D", "half_height")
            }
            Self::ConvexHull { points } => {
                build_convex_hull(glam_slice(points), |msg| invalid_shape("ZoneShape3D", "points", msg)).map(|_| ())
            }
        }
    }
}

/// Closest point projection in world space against a prepared 3D zone.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ZoneProjection3D {
    pub point: Vec3,
    pub inside: bool,
    pub distance: f32,
}

/// World-space axis-aligned bounding box of a finite prepared 3D zone.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ZoneBounds3D {
    pub min: Vec3,
    pub max: Vec3,
}

impl ZoneBounds3D {
    pub const fn new(min: Vec3, max: Vec3) -> Self {
        Self { min, max }
    }
}

/// Prepared, scale-baked 3D zone geometry backed by `parry3d`.
#[derive(Debug, Clone)]
pub struct ZoneGeometry3D {
    shape: PreparedShape3D,
}

#[derive(Debug, Clone)]
enum PreparedShape3D {
    Global,
    Box { pose: Pose, cuboid: Cuboid },
    Sphere { pose: Pose, ball: Ball },
    Capsule { pose: Pose, capsule: Capsule },
    Cylinder { pose: Pose, cylinder: Cylinder },
    ConvexHull { pose: Pose, hull: Arc<ConvexPolyhedron> },
}

impl ZoneGeometry3D {
    /// Prepare a `ZoneShape3D` placed by translation, rotation quaternion, and scale.
    pub fn prepare(shape: &ZoneShape3D, translation: Vec3, rotation: Quat, scale: Vec3) -> Result<Self, ZoneError> {
        if matches!(shape, ZoneShape3D::Global) {
            return Ok(Self {
                shape: PreparedShape3D::Global,
            });
        }
        shape.validate()?;
        if !translation.is_finite() {
            return Err(invalid_transform(
                "ZoneGeometry3D",
                "translation",
                "translation must contain only finite coordinates",
            ));
        }
        let rot_len_sq = rotation.length_squared();
        if !rotation.is_finite() || !rot_len_sq.is_finite() || rot_len_sq <= 1e-24 {
            return Err(invalid_transform(
                "ZoneGeometry3D",
                "rotation",
                "rotation quaternion must be finite and non-zero",
            ));
        }
        let unit = rotation / rot_len_sq.sqrt();
        if !unit.is_finite() {
            return Err(invalid_transform(
                "ZoneGeometry3D",
                "rotation",
                "normalized rotation quaternion must be finite",
            ));
        }
        if !scale.is_finite() {
            return Err(invalid_transform(
                "ZoneGeometry3D",
                "scale",
                "scale must contain only finite axes",
            ));
        }
        let pose = Pose::from_parts(
            to_parry(translation),
            Rotation::from_xyzw(unit.x, unit.y, unit.z, unit.w),
        );
        let prepared = match shape {
            ZoneShape3D::Global => PreparedShape3D::Global,
            ZoneShape3D::Box { size } => {
                if scale.x == 0.0 || scale.y == 0.0 || scale.z == 0.0 {
                    return Err(invalid_transform(
                        "ZoneGeometry3D",
                        "scale",
                        "box requires non-zero x, y, and z scale axes",
                    ));
                }
                let half = (size.to_glam() * scale.abs()) * 0.5;
                if !half.is_finite() || half.x <= 0.0 || half.y <= 0.0 || half.z <= 0.0 {
                    return Err(invalid_transform(
                        "ZoneGeometry3D",
                        "scale",
                        "scaled box half-extents must be finite and positive",
                    ));
                }
                PreparedShape3D::Box {
                    pose,
                    cuboid: Cuboid::new(to_parry(half)),
                }
            }
            ZoneShape3D::Sphere { radius } => {
                let scale_radius = scale.abs().max_element();
                if scale_radius == 0.0 {
                    return Err(invalid_transform(
                        "ZoneGeometry3D",
                        "scale",
                        "sphere requires at least one non-zero scale axis",
                    ));
                }
                let scaled_radius = *radius * scale_radius;
                if !scaled_radius.is_finite() || scaled_radius <= 0.0 {
                    return Err(invalid_transform(
                        "ZoneGeometry3D",
                        "scale",
                        "scaled sphere radius must be finite and positive",
                    ));
                }
                PreparedShape3D::Sphere {
                    pose,
                    ball: Ball::new(scaled_radius),
                }
            }
            ZoneShape3D::Capsule { radius, half_height } => {
                let radial_scale = scale.x.abs().max(scale.z.abs());
                if radial_scale == 0.0 || (*half_height > 0.0 && scale.y == 0.0) {
                    return Err(invalid_transform(
                        "ZoneGeometry3D",
                        "scale",
                        "capsule requires non-zero horizontal scale and non-zero y scale for non-zero half-height",
                    ));
                }
                let scaled_radius = *radius * radial_scale;
                let scaled_half_height = *half_height * scale.y.abs();
                if !scaled_radius.is_finite() || scaled_radius <= 0.0 || !scaled_half_height.is_finite() {
                    return Err(invalid_transform(
                        "ZoneGeometry3D",
                        "scale",
                        "scaled capsule dimensions must be finite and positive",
                    ));
                }
                if scaled_half_height == 0.0 {
                    PreparedShape3D::Sphere {
                        pose,
                        ball: Ball::new(scaled_radius),
                    }
                } else {
                    PreparedShape3D::Capsule {
                        pose,
                        capsule: Capsule::new_y(scaled_half_height, scaled_radius),
                    }
                }
            }
            ZoneShape3D::Cylinder { radius, half_height } => {
                let radial_scale = scale.x.abs().max(scale.z.abs());
                if radial_scale == 0.0 || scale.y == 0.0 {
                    return Err(invalid_transform(
                        "ZoneGeometry3D",
                        "scale",
                        "cylinder requires non-zero horizontal scale and non-zero y scale",
                    ));
                }
                let scaled_radius = *radius * radial_scale;
                let scaled_half_height = *half_height * scale.y.abs();
                if !scaled_radius.is_finite()
                    || scaled_radius <= 0.0
                    || !scaled_half_height.is_finite()
                    || scaled_half_height <= 0.0
                {
                    return Err(invalid_transform(
                        "ZoneGeometry3D",
                        "scale",
                        "scaled cylinder dimensions must be finite and positive",
                    ));
                }
                PreparedShape3D::Cylinder {
                    pose,
                    cylinder: Cylinder::new(scaled_half_height, scaled_radius),
                }
            }
            ZoneShape3D::ConvexHull { points } => {
                if scale.x == 0.0 || scale.y == 0.0 || scale.z == 0.0 {
                    return Err(invalid_transform(
                        "ZoneGeometry3D",
                        "scale",
                        "convex hull requires non-zero x, y, and z scale axes",
                    ));
                }
                let scaled: Vec<Vec3> = points.iter().map(|p| p.to_glam() * scale).collect();
                let hull = build_convex_hull(&scaled, |msg| invalid_transform("ZoneGeometry3D", "scale", msg))?;
                PreparedShape3D::ConvexHull {
                    pose,
                    hull: Arc::new(hull),
                }
            }
        };
        Ok(Self { shape: prepared })
    }

    /// Project a world-space point onto this zone.
    pub fn project(&self, point: Vec3) -> ZoneProjection3D {
        let proj = match &self.shape {
            PreparedShape3D::Global => {
                return ZoneProjection3D {
                    point,
                    inside: true,
                    distance: 0.0,
                };
            }
            PreparedShape3D::Box { pose, cuboid } => cuboid.project_point(pose, to_parry(point), true),
            PreparedShape3D::Sphere { pose, ball } => ball.project_point(pose, to_parry(point), true),
            PreparedShape3D::Capsule { pose, capsule } => capsule.project_point(pose, to_parry(point), true),
            PreparedShape3D::Cylinder { pose, cylinder } => cylinder.project_point(pose, to_parry(point), true),
            PreparedShape3D::ConvexHull { pose, hull } => hull.project_point(pose, to_parry(point), true),
        };
        if proj.is_inside {
            return ZoneProjection3D {
                point,
                inside: true,
                distance: 0.0,
            };
        }
        let projected = from_parry(proj.point);
        let distance = point.distance(projected);
        if distance == 0.0 {
            ZoneProjection3D {
                point,
                inside: true,
                distance: 0.0,
            }
        } else {
            ZoneProjection3D {
                point: projected,
                inside: false,
                distance,
            }
        }
    }

    /// Finite world-space AABB, or `None` for global zones.
    pub fn bounds(&self) -> Option<ZoneBounds3D> {
        let aabb = match &self.shape {
            PreparedShape3D::Global => return None,
            PreparedShape3D::Box { pose, cuboid } => cuboid.aabb(pose),
            PreparedShape3D::Sphere { pose, ball } => ball.aabb(pose),
            PreparedShape3D::Capsule { pose, capsule } => capsule.aabb(pose),
            PreparedShape3D::Cylinder { pose, cylinder } => cylinder.aabb(pose),
            PreparedShape3D::ConvexHull { pose, hull } => hull.aabb(pose),
        };
        Some(ZoneBounds3D::new(from_parry(aabb.mins), from_parry(aabb.maxs)))
    }

    #[doc(hidden)]
    pub const MAX_TRAVERSAL_DEPTH: u32 = 32;

    #[doc(hidden)]
    pub fn is_global(&self) -> bool {
        matches!(self.shape, PreparedShape3D::Global)
    }

    #[doc(hidden)]
    pub fn is_portal_shape(&self) -> bool {
        matches!(self.shape, PreparedShape3D::Box { .. } | PreparedShape3D::Sphere { .. })
    }

    #[doc(hidden)]
    pub fn center(&self) -> Option<Vec3> {
        match &self.shape {
            PreparedShape3D::Global => None,
            PreparedShape3D::Box { pose, .. }
            | PreparedShape3D::Sphere { pose, .. }
            | PreparedShape3D::Capsule { pose, .. }
            | PreparedShape3D::Cylinder { pose, .. }
            | PreparedShape3D::ConvexHull { pose, .. } => Some(from_parry(pose.translation)),
        }
    }

    #[doc(hidden)]
    pub fn box_placement(&self) -> Option<(Vec3, Vec3, Quat)> {
        if let PreparedShape3D::Box { pose, cuboid } = &self.shape {
            Some((
                from_parry(pose.translation),
                from_parry(cuboid.half_extents),
                Quat::from_xyzw(pose.rotation.x, pose.rotation.y, pose.rotation.z, pose.rotation.w),
            ))
        } else {
            None
        }
    }

    #[doc(hidden)]
    pub fn ray_toi(&self, origin: Vec3, dir: Vec3, max_toi: f32, solid: bool) -> Option<f32> {
        let ray = Ray::new(to_parry(origin), to_parry(dir));
        match &self.shape {
            PreparedShape3D::Global => solid.then_some(0.0),
            PreparedShape3D::Box { pose, cuboid } => cuboid.cast_ray(pose, &ray, max_toi, solid),
            PreparedShape3D::Sphere { pose, ball } => ball.cast_ray(pose, &ray, max_toi, solid),
            PreparedShape3D::Capsule { pose, capsule } => capsule.cast_ray(pose, &ray, max_toi, solid),
            PreparedShape3D::Cylinder { pose, cylinder } => cylinder.cast_ray(pose, &ray, max_toi, solid),
            PreparedShape3D::ConvexHull { pose, hull } => hull.cast_ray(pose, &ray, max_toi, solid),
        }
    }

    #[doc(hidden)]
    pub fn internal_traversal_depth(&self) -> u32 {
        0
    }

    #[doc(hidden)]
    pub fn to_placed(&self) -> PlacedZone3D {
        let quat = |r: Rotation| [r.x, r.y, r.z, r.w];
        match &self.shape {
            PreparedShape3D::Global => PlacedZone3D::Global,
            PreparedShape3D::Box { pose, cuboid } => PlacedZone3D::Box {
                translation: from_parry(pose.translation).to_array(),
                rotation: quat(pose.rotation),
                half_extents: from_parry(cuboid.half_extents).to_array(),
            },
            PreparedShape3D::Sphere { pose, ball } => PlacedZone3D::Sphere {
                translation: from_parry(pose.translation).to_array(),
                radius: ball.radius,
            },
            PreparedShape3D::Capsule { pose, capsule } => PlacedZone3D::Capsule {
                translation: from_parry(pose.translation).to_array(),
                rotation: quat(pose.rotation),
                radius: capsule.radius,
                half_height: capsule.half_height(),
            },
            PreparedShape3D::Cylinder { pose, cylinder } => PlacedZone3D::Cylinder {
                translation: from_parry(pose.translation).to_array(),
                rotation: quat(pose.rotation),
                radius: cylinder.radius,
                half_height: cylinder.half_height,
            },
            PreparedShape3D::ConvexHull { pose, hull } => PlacedZone3D::ConvexHull {
                translation: from_parry(pose.translation).to_array(),
                rotation: quat(pose.rotation),
                points: hull.points().iter().map(|p| from_parry(*p).to_array()).collect(),
            },
        }
    }
}

#[doc(hidden)]
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum PlacedZone3D {
    Global,
    Box {
        translation: [f32; 3],
        rotation: [f32; 4],
        half_extents: [f32; 3],
    },
    Sphere {
        translation: [f32; 3],
        radius: f32,
    },
    Capsule {
        translation: [f32; 3],
        rotation: [f32; 4],
        radius: f32,
        half_height: f32,
    },
    Cylinder {
        translation: [f32; 3],
        rotation: [f32; 4],
        radius: f32,
        half_height: f32,
    },
    ConvexHull {
        translation: [f32; 3],
        rotation: [f32; 4],
        points: Vec<[f32; 3]>,
    },
}

impl PlacedZone3D {
    #[doc(hidden)]
    pub fn validate(&self) -> Result<(), ZoneError> {
        let _ = self.to_geometry()?;
        Ok(())
    }

    #[doc(hidden)]
    pub fn to_geometry(&self) -> Result<ZoneGeometry3D, ZoneError> {
        match self {
            Self::Global => Ok(ZoneGeometry3D {
                shape: PreparedShape3D::Global,
            }),
            Self::Box {
                translation,
                rotation,
                half_extents,
            } => ZoneGeometry3D::prepare(
                &ZoneShape3D::Box {
                    size: (Vec3::from_array(*half_extents) * 2.0).to_script(),
                },
                Vec3::from_array(*translation),
                Quat::from_array(*rotation),
                Vec3::ONE,
            ),
            Self::Sphere { translation, radius } => ZoneGeometry3D::prepare(
                &ZoneShape3D::Sphere { radius: *radius },
                Vec3::from_array(*translation),
                Quat::IDENTITY,
                Vec3::ONE,
            ),
            Self::Capsule {
                translation,
                rotation,
                radius,
                half_height,
            } => ZoneGeometry3D::prepare(
                &ZoneShape3D::Capsule {
                    radius: *radius,
                    half_height: *half_height,
                },
                Vec3::from_array(*translation),
                Quat::from_array(*rotation),
                Vec3::ONE,
            ),
            Self::Cylinder {
                translation,
                rotation,
                radius,
                half_height,
            } => ZoneGeometry3D::prepare(
                &ZoneShape3D::Cylinder {
                    radius: *radius,
                    half_height: *half_height,
                },
                Vec3::from_array(*translation),
                Quat::from_array(*rotation),
                Vec3::ONE,
            ),
            Self::ConvexHull {
                translation,
                rotation,
                points,
            } => ZoneGeometry3D::prepare(
                &ZoneShape3D::ConvexHull {
                    points: points.iter().copied().map(Vector3::from_array).collect(),
                },
                Vec3::from_array(*translation),
                Quat::from_array(*rotation),
                Vec3::ONE,
            ),
        }
    }
}

fn to_parry(v: Vec3) -> Vector {
    Vector::new(v.x, v.y, v.z)
}

fn from_parry(v: Vector) -> Vec3 {
    Vec3::new(v.x, v.y, v.z)
}

fn build_convex_hull(points: &[Vec3], err: fn(&str) -> ZoneError) -> Result<ConvexPolyhedron, ZoneError> {
    if points.len() < 4 {
        return Err(err("convex hull requires at least 4 points"));
    }
    let mut min = Vec3::splat(f32::INFINITY);
    let mut max = Vec3::splat(f32::NEG_INFINITY);
    for p in points {
        if !p.is_finite() {
            return Err(err("convex hull points must be finite"));
        }
        min = min.min(*p);
        max = max.max(*p);
    }
    let diag = (max - min).length();
    if !diag.is_finite() || diag <= 0.0 {
        return Err(err("convex hull points cannot collapse to a single point"));
    }

    let p0 = points[0];
    let p1 = points
        .iter()
        .copied()
        .max_by(|a, b| (*a - p0).length_squared().total_cmp(&(*b - p0).length_squared()))
        .unwrap_or(p0);
    let len01 = (p1 - p0).length();
    if len01 <= (diag * 1e-6).max(1e-6) {
        return Err(err("convex hull points are coincident"));
    }

    let edge01 = p1 - p0;
    let p2 = points
        .iter()
        .copied()
        .max_by(|a, b| {
            (*a - p0)
                .cross(edge01)
                .length_squared()
                .total_cmp(&(*b - p0).cross(edge01).length_squared())
        })
        .unwrap_or(p0);
    let cross012 = edge01.cross(p2 - p0);
    let area2 = cross012.length();
    if !area2.is_finite() || area2 <= len01 * (diag * 1e-6).max(1e-6) {
        return Err(err("convex hull points are collinear"));
    }

    let normal = cross012 / area2;
    let max_height = points
        .iter()
        .map(|p| (*p - p0).dot(normal).abs())
        .fold(0.0_f32, f32::max);
    if !max_height.is_finite() || max_height <= (diag * 1e-5).max(1e-6) {
        return Err(err("convex hull points are coplanar and enclose zero volume"));
    }

    let parry_points: Vec<Vector> = points.iter().copied().map(to_parry).collect();
    let hull = ConvexPolyhedron::from_convex_hull(&parry_points)
        .ok_or_else(|| err("failed to build 3D convex hull from points"))?;
    if hull.faces().len() < 4 || hull.vertices().len() < 4 {
        return Err(err("convex hull is degenerate"));
    }
    Ok(hull)
}
