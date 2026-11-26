//! The shortest way through the portals between two points.

use glam::Vec3;

use super::Edge;
use crate::ReverbZoneBounds;

/// How many times the crossings are pulled toward a straight route.
const PULL_PASSES: usize = 4;
/// How many projections find the point of a portal nearest a straight leg.
const PROJECTIONS: usize = 4;

/// The way sound travels from a source to a listener in another room.
#[derive(Debug, Clone, PartialEq)]
pub struct RoomRoute {
    /// Where the route passes each portal, in order from the source.
    pub crossings: Vec<Vec3>,
    /// The length of the whole route.
    pub length: f32,
    /// How far the route turns, summed over its crossings, up to 180 degrees.
    pub angle_degrees: f32,
    /// The openness of the portals crossed, multiplied.
    pub openness: f32,
    /// Where the listener hears the route from: the way the route arrives, as
    /// far away as the route is long.
    pub virtual_position: Vec3,
}

struct Step {
    edge: usize,
    node: usize,
    at: Vec3,
    length: f32,
    previous: usize,
}

/// The shortest route in at most `hops` portals, measured through their centers.
/// A search state is a portal and the side it was entered from, because the door
/// a room was entered by decides how far away its other doors are.
pub(super) fn shortest(
    edges: &[Edge],
    (from, source): (usize, Vec3),
    (to, listener): (usize, Vec3),
    hops: usize,
) -> Option<RoomRoute> {
    let mut steps = vec![Step {
        edge: 0,
        node: from,
        at: source,
        length: 0.0,
        previous: 0,
    }];
    let mut best = vec![f32::INFINITY; edges.len() * 2];
    let mut start = 0;
    for _ in 0..hops {
        let end = steps.len();
        for index in start..end {
            let (node, at, length) = (steps[index].node, steps[index].at, steps[index].length);
            for (edge_index, edge) in edges.iter().enumerate() {
                for (side, near, far) in [(0, edge.a, edge.b), (1, edge.b, edge.a)] {
                    let total = length + at.distance(edge.center);
                    if near == node && total < best[edge_index * 2 + side] {
                        best[edge_index * 2 + side] = total;
                        steps.push(Step {
                            edge: edge_index,
                            node: far,
                            at: edge.center,
                            length: total,
                            previous: index,
                        });
                    }
                }
            }
        }
        if steps.len() == end {
            break;
        }
        start = end;
    }
    let remaining = |step: &Step| step.length + step.at.distance(listener);
    let last = (1..steps.len())
        .filter(|index| steps[*index].node == to)
        .min_by(|a, b| remaining(&steps[*a]).total_cmp(&remaining(&steps[*b])))?;

    let mut portals = Vec::new();
    let mut index = last;
    while index != 0 {
        portals.push(&edges[steps[index].edge]);
        index = steps[index].previous;
    }
    portals.reverse();
    Some(measure(&portals, source, listener))
}

fn measure(portals: &[&Edge], source: Vec3, listener: Vec3) -> RoomRoute {
    let crossings = pull_crossings(portals, source, listener);
    let mut length = 0.0;
    let mut angle_degrees = 0.0;
    let mut before = source;
    for (index, crossing) in crossings.iter().enumerate() {
        let after = crossings.get(index + 1).copied().unwrap_or(listener);
        length += before.distance(*crossing);
        angle_degrees += turn_degrees(before, *crossing, after);
        before = *crossing;
    }
    length += before.distance(listener);
    let arrival = crossings
        .iter()
        .rev()
        .chain(std::iter::once(&source))
        .find_map(|point| (*point - listener).try_normalize())
        .unwrap_or(Vec3::ZERO);
    RoomRoute {
        length,
        angle_degrees: angle_degrees.min(180.0),
        openness: portals.iter().map(|portal| portal.openness).product(),
        virtual_position: listener + arrival * length,
        crossings,
    }
}

/// Move each crossing toward the straight line between its neighbours, so a wide
/// opening the route can pass straight through adds no turn.
fn pull_crossings(portals: &[&Edge], source: Vec3, listener: Vec3) -> Vec<Vec3> {
    let mut points: Vec<_> = portals.iter().map(|portal| portal.center).collect();
    for _ in 0..PULL_PASSES {
        for index in 0..points.len() {
            let before = index.checked_sub(1).map_or(source, |index| points[index]);
            let after = points.get(index + 1).copied().unwrap_or(listener);
            points[index] = nearest_to_leg(portals[index], before, after);
        }
    }
    points
}

/// Projecting back and forth between two convex shapes settles on the closest
/// pair of points. A sphere needs one round and a box a few.
fn nearest_to_leg(portal: &Edge, before: Vec3, after: Vec3) -> Vec3 {
    let mut point = portal.center;
    for _ in 0..PROJECTIONS {
        point = nearest_in(portal.bounds, nearest_on_segment(before, after, point));
    }
    point
}

fn nearest_in(bounds: ReverbZoneBounds, point: Vec3) -> Vec3 {
    match bounds {
        ReverbZoneBounds::Sphere { center, radius } => {
            center + (point - center).clamp_length_max(radius)
        }
        ReverbZoneBounds::Box {
            center,
            half_extents,
            rotation,
        } => {
            let local = rotation.inverse() * (point - center);
            center + rotation * local.clamp(-half_extents, half_extents)
        }
    }
}

fn nearest_on_segment(start: Vec3, end: Vec3, point: Vec3) -> Vec3 {
    let line = end - start;
    let along = (point - start).dot(line) / line.length_squared().max(f32::MIN_POSITIVE);
    start + line * along.clamp(0.0, 1.0)
}

fn turn_degrees(before: Vec3, at: Vec3, after: Vec3) -> f32 {
    match ((at - before).try_normalize(), (after - at).try_normalize()) {
        (Some(incoming), Some(outgoing)) => {
            incoming.dot(outgoing).clamp(-1.0, 1.0).acos().to_degrees()
        }
        _ => 0.0,
    }
}
