use acacia_core::Vector2;
use acacia_core::engine::{ToGlam, ToScript, glam_slice};
use std::sync::Arc;

use glam::Vec2;
use parry2d::math::{Pose, Rotation, Vector};
use parry2d::query::{PointQuery, Ray, RayCast, distance};
use parry2d::shape::{Ball, Capsule, Cuboid, Polyline, PolylineFlags, Segment};

use crate::ZoneError;
use crate::validation::{check_non_negative_scalar, check_positive_scalar, invalid_shape, invalid_transform};

/// The geometric region a 2D zone covers.
#[derive(Debug, Clone, PartialEq, Default)]
#[non_exhaustive]
pub enum ZoneShape2D {
    #[default]
    Global,
    #[non_exhaustive]
    Rect { size: Vector2 },
    #[non_exhaustive]
    Circle { radius: f32 },
    #[non_exhaustive]
    Capsule { radius: f32, half_height: f32 },
    #[non_exhaustive]
    Polygon { points: Vec<Vector2> },
}

impl ZoneShape2D {
    /// A rectangle centred on the zone, `size` from edge to edge.
    pub const fn rect(size: Vector2) -> Self {
        Self::Rect { size }
    }

    /// A circle centred on the zone.
    pub const fn circle(radius: f32) -> Self {
        Self::Circle { radius }
    }

    /// A capsule along the zone's Y axis, its caps `half_height` from the
    /// centre.
    pub const fn capsule(radius: f32, half_height: f32) -> Self {
        Self::Capsule { radius, half_height }
    }

    /// The area inside a closed outline that does not cross itself.
    pub fn polygon(points: impl Into<Vec<Vector2>>) -> Self {
        Self::Polygon { points: points.into() }
    }

    /// Validate intrinsic authored dimensions and boundary data.
    pub fn validate(&self) -> Result<(), ZoneError> {
        match self {
            Self::Global => Ok(()),
            Self::Rect { size } => {
                check_positive_scalar(size.x, "ZoneShape2D", "size")?;
                check_positive_scalar(size.y, "ZoneShape2D", "size")
            }
            Self::Circle { radius } => check_positive_scalar(*radius, "ZoneShape2D", "radius"),
            Self::Capsule { radius, half_height } => {
                check_positive_scalar(*radius, "ZoneShape2D", "radius")?;
                check_non_negative_scalar(*half_height, "ZoneShape2D", "half_height")
            }
            Self::Polygon { points } => {
                validate_polygon_points(glam_slice(points), |msg| invalid_shape("ZoneShape2D", "points", msg))
                    .map(|_| ())
            }
        }
    }
}

/// Closest point projection in world space against a prepared 2D zone.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ZoneProjection2D {
    pub point: Vec2,
    pub inside: bool,
    pub distance: f32,
}

/// World-space axis-aligned bounding box of a finite prepared 2D zone.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ZoneBounds2D {
    pub min: Vec2,
    pub max: Vec2,
}

impl ZoneBounds2D {
    pub const fn new(min: Vec2, max: Vec2) -> Self {
        Self { min, max }
    }
}

/// Prepared, scale-baked 2D zone geometry backed by `parry2d`.
#[derive(Debug, Clone)]
pub struct ZoneGeometry2D {
    shape: PreparedShape2D,
}

#[derive(Debug, Clone)]
enum PreparedShape2D {
    Global,
    Rect { pose: Pose, cuboid: Cuboid },
    Circle { pose: Pose, ball: Ball },
    Capsule { pose: Pose, capsule: Capsule },
    Polygon { pose: Pose, polyline: Arc<Polyline> },
}

