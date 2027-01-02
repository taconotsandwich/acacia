//! Polygon baking in the XY plane.

use acacia_core::engine::{ToGlam, glam_slice, script_slice};
use acacia_core::{Entity, Vector2};
use acacia_ecs::World;
use acacia_navigation::agent_type::{AgentType, NavAgentTypeId};
use acacia_navigation::area::{AREA_NOT_WALKABLE, MAX_AREAS, NavAreaId};
use acacia_navigation::geometry::{self, PolygonWithHoles};
use glam::{Affine2, Vec2};
use serde::{Deserialize, Serialize};

use crate::nav_mesh::NavMesh2D;
use crate::source::NavMeshSource2D;

/// How a [`NavMeshBuilder2D`] turns free space into navmesh polygons.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct NavMeshBakeSettings2D {
    pub(crate) max_verts_per_poly: u8,
}

impl NavMeshBakeSettings2D {
    /// The most vertices one navmesh polygon has.
    pub fn max_verts_per_poly(&self) -> u8 {
        self.max_verts_per_poly
    }

    /// These settings with polygons of up to `value` vertices, which must be
    /// at least 3.
    pub fn with_max_verts_per_poly(mut self, value: u8) -> Result<Self, BakeError2D> {
        self.max_verts_per_poly = value;
        self.check()?;
        Ok(self)
    }

    /// A settings file can hold any number, so a bake checks as well.
    fn check(&self) -> Result<(), BakeError2D> {
        if self.max_verts_per_poly < 3 {
            return Err(BakeError2D::InvalidSettings("max_verts_per_poly must be at least 3"));
        }
        Ok(())
    }
}

impl Default for NavMeshBakeSettings2D {
    fn default() -> Self {
        Self { max_verts_per_poly: 6 }
    }
}

/// Why a [`NavMesh2D`](crate::nav_mesh::NavMesh2D) could not be built.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum BakeError2D {
    /// No polygon was given.
    #[error("no walkable area")]
    NoWalkableArea,
    /// Polygon `index` is not convex and counter-clockwise, repeats a vertex,
    /// has an area index from [`MAX_AREAS`](acacia_navigation::area::MAX_AREAS)
    /// up, or runs an edge the same way as an earlier polygon.
    #[error("polygon {index} is invalid")]
    InvalidPolygon { index: usize },
    #[error("invalid bake settings: {0}")]
    InvalidSettings(&'static str),
    #[error("unknown agent type {0}")]
    UnknownAgentType(u32),
}

#[derive(Clone, Debug, PartialEq)]
struct Outline {
    points: Vec<Vec2>,
    area: u8,
    agent_type_ids: Vec<NavAgentTypeId>,
}

#[derive(Clone, Debug, PartialEq)]
enum Obstruction {
    Polygon(Vec<Vec2>),
    Polyline(Vec<Vec2>),
    Circle {
        center: Vec2,
        radius: f32,
    },
    Box {
        center: Vec2,
        half_extents: Vec2,
        rotation: f32,
    },
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct NavMeshBuilder2D {
    outlines: Vec<Outline>,
    obstructions: Vec<Obstruction>,
}

impl NavMeshBuilder2D {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_outline(&mut self, points: &[Vector2], area: NavAreaId) {
        self.add_filtered_outline(glam_slice(points), area.value(), &[]);
    }

    pub(crate) fn add_filtered_outline(&mut self, points: &[Vec2], area: u8, agents: &[NavAgentTypeId]) {
        self.outlines.push(Outline {
            points: points.to_vec(),
            area,
            agent_type_ids: agents.to_vec(),
        });
    }

    pub fn add_obstacle_circle(&mut self, center: Vector2, radius: f32) {
        self.obstructions.push(Obstruction::Circle {
            center: center.to_glam(),
            radius,
        });
    }

    pub fn add_obstacle_box(&mut self, center: Vector2, half_extents: Vector2, rotation: f32) {
        self.obstructions.push(Obstruction::Box {
            center: center.to_glam(),
            half_extents: half_extents.to_glam(),
            rotation,
        });
    }

    pub fn add_obstacle_polygon(&mut self, points: &[Vector2]) {
        self.obstructions.push(Obstruction::Polygon(points.to_vec().to_glam()));
    }

    pub fn add_obstacle_polyline(&mut self, points: &[Vector2]) {
        self.obstructions.push(Obstruction::Polyline(points.to_vec().to_glam()));
    }

    pub(crate) fn add_sources(&mut self, world: &World, root: Entity) {
        crate::collect::add_sources(world, root, self);
    }

    pub(crate) fn add_source(&mut self, source: &NavMeshSource2D, transform: Affine2) {
        for outline in &source.outlines {
            self.add_filtered_outline(&transform_points(&outline.points, transform), outline.area.value(), &[]);
        }
        for points in &source.obstructions {
            self.add_obstacle_polygon(script_slice(&transform_points(points, transform)));
        }
    }

    pub fn clear(&mut self) {
        self.outlines.clear();
        self.obstructions.clear();
    }

