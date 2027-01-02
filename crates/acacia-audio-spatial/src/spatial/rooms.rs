//! The room graph: which room holds a point and how sound gets between rooms.
//! It is rebuilt per dimension from scene components on the main thread each update.

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use crate::DiffractionInternal as _;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_core::engine::ToGlam;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use std::fmt::Debug;

#[cfg(feature = "dimension-2d")]
use glam::Vec2;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use glam::Vec3;

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use super::occlusion::OcclusionFilter;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use super::paths::{VoicePath, VoicePaths, accumulate};
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use crate::reverb_snapshot::MAX_PARRY_STACK_DEPTH;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use crate::{AudioDiffractionSettings, AudioListenerSelection, AudioOcclusion, AudioPortal, AudioRoom, ListenerSet};

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
pub mod descriptors;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
pub mod emitters;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
pub mod reflections;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
mod route;

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
pub use route::RoomRoute;
#[cfg(all(any(feature = "dimension-2d", feature = "dimension-3d"), feature = "dimension-2d"))]
pub use route::RoomRoute2D;
#[cfg(all(any(feature = "dimension-2d", feature = "dimension-3d"), feature = "dimension-3d"))]
pub use route::RoomRoute3D;

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
const OUTDOORS: usize = 0;

/// Dimension-specific point and prepared zone geometry operations for [`RoomGraph`].
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
pub trait RoomSpace: 'static {
    type Point: Copy + Debug + PartialEq + Send + Sync + 'static;
    type Geometry: Clone + Debug + Send + Sync + 'static;

    fn zero() -> Self::Point;
    fn contains(geometry: &Self::Geometry, point: Self::Point) -> bool;
    fn project(geometry: &Self::Geometry, point: Self::Point) -> Self::Point;
    fn center(geometry: &Self::Geometry) -> Option<Self::Point>;
    fn is_global(geometry: &Self::Geometry) -> bool;
    fn is_portal_shape(geometry: &Self::Geometry) -> bool;
    fn traversal_depth(geometry: &Self::Geometry) -> u32;
    fn distance(a: Self::Point, b: Self::Point) -> f32;
    fn distance_squared(a: Self::Point, b: Self::Point) -> f32;
    fn try_normalize(v: Self::Point) -> Option<Self::Point>;
    fn dot(a: Self::Point, b: Self::Point) -> f32;
    fn add(a: Self::Point, b: Self::Point) -> Self::Point;
    fn sub(a: Self::Point, b: Self::Point) -> Self::Point;
    fn mul(v: Self::Point, s: f32) -> Self::Point;
    fn lift_offset(offset: Self::Point) -> Vec3;
    fn from_vec3(v: Vec3) -> Self::Point;
}

/// 2D room space backed directly by [`acacia_zone::ZoneGeometry2D`] in XY.
#[cfg(feature = "dimension-2d")]
#[derive(Debug, Clone, Copy, Default)]
pub struct Space2D;

#[cfg(feature = "dimension-2d")]
impl RoomSpace for Space2D {
    type Point = Vec2;
    type Geometry = acacia_zone::ZoneGeometry2D;

    fn zero() -> Self::Point {
        Vec2::ZERO
    }

    fn contains(geometry: &Self::Geometry, point: Self::Point) -> bool {
        geometry.project(point).inside
    }

    fn project(geometry: &Self::Geometry, point: Self::Point) -> Self::Point {
        let proj = geometry.project(point);
        if proj.inside { point } else { proj.point }
    }

    fn center(geometry: &Self::Geometry) -> Option<Self::Point> {
        geometry.center()
    }

    fn is_global(geometry: &Self::Geometry) -> bool {
        geometry.is_global()
    }

    fn is_portal_shape(geometry: &Self::Geometry) -> bool {
        geometry.is_portal_shape()
    }

    fn traversal_depth(geometry: &Self::Geometry) -> u32 {
        geometry.internal_traversal_depth()
    }

    fn distance(a: Self::Point, b: Self::Point) -> f32 {
        a.distance(b)
    }

    fn distance_squared(a: Self::Point, b: Self::Point) -> f32 {
        a.distance_squared(b)
    }

    fn try_normalize(v: Self::Point) -> Option<Self::Point> {
        v.try_normalize()
    }