impl ZoneGeometry2D {
    /// Prepare a `ZoneShape2D` placed by translation, Z-rotation in radians, and scale.
    pub fn prepare(shape: &ZoneShape2D, translation: Vec2, rotation: f32, scale: Vec2) -> Result<Self, ZoneError> {
        if matches!(shape, ZoneShape2D::Global) {
            return Ok(Self {
                shape: PreparedShape2D::Global,
            });
        }
        shape.validate()?;
        if !translation.is_finite() {
            return Err(invalid_transform(
                "ZoneGeometry2D",
                "translation",
                "translation must contain only finite coordinates",
            ));
        }
        if !rotation.is_finite() {
            return Err(invalid_transform(
                "ZoneGeometry2D",
                "rotation",
                "rotation angle must be finite",
            ));
        }
        if !scale.is_finite() {
            return Err(invalid_transform(
                "ZoneGeometry2D",
                "scale",
                "scale must contain only finite axes",
            ));
        }
        let pose = Pose::from_parts(to_parry(translation), Rotation::from_angle(rotation));
        let prepared = match shape {
            ZoneShape2D::Global => PreparedShape2D::Global,
            ZoneShape2D::Rect { size } => {
                if scale.x == 0.0 || scale.y == 0.0 {
                    return Err(invalid_transform(
                        "ZoneGeometry2D",
                        "scale",
                        "rect requires non-zero x and y scale axes",
                    ));
                }
                let half = (size.to_glam() * scale.abs()) * 0.5;
                if !half.is_finite() || half.x <= 0.0 || half.y <= 0.0 {
                    return Err(invalid_transform(
                        "ZoneGeometry2D",
                        "scale",
                        "scaled rect half-extents must be finite and positive",
                    ));
                }
                PreparedShape2D::Rect {
                    pose,
                    cuboid: Cuboid::new(to_parry(half)),
                }
            }
            ZoneShape2D::Circle { radius } => {
                let scale_radius = scale.abs().max_element();
                if scale_radius == 0.0 {
                    return Err(invalid_transform(
                        "ZoneGeometry2D",
                        "scale",
                        "circle requires at least one non-zero scale axis",
                    ));
                }
                let scaled_radius = *radius * scale_radius;
                if !scaled_radius.is_finite() || scaled_radius <= 0.0 {
                    return Err(invalid_transform(
                        "ZoneGeometry2D",
                        "scale",
                        "scaled circle radius must be finite and positive",
                    ));
                }
                PreparedShape2D::Circle {
                    pose,
                    ball: Ball::new(scaled_radius),
                }
            }
            ZoneShape2D::Capsule { radius, half_height } => {
                let radial_scale = scale.x.abs();
                if radial_scale == 0.0 || (*half_height > 0.0 && scale.y == 0.0) {
                    return Err(invalid_transform(
                        "ZoneGeometry2D",
                        "scale",
                        "capsule requires non-zero radial x scale and non-zero y scale for non-zero half-height",
                    ));
                }
                let scaled_radius = *radius * radial_scale;
                let scaled_half_height = *half_height * scale.y.abs();
                if !scaled_radius.is_finite() || scaled_radius <= 0.0 || !scaled_half_height.is_finite() {
                    return Err(invalid_transform(
                        "ZoneGeometry2D",
                        "scale",
                        "scaled capsule dimensions must be finite and positive",
                    ));
                }
                if scaled_half_height == 0.0 {
                    PreparedShape2D::Circle {
                        pose,
                        ball: Ball::new(scaled_radius),
                    }
                } else {
                    PreparedShape2D::Capsule {
                        pose,
                        capsule: Capsule::new_y(scaled_half_height, scaled_radius),
                    }
                }
            }
            ZoneShape2D::Polygon { points } => {
                if scale.x == 0.0 || scale.y == 0.0 {
                    return Err(invalid_transform(
                        "ZoneGeometry2D",
                        "scale",
                        "polygon requires non-zero x and y scale axes",
                    ));
                }
                let mut scaled: Vec<Vec2> = points.iter().map(|p| p.to_glam() * scale).collect();
                let area = validate_polygon_points(&scaled, |msg| invalid_transform("ZoneGeometry2D", "scale", msg))?;
                if area < 0.0 {
                    scaled.reverse();
                }
                let vertices: Vec<Vector> = scaled.iter().copied().map(to_parry).collect();
                let count = vertices.len() as u32;
                let indices: Vec<[u32; 2]> = (0..count).map(|i| [i, (i + 1) % count]).collect();
                let polyline = Polyline::with_flags(vertices, Some(indices), PolylineFlags::ORIENTED);
                PreparedShape2D::Polygon {
                    pose,
                    polyline: Arc::new(polyline),
                }
            }
        };
        Ok(Self { shape: prepared })
    }

    /// Project a world-space point onto this zone.
    pub fn project(&self, point: Vec2) -> ZoneProjection2D {
        let proj = match &self.shape {
            PreparedShape2D::Global => {
                return ZoneProjection2D {
                    point,
                    inside: true,
                    distance: 0.0,
                };
            }
            PreparedShape2D::Rect { pose, cuboid } => cuboid.project_point(pose, to_parry(point), true),
            PreparedShape2D::Circle { pose, ball } => ball.project_point(pose, to_parry(point), true),
            PreparedShape2D::Capsule { pose, capsule } => capsule.project_point(pose, to_parry(point), true),
            PreparedShape2D::Polygon { pose, polyline } => polyline.project_point(pose, to_parry(point), true),
        };
        if proj.is_inside {
            return ZoneProjection2D {
                point,
                inside: true,
                distance: 0.0,
            };
        }
        let projected = from_parry(proj.point);
        let distance = point.distance(projected);
        if distance == 0.0 {
            ZoneProjection2D {
                point,
                inside: true,
                distance: 0.0,
            }
        } else {
            ZoneProjection2D {
                point: projected,
                inside: false,
                distance,
            }
        }
    }

