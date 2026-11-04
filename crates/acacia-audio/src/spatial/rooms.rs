//! The room graph: which room holds a point and how sound gets between rooms.
//! It is rebuilt from scene components on the main thread each update.

use glam::{Quat, Vec3};

use super::occlusion::OcclusionFilter;
use super::paths::{VoicePath, VoicePaths, accumulate};
use crate::{
    AudioDiffractionSettings, AudioPortal, AudioRoom, ListenerSelection, ListenerSet,
    OcclusionParams, ReverbZone, ReverbZoneBounds,
};

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
pub mod descriptors;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
pub(crate) mod emitters;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
pub(crate) mod reflections;
mod route;

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
pub use reflections::ReflectiveRoom;
pub use route::RoomRoute;

/// The node of every point no room holds.
const OUTDOORS: usize = 0;

struct Region {
    node: usize,
    room: usize,
    priority: i32,
    bounds: ReverbZoneBounds,
}

struct Edge {
    a: usize,
    b: usize,
    openness: f32,
    bounds: ReverbZoneBounds,
    center: Vec3,
}

/// Rooms and the portals that connect them. Volumes sharing a room name are one
/// node, and a portal side left absent opens outdoors.
#[derive(Default)]
pub struct RoomGraph {
    names: Vec<String>,
    /// In ownership order: the first region holding a point owns it.
    regions: Vec<Region>,
    edges: Vec<Edge>,
    issues: Vec<String>,
    /// What each node's walls let through. Outdoors, and a room whose material
    /// did not resolve, has none.
    walls: Vec<Option<OcclusionParams>>,
}

/// The level a path leaves a signal at, as the voice filter would apply it.
fn level(path: &VoicePath) -> f32 {
    let mut filter = OcclusionFilter::default();
    filter.configure(path.occlusion, 48_000);
    path.gain * filter.recorded().gain
}