    fn dot(a: Self::Point, b: Self::Point) -> f32 {
        a.dot(b)
    }

    fn add(a: Self::Point, b: Self::Point) -> Self::Point {
        a + b
    }

    fn sub(a: Self::Point, b: Self::Point) -> Self::Point {
        a - b
    }

    fn mul(v: Self::Point, s: f32) -> Self::Point {
        v * s
    }

    fn lift_offset(offset: Self::Point) -> Vec3 {
        offset.extend(0.0)
    }

    fn from_vec3(v: Vec3) -> Self::Point {
        v.truncate()
    }
}

/// 3D room space backed by [`acacia_zone::ZoneGeometry3D`].
#[cfg(feature = "dimension-3d")]
#[derive(Debug, Clone, Copy, Default)]
pub struct Space3D;

#[cfg(feature = "dimension-3d")]
impl RoomSpace for Space3D {
    type Point = Vec3;
    type Geometry = acacia_zone::ZoneGeometry3D;

    fn zero() -> Self::Point {
        Vec3::ZERO
    }

    fn contains(geometry: &Self::Geometry, point: Self::Point) -> bool {
        geometry.project(point).inside
    }

    fn project(geometry: &Self::Geometry, point: Self::Point) -> Self::Point {
        let proj = geometry.project(point);
        if proj.inside { point } else { proj.point }
    }

    fn center(geometry: &Self::Geometry) -> Option<Self::Point> {
        geometry.center()
    }

    fn is_global(geometry: &Self::Geometry) -> bool {
        geometry.is_global()
    }

    fn is_portal_shape(geometry: &Self::Geometry) -> bool {
        geometry.is_portal_shape()
    }

    fn traversal_depth(geometry: &Self::Geometry) -> u32 {
        geometry.internal_traversal_depth()
    }

    fn distance(a: Self::Point, b: Self::Point) -> f32 {
        a.distance(b)
    }

    fn distance_squared(a: Self::Point, b: Self::Point) -> f32 {
        a.distance_squared(b)
    }

    fn try_normalize(v: Self::Point) -> Option<Self::Point> {
        v.try_normalize()
    }

    fn dot(a: Self::Point, b: Self::Point) -> f32 {
        a.dot(b)
    }

    fn add(a: Self::Point, b: Self::Point) -> Self::Point {
        a + b
    }

    fn sub(a: Self::Point, b: Self::Point) -> Self::Point {
        a - b
    }

    fn mul(v: Self::Point, s: f32) -> Self::Point {
        v * s
    }

    fn lift_offset(offset: Self::Point) -> Vec3 {
        offset
    }

    fn from_vec3(v: Vec3) -> Self::Point {
        v
    }
}