    /// Finite world-space AABB, or `None` for global zones.
    pub fn bounds(&self) -> Option<ZoneBounds2D> {
        let aabb = match &self.shape {
            PreparedShape2D::Global => return None,
            PreparedShape2D::Rect { pose, cuboid } => cuboid.aabb(pose),
            PreparedShape2D::Circle { pose, ball } => ball.aabb(pose),
            PreparedShape2D::Capsule { pose, capsule } => capsule.aabb(pose),
            PreparedShape2D::Polygon { pose, polyline } => polyline.aabb(pose),
        };
        Some(ZoneBounds2D::new(from_parry(aabb.mins), from_parry(aabb.maxs)))
    }

    #[doc(hidden)]
    pub const MAX_TRAVERSAL_DEPTH: u32 = 32;

    #[doc(hidden)]
    pub fn is_global(&self) -> bool {
        matches!(self.shape, PreparedShape2D::Global)
    }

    #[doc(hidden)]
    pub fn is_portal_shape(&self) -> bool {
        matches!(
            self.shape,
            PreparedShape2D::Rect { .. } | PreparedShape2D::Circle { .. }
        )
    }

    #[doc(hidden)]
    pub fn center(&self) -> Option<Vec2> {
        match &self.shape {
            PreparedShape2D::Global => None,
            PreparedShape2D::Rect { pose, .. }
            | PreparedShape2D::Circle { pose, .. }
            | PreparedShape2D::Capsule { pose, .. }
            | PreparedShape2D::Polygon { pose, .. } => Some(from_parry(pose.translation)),
        }
    }

    #[doc(hidden)]
    pub fn rect_placement(&self) -> Option<(Vec2, Vec2, f32)> {
        if let PreparedShape2D::Rect { pose, cuboid } = &self.shape {
            Some((
                from_parry(pose.translation),
                from_parry(cuboid.half_extents),
                pose.rotation.angle(),
            ))
        } else {
            None
        }
    }

    #[doc(hidden)]
    pub fn for_each_polygon_edge(&self, mut visit: impl FnMut(Vec2, Vec2)) {
        if let PreparedShape2D::Polygon { pose, polyline } = &self.shape {
            for segment in polyline.segments() {
                visit(from_parry(*pose * segment.a), from_parry(*pose * segment.b));
            }
        }
    }

    #[doc(hidden)]
    pub fn ray_toi(&self, origin: Vec2, dir: Vec2, max_toi: f32, solid: bool) -> Option<f32> {
        let ray = Ray::new(to_parry(origin), to_parry(dir));
        match &self.shape {
            PreparedShape2D::Global => solid.then_some(0.0),
            PreparedShape2D::Rect { pose, cuboid } => cuboid.cast_ray(pose, &ray, max_toi, solid),
            PreparedShape2D::Circle { pose, ball } => ball.cast_ray(pose, &ray, max_toi, solid),
            PreparedShape2D::Capsule { pose, capsule } => capsule.cast_ray(pose, &ray, max_toi, solid),
            PreparedShape2D::Polygon { pose, polyline } => polyline.cast_ray(pose, &ray, max_toi, solid),
        }
    }

    #[doc(hidden)]
    pub fn internal_traversal_depth(&self) -> u32 {
        match &self.shape {
            PreparedShape2D::Polygon { polyline, .. } => polyline.bvh().subtree_depth(0),
            _ => 0,
        }
    }

    #[doc(hidden)]
    pub fn to_placed(&self) -> PlacedZone2D {
        match &self.shape {
            PreparedShape2D::Global => PlacedZone2D::Global,
            PreparedShape2D::Rect { pose, cuboid } => PlacedZone2D::Rect {
                translation: from_parry(pose.translation).to_array(),
                rotation: pose.rotation.angle(),
                half_extents: from_parry(cuboid.half_extents).to_array(),
            },
            PreparedShape2D::Circle { pose, ball } => PlacedZone2D::Circle {
                translation: from_parry(pose.translation).to_array(),
                radius: ball.radius,
            },
            PreparedShape2D::Capsule { pose, capsule } => PlacedZone2D::Capsule {
                translation: from_parry(pose.translation).to_array(),
                rotation: pose.rotation.angle(),
                radius: capsule.radius,
                half_height: capsule.half_height(),
            },
            PreparedShape2D::Polygon { pose, polyline } => PlacedZone2D::Polygon {
                translation: from_parry(pose.translation).to_array(),
                rotation: pose.rotation.angle(),
                points: polyline.vertices().iter().map(|v| [v.x, v.y]).collect(),
            },
        }
    }
}