impl RoomGraph {
    /// Build from world-space bounds. Anything invalid is left out and reported
    /// through [`Self::issues`], so one bad component cannot silence a scene.
    pub fn new(
        rooms: &[(&AudioRoom, ReverbZoneBounds)],
        portals: &[(&AudioPortal, ReverbZoneBounds)],
    ) -> Self {
        let mut graph = Self::default();
        for (room, (definition, bounds)) in rooms.iter().enumerate() {
            if let Err(error) = definition.validate() {
                graph
                    .issues
                    .push(format!("room '{}': {error}", definition.name));
                continue;
            }
            let node = graph.intern(&definition.name);
            graph.regions.push(Region {
                node,
                room,
                priority: definition.priority,
                bounds: *bounds,
            });
        }
        graph.regions.sort_by(|a, b| {
            let name = |region: &Region| graph.names[region.node - 1].as_str();
            b.priority
                .cmp(&a.priority)
                .then_with(|| name(a).cmp(name(b)))
        });
        // In name order, so two routes of one length resolve the same way
        // whatever order the scene lists them in.
        let mut ordered: Vec<_> = portals.iter().collect();
        ordered.sort_by(|a, b| a.0.name.cmp(&b.0.name));
        for (portal, bounds) in ordered {
            graph.add_portal(portal, *bounds);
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

    fn add_portal(&mut self, portal: &AudioPortal, bounds: ReverbZoneBounds) {
        if let Err(error) = portal.validate() {
            self.issues
                .push(format!("portal '{}': {error}", portal.name));
            return;
        }
        let mut side = |room: &Option<String>| match room {
            None => Some(OUTDOORS),
            Some(name) => {
                let node = self.node(name);
                if node.is_none() {
                    self.issues
                        .push(format!("portal '{}': unknown room '{name}'", portal.name));
                }
                node
            }
        };
        let front = side(&portal.front_room);
        let back = side(&portal.back_room);
        if let (Some(a), Some(b)) = (front, back)
            && portal.openness > 0.0
        {
            let center = match bounds {
                ReverbZoneBounds::Sphere { center, .. } | ReverbZoneBounds::Box { center, .. } => {
                    center
                }
            };
            self.edges.push(Edge {
                a,
                b,
                openness: portal.openness,
                bounds,
                center,
            });
        }
    }

    /// Give rooms their walls, from the same slice given to [`Self::new`].
    /// `transmission` says what a material lets through, if it can tell yet.
    pub fn resolve_walls(
        &mut self,
        rooms: &[(&AudioRoom, ReverbZoneBounds)],
        mut transmission: impl FnMut(&str) -> Option<OcclusionParams>,
    ) {
        let mut walls = vec![None; self.names.len() + 1];
        for region in &self.regions {
            if let Some(reference) = rooms[region.room].0.wall_material.as_deref() {
                let wall = &mut walls[region.node];
                *wall = wall.or_else(|| transmission(reference));
            }
        }
        self.walls = walls;
    }

    /// True when no room exists, which means nothing is routed.
    pub fn is_empty(&self) -> bool {
        self.regions.is_empty()
    }

    /// Rooms and portals left out of the graph, and why.
    pub fn issues(&self) -> &[String] {
        &self.issues
    }

    /// The name of the room holding `position`, if any.
    pub fn room_at(&self, position: Vec3) -> Option<&str> {
        let region = self.region_at(position)?;
        Some(&self.names[region.node - 1])
    }

    /// The index, in the slice given to [`Self::new`], of the room holding
    /// `position`.
    pub fn room_index_at(&self, position: Vec3) -> Option<usize> {
        Some(self.region_at(position)?.room)
    }

    fn region_at(&self, position: Vec3) -> Option<&Region> {
        self.regions.iter().find(|region| {
            let zone = ReverbZone {
                bounds: region.bounds,
                blend_distance: 0.0,
                ..Default::default()
            };
            zone.weight(position, 0) > 0.0
        })
    }

    fn node_at(&self, position: Vec3) -> usize {
        self.region_at(position)
            .map_or(OUTDOORS, |region| region.node)
    }

    /// The shortest route from `source` to `listener` through open portals.
    /// `None` when they share a space or no open portals connect them.
    pub fn route(
        &self,
        source: Vec3,
        listener: Vec3,
        settings: &AudioDiffractionSettings,
    ) -> Option<RoomRoute> {
        let (from, to) = (self.node_at(source), self.node_at(listener));
        if from == to {
            return None;
        }
        // With diffraction off the chain is unlimited: it only sets the level.
        let hops = match settings.max_portals {
            0 => self.names.len() + 1,
            limit => usize::from(limit),
        };
        route::shortest(&self.edges, (from, source), (to, listener), hops)
    }

    /// What `source` publishes for `listener`: `None` when they share a space,
    /// or else the louder of the way through portals and the way through walls.
    /// A zero gain when neither exists.
    pub fn path(
        &self,
        source: Vec3,
        listener: Vec3,
        settings: &AudioDiffractionSettings,
    ) -> Option<VoicePath> {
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
                    offset: route.virtual_position - source,
                    occlusion: OcclusionParams {
                        occlusion: 0.0,
                        obstruction: settings.obstruction(route.angle_degrees),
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

    /// The straight way through the walls of the two rooms. A room with no
    /// resolved material has no wall to pass; with neither, walls stay opaque.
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

    /// The path from `source` to every listener the selection allows.
    pub fn paths(
        &self,
        source: Vec3,
        listeners: &ListenerSet,
        selection: ListenerSelection,
        settings: &AudioDiffractionSettings,
    ) -> VoicePaths {
        let mut paths = VoicePaths::default();
        for (index, listener) in listeners.iter() {
            if selection.mask & (1 << index) != 0 {
                paths.0[index] = self.path(source, listener.state.position, settings);
            }
        }
        paths
    }
}

/// Bounds authored on an entity, moved by its transform. Scale does not apply.
pub fn world_bounds(
    bounds: ReverbZoneBounds,
    translation: Vec3,
    rotation: Quat,
) -> ReverbZoneBounds {
    match bounds {
        ReverbZoneBounds::Sphere { center, radius } => ReverbZoneBounds::Sphere {
            center: translation + rotation * center,
            radius,
        },
        ReverbZoneBounds::Box {
            center,
            half_extents,
            rotation: local,
        } => ReverbZoneBounds::Box {
            center: translation + rotation * center,
            half_extents,
            rotation: rotation * local,
        },
    }
}

#[cfg(test)]
#[path = "../tests/spatial/rooms.rs"]
mod tests;

#[cfg(test)]
#[path = "../tests/spatial/room_routes.rs"]
mod route_tests;

#[cfg(test)]
#[path = "../tests/spatial/room_walls.rs"]
mod wall_tests;