#[cfg(feature = "dimension-2d")]
pub type RoomGraph2D = RoomGraph<Space2D>;
#[cfg(feature = "dimension-3d")]
pub type RoomGraph3D = RoomGraph<Space3D>;

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
struct Region<S: RoomSpace> {
    node: usize,
    room: usize,
    priority: i32,
    geometry: S::Geometry,
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
pub(super) struct Edge<S: RoomSpace> {
    pub(super) name: String,
    pub(super) a: usize,
    pub(super) b: usize,
    pub(super) openness: f32,
    pub(super) geometry: S::Geometry,
    pub(super) center: S::Point,
}

/// Authored portal state resolved inside a [`RoomGraph`].
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
#[derive(Debug, Clone, PartialEq)]
pub struct RoomPortalInfo {
    pub name: String,
    pub front_room: Option<String>,
    pub back_room: Option<String>,
    pub openness: f32,
    pub active: bool,
}

/// Rooms and the portals that connect them in one spatial dimension. Volumes sharing
/// a room name are one node, and a portal side left absent opens outdoors.
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
pub struct RoomGraph<S: RoomSpace> {
    names: Vec<String>,
    regions: Vec<Region<S>>,
    edges: Vec<Edge<S>>,
    portals: Vec<RoomPortalInfo>,
    issues: Vec<String>,
    walls: Vec<Option<AudioOcclusion>>,
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
impl<S: RoomSpace> Default for RoomGraph<S> {
    fn default() -> Self {
        Self {
            names: Vec::new(),
            regions: Vec::new(),
            edges: Vec::new(),
            portals: Vec::new(),
            issues: Vec::new(),
            walls: Vec::new(),
        }
    }
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
fn level(path: &VoicePath) -> f32 {
    let mut filter = OcclusionFilter::default();
    filter.configure(path.occlusion, 48_000);
    path.gain * filter.recorded().gain
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
impl<S: RoomSpace> RoomGraph<S> {
    /// Build from prepared zone geometries and zone priorities.
    /// Anything invalid is left out and reported through [`Self::issues`].
    pub fn new(rooms: &[(&AudioRoom, i32, &S::Geometry)], portals: &[(&AudioPortal, &S::Geometry)]) -> Self {
        let mut graph = Self::default();
        for (room_idx, (definition, priority, geometry)) in rooms.iter().enumerate() {
            if let Err(error) = definition.validate() {
                graph.issues.push(format!("room '{}': {error}", definition.name()));
                continue;
            }
            if S::is_global(geometry) || S::center(geometry).is_none() {
                graph
                    .issues
                    .push(format!("room '{}': requires a finite Zone geometry", definition.name()));
                continue;
            }
            if S::traversal_depth(geometry) > MAX_PARRY_STACK_DEPTH {
                graph.issues.push(format!(
                    "room '{}': zone geometry exceeds RT traversal depth limit",
                    definition.name()
                ));
                continue;
            }
            let node = graph.intern(definition.name());
            graph.regions.push(Region {
                node,
                room: room_idx,
                priority: *priority,
                geometry: (*geometry).clone(),
            });
        }
        graph.regions.sort_by(|a, b| {
            let name = |region: &Region<S>| graph.names[region.node - 1].as_str();
            b.priority.cmp(&a.priority).then_with(|| name(a).cmp(name(b)))
        });
        let mut ordered: Vec<_> = portals.iter().collect();
        ordered.sort_by(|a, b| a.0.name().cmp(b.0.name()));
        for (portal, geometry) in ordered {
            graph.add_portal(portal, geometry);
        }
        graph
    }

    fn intern(&mut self, name: &str) -> usize {
        match self.node(name) {
            Some(node) => node,
            None => {
                self.names.push(name.to_owned());
                self.names.len()
            }
        }
    }

    fn node(&self, name: &str) -> Option<usize> {
        let index = self.names.iter().position(|known| known == name)?;
        Some(index + 1)
    }

    fn add_portal(&mut self, portal: &AudioPortal, geometry: &S::Geometry) {
        if let Err(error) = portal.validate() {
            self.issues.push(format!("portal '{}': {error}", portal.name()));
            return;
        }
        if !S::is_portal_shape(geometry) {
            self.issues.push(format!(
                "portal '{}': requires a Rect or Circle Zone2D or Box or Sphere Zone3D",
                portal.name()
            ));
            return;
        }
        let Some(center) = S::center(geometry) else {
            self.issues
                .push(format!("portal '{}': requires finite zone placement", portal.name()));
            return;
        };
        let mut side = |room: Option<&str>| match room {
            None => Some(OUTDOORS),
            Some(name) => {
                let node = self.node(name);
                if node.is_none() {
                    self.issues
                        .push(format!("portal '{}': unknown room '{name}'", portal.name()));
                }
                node
            }
        };
        let front = side(portal.front_room());
        let back = side(portal.back_room());
        if let (Some(a), Some(b)) = (front, back) {
            self.portals.push(RoomPortalInfo {
                name: portal.name().to_owned(),
                front_room: portal.front_room().map(str::to_owned),
                back_room: portal.back_room().map(str::to_owned),
                openness: portal.openness(),
                active: portal.openness() > 0.0,
            });
            if portal.openness() > 0.0 {
                self.edges.push(Edge {
                    name: portal.name().to_owned(),
                    a,
                    b,
                    openness: portal.openness(),
                    geometry: geometry.clone(),
                    center,
                });
            }
        }
    }

    pub fn resolve_walls(
        &mut self,
        rooms: &[(&AudioRoom, i32, &S::Geometry)],
        mut transmission: impl FnMut(&str) -> Option<AudioOcclusion>,
    ) {
        let mut walls = vec![None; self.names.len() + 1];
        for region in &self.regions {
            if let Some(reference) = rooms[region.room].0.wall_material() {
                let wall = &mut walls[region.node];
                *wall = wall.or_else(|| transmission(reference));
            }
        }
        self.walls = walls;
    }

    pub fn is_empty(&self) -> bool {
        self.regions.is_empty()
    }

    pub fn issues(&self) -> &[String] {
        &self.issues
    }

    pub fn room_at(&self, position: S::Point) -> Option<&str> {
        match self.node_at(position) {
            OUTDOORS => None,
            node => Some(&self.names[node - 1]),
        }
    }

    pub fn room_priority_at(&self, position: S::Point) -> Option<(&str, i32)> {
        self.regions
            .iter()
            .find(|region| S::contains(&region.geometry, position))
            .map(|region| (self.names[region.node - 1].as_str(), region.priority))
    }

    pub fn inspect_portals(&self) -> &[RoomPortalInfo] {
        &self.portals
    }

    pub fn room_index_at(&self, position: S::Point) -> Option<usize> {
        self.regions
            .iter()
            .find(|region| S::contains(&region.geometry, position))
            .map(|region| region.room)
    }

    fn node_at(&self, position: S::Point) -> usize {
        self.regions
            .iter()
            .find(|region| S::contains(&region.geometry, position))
            .map_or(OUTDOORS, |region| region.node)
    }

    pub fn route(
        &self,
        source: S::Point,
        listener: S::Point,
        settings: &AudioDiffractionSettings,
    ) -> Option<RoomRoute<S::Point>> {
        self.route_with_portals(source, listener, settings)
            .map(|(route, _)| route)
    }

    pub fn route_with_portals(
        &self,
        source: S::Point,
        listener: S::Point,
        settings: &AudioDiffractionSettings,
    ) -> Option<(RoomRoute<S::Point>, Vec<String>)> {
        let (from, to) = (self.node_at(source), self.node_at(listener));
        if from == to {
            return None;
        }
        // With diffraction off the chain is unlimited: it only sets the level.
        let hops = match settings.max_portals {
            0 => self.names.len() + 1,
            limit => usize::from(limit),
        };
        route::shortest_with_portals(&self.edges, (from, source), (to, listener), hops)
    }

    pub fn path(&self, source: S::Point, listener: S::Point, settings: &AudioDiffractionSettings) -> Option<VoicePath> {
        let (from, to) = (self.node_at(source), self.node_at(listener));
        if from == to {
            return None;
        }
        let portals = self.route(source, listener, settings).map(|route| {
            if settings.max_portals == 0 {
                VoicePath {
                    gain: route.openness,
                    ..Default::default()
                }
            } else {
                VoicePath {
                    gain: route.openness,
                    offset: S::lift_offset(S::sub(route.virtual_position, source)),
                    occlusion: AudioOcclusion {
                        occlusion: 0.0,
                        obstruction: settings.obstruction(route.angle),
                    },
                }
            }
        });
        Some(match (portals, self.through_walls(from, to)) {
            (Some(portals), Some(walls)) if level(&walls) > level(&portals) => walls,
            (Some(portals), _) => portals,
            (None, walls) => walls.unwrap_or_default(),
        })
    }

    fn through_walls(&self, from: usize, to: usize) -> Option<VoicePath> {
        let wall = |node: usize| self.walls.get(node).copied().flatten();
        let occlusion = match (wall(from), wall(to)) {
            (Some(a), Some(b)) => accumulate(a, b),
            (Some(wall), None) | (None, Some(wall)) => wall,
            (None, None) => return None,
        };
        Some(VoicePath {
            gain: 1.0,
            occlusion,
            ..Default::default()
        })
    }

    pub fn paths(
        &self,
        source: S::Point,
        listeners: &ListenerSet,
        selection: AudioListenerSelection,
        settings: &AudioDiffractionSettings,
    ) -> VoicePaths {
        let mut paths = VoicePaths::default();
        for (index, listener) in listeners.iter() {
            if selection.mask & (1 << index) != 0 {
                paths.0[index] = self.path(source, S::from_vec3(listener.position.to_glam()), settings);
            }
        }
        paths
    }
}

#[cfg(all(test, feature = "dimension-3d"))]
#[path = "../tests/spatial/rooms.rs"]
mod tests;

#[cfg(all(test, feature = "dimension-3d"))]
#[path = "../tests/spatial/room_walls.rs"]
mod wall_tests;