#[doc(hidden)]
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum PlacedZone2D {
    Global,
    Rect {
        translation: [f32; 2],
        rotation: f32,
        half_extents: [f32; 2],
    },
    Circle {
        translation: [f32; 2],
        radius: f32,
    },
    Capsule {
        translation: [f32; 2],
        rotation: f32,
        radius: f32,
        half_height: f32,
    },
    Polygon {
        translation: [f32; 2],
        rotation: f32,
        points: Vec<[f32; 2]>,
    },
}

impl PlacedZone2D {
    #[doc(hidden)]
    pub fn validate(&self) -> Result<(), ZoneError> {
        let _ = self.to_geometry()?;
        Ok(())
    }

    #[doc(hidden)]
    pub fn to_geometry(&self) -> Result<ZoneGeometry2D, ZoneError> {
        match self {
            Self::Global => Ok(ZoneGeometry2D {
                shape: PreparedShape2D::Global,
            }),
            Self::Rect {
                translation,
                rotation,
                half_extents,
            } => ZoneGeometry2D::prepare(
                &ZoneShape2D::Rect {
                    size: (Vec2::from_array(*half_extents) * 2.0).to_script(),
                },
                Vec2::from_array(*translation),
                *rotation,
                Vec2::ONE,
            ),
            Self::Circle { translation, radius } => ZoneGeometry2D::prepare(
                &ZoneShape2D::Circle { radius: *radius },
                Vec2::from_array(*translation),
                0.0,
                Vec2::ONE,
            ),
            Self::Capsule {
                translation,
                rotation,
                radius,
                half_height,
            } => ZoneGeometry2D::prepare(
                &ZoneShape2D::Capsule {
                    radius: *radius,
                    half_height: *half_height,
                },
                Vec2::from_array(*translation),
                *rotation,
                Vec2::ONE,
            ),
            Self::Polygon {
                translation,
                rotation,
                points,
            } => ZoneGeometry2D::prepare(
                &ZoneShape2D::Polygon {
                    points: points.iter().copied().map(Vector2::from_array).collect(),
                },
                Vec2::from_array(*translation),
                *rotation,
                Vec2::ONE,
            ),
        }
    }
}

fn to_parry(v: Vec2) -> Vector {
    Vector::new(v.x, v.y)
}

fn from_parry(v: Vector) -> Vec2 {
    Vec2::new(v.x, v.y)
}

fn validate_polygon_points(points: &[Vec2], err: fn(&str) -> ZoneError) -> Result<f32, ZoneError> {
    let n = points.len();
    if n < 3 {
        return Err(err("polygon requires at least 3 vertices"));
    }
    let mut min = Vec2::splat(f32::INFINITY);
    let mut max = Vec2::splat(f32::NEG_INFINITY);
    for p in points {
        if !p.is_finite() {
            return Err(err("polygon vertices must be finite"));
        }
        min = min.min(*p);
        max = max.max(*p);
    }
    let diag = (max - min).length();
    if !diag.is_finite() || diag <= 0.0 {
        return Err(err("polygon vertices cannot collapse to a single point"));
    }

    let vertex_eps = (diag * 1e-6).max(1e-6);
    let vertex_eps_sq = vertex_eps * vertex_eps;
    for i in 0..n {
        for j in (i + 1)..n {
            if (points[i] - points[j]).length_squared() <= vertex_eps_sq {
                return Err(err("polygon vertices must be distinct"));
            }
        }
    }

    let origin = points[0];
    let mut area_twice = 0.0_f32;
    for i in 0..n {
        let a = points[i] - origin;
        let b = points[(i + 1) % n] - origin;
        area_twice += a.perp_dot(b);
    }
    let area = area_twice * 0.5;
    if !area.is_finite() || area.abs() <= (diag * diag * 1e-7).max(1e-12) {
        return Err(err("polygon vertices are collinear or enclose zero area"));
    }

    let intersect_eps = (diag * 1e-6).max(1e-7);
    for i in 0..n {
        let a = points[i] - origin;
        let b = points[(i + 1) % n] - origin;
        let seg_i = Segment::new(to_parry(a), to_parry(b));
        for j in (i + 1)..n {
            let c = points[j] - origin;
            let d = points[(j + 1) % n] - origin;
            if j == i + 1 || (i == 0 && j == n - 1) {
                let (e1, e2) = if j == i + 1 { (b - a, d - c) } else { (d - c, b - a) };
                let u1 = e1.normalize();
                let u2 = e2.normalize();
                if u1.dot(u2) <= -1.0 + 1e-5 {
                    return Err(err("polygon contains overlapping backtracking edges"));
                }
                continue;
            }
            let seg_j = Segment::new(to_parry(c), to_parry(d));
            let sep = distance(&Pose::IDENTITY, &seg_i, &Pose::IDENTITY, &seg_j)
                .map_err(|_| err("failed to check polygon segment separation"))?;
            if sep.distance <= intersect_eps {
                return Err(err("polygon edges must not self-intersect"));
            }
        }
    }
    Ok(area)
}