    pub(crate) fn bake(
        &self,
        agent_type: &AgentType,
        settings: &NavMeshBakeSettings2D,
    ) -> Result<NavMesh2D, BakeError2D> {
        settings.check()?;
        if !agent_type.radius.is_finite() || agent_type.radius < 0.0 {
            return Err(BakeError2D::InvalidSettings(
                "agent radius must be finite and non-negative",
            ));
        }
        let mut areas = vec![Vec::new(); MAX_AREAS];
        let mut blocked = Vec::new();
        for (index, outline) in self.outlines.iter().enumerate() {
            if !outline.agent_type_ids.is_empty() && !outline.agent_type_ids.contains(&agent_type.id) {
                continue;
            }
            validate_polygon(&outline.points, index)?;
            if usize::from(outline.area) >= MAX_AREAS {
                return Err(BakeError2D::InvalidPolygon { index });
            }
            let shape = PolygonWithHoles::simple(outline.points.clone());
            if outline.area == AREA_NOT_WALKABLE {
                blocked.push(shape);
            } else {
                areas[usize::from(outline.area)].push(shape);
            }
        }
        let walkable = geometry::union(&areas.iter().flatten().cloned().collect::<Vec<_>>());
        for (offset, obstruction) in self.obstructions.iter().enumerate() {
            let index = self.outlines.len() + offset;
            match obstruction {
                Obstruction::Polygon(points) => {
                    validate_polygon(points, index)?;
                    blocked.push(PolygonWithHoles::simple(points.clone()));
                }
                Obstruction::Polyline(points) => {
                    if points.len() < 2 || !points.iter().all(|point| point.is_finite()) {
                        return Err(BakeError2D::InvalidPolygon { index });
                    }
                    // Two fixed-point cells keep round caps representable before erosion.
                    blocked.extend(geometry::stroke_polyline(points, 2.0 / 1024.0));
                }
                Obstruction::Circle { center, radius } => {
                    if !center.is_finite() || !radius.is_finite() || *radius <= 0.0 {
                        return Err(BakeError2D::InvalidPolygon { index });
                    }
                    blocked.push(PolygonWithHoles::simple(geometry::circle_footprint(*center, *radius)));
                }
                Obstruction::Box {
                    center,
                    half_extents,
                    rotation,
                } => {
                    if !center.is_finite()
                        || !half_extents.is_finite()
                        || !rotation.is_finite()
                        || half_extents.min_element() <= 0.0
                    {
                        return Err(BakeError2D::InvalidPolygon { index });
                    }
                    let points = [
                        Vec2::new(-half_extents.x, -half_extents.y),
                        Vec2::new(half_extents.x, -half_extents.y),
                        Vec2::new(half_extents.x, half_extents.y),
                        Vec2::new(-half_extents.x, half_extents.y),
                    ];
                    let transform = Affine2::from_angle_translation(*rotation, *center);
                    blocked.push(PolygonWithHoles::simple(transform_points(&points, transform)));
                }
            }
        }
        let mut free = geometry::erode(
            &geometry::subtract(&walkable, &geometry::union(&blocked)),
            agent_type.radius,
        );
        let mut polygons = Vec::new();
        for (area, outlines) in areas.iter().enumerate().rev() {
            if outlines.is_empty() {
                continue;
            }
            let region = geometry::intersect(&free, &geometry::union(outlines));
            polygons.extend(
                geometry::convex_partition(&region, usize::from(settings.max_verts_per_poly))
                    .into_iter()
                    .map(|points| (points, area as u8)),
            );
            free = geometry::subtract(&free, &region);
        }
        let mut mesh = crate::bake_mesh::build_mesh(agent_type.id, polygons, settings.max_verts_per_poly)?;
        mesh.agent_radius = agent_type.radius;
        mesh.max_verts_per_poly = settings.max_verts_per_poly;
        Ok(mesh)
    }
}

pub(crate) fn transform_points(points: &[Vec2], transform: Affine2) -> Vec<Vec2> {
    points.iter().map(|&point| transform.transform_point2(point)).collect()
}

fn validate_polygon(points: &[Vec2], index: usize) -> Result<(), BakeError2D> {
    if points.len() < 3 || !points.iter().all(|point| point.is_finite()) {
        return Err(BakeError2D::InvalidPolygon { index });
    }
    let area: f64 = points
        .iter()
        .zip(points.iter().cycle().skip(1))
        .take(points.len())
        .map(|(a, b)| a.as_dvec2().perp_dot(b.as_dvec2()))
        .sum();
    if area == 0.0 {
        return Err(BakeError2D::InvalidPolygon { index });
    }
    for i in 0..points.len() {
        let a = points[i].as_dvec2();
        let b = points[(i + 1) % points.len()].as_dvec2();
        if a == b {
            return Err(BakeError2D::InvalidPolygon { index });
        }
        for j in i + 1..points.len() {
            if j == i + 1 || (i == 0 && j == points.len() - 1) {
                continue;
            }
            let c = points[j].as_dvec2();
            let d = points[(j + 1) % points.len()].as_dvec2();
            let ab = b - a;
            let cd = d - c;
            let cross = ab.perp_dot(cd);
            if cross == 0.0 {
                if ab.perp_dot(c - a) == 0.0
                    && (c - a).dot(ab).max((d - a).dot(ab)) >= 0.0
                    && (c - a).dot(ab).min((d - a).dot(ab)) <= ab.length_squared()
                {
                    return Err(BakeError2D::InvalidPolygon { index });
                }
            } else {
                let t = (c - a).perp_dot(cd) / cross;
                let u = (c - a).perp_dot(ab) / cross;
                if (0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u) {
                    return Err(BakeError2D::InvalidPolygon { index });
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "tests/bake.rs"]
mod tests;
