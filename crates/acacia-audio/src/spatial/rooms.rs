//! The room graph: which room holds a point and how sound gets between rooms.
//! It is rebuilt from scene components on the main thread each update.

use glam::{Quat, Vec3};

use super::paths::{VoicePath, VoicePaths};
use crate::{AudioPortal, AudioRoom, ListenerSelection, ListenerSet, ReverbZone, ReverbZoneBounds};

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
pub mod descriptors;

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
        for (portal, _) in portals {
            graph.add_portal(portal);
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

    fn add_portal(&mut self, portal: &AudioPortal) {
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
            self.edges.push(Edge {
                a,
                b,
                openness: portal.openness,
            });
        }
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

    /// The route from `source` to `listener`. `None` when they share a space,
    /// and a zero gain when no open portal connects them.
    pub fn path(&self, source: Vec3, listener: Vec3) -> Option<VoicePath> {
        let (from, to) = (self.node_at(source), self.node_at(listener));
        (from != to).then(|| VoicePath {
            gain: self.loudest_route(from, to),
        })
    }

    fn loudest_route(&self, from: usize, to: usize) -> f32 {
        let nodes = self.names.len() + 1;
        let mut best = vec![0.0_f32; nodes];
        best[from] = 1.0;
        // Openness never exceeds one, so a loudest route visits each node once
        // and one pass per node settles it.
        for _ in 0..nodes {
            for edge in &self.edges {
                best[edge.b] = best[edge.b].max(best[edge.a] * edge.openness);
                best[edge.a] = best[edge.a].max(best[edge.b] * edge.openness);
            }
        }
        best[to]
    }

    /// The route from `source` to every listener the selection allows.
    pub fn paths(
        &self,
        source: Vec3,
        listeners: &ListenerSet,
        selection: ListenerSelection,
    ) -> VoicePaths {
        let mut paths = VoicePaths::default();
        for (index, listener) in listeners.iter() {
            if selection.mask & (1 << index) != 0 {
                paths.0[index] = self.path(source, listener.state.position);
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
