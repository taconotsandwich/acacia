//! The shortest way through the portals between two points in a room space.

use super::{Edge, RoomSpace};

const PULL_PASSES: usize = 4;
const PROJECTIONS: usize = 4;

/// The way sound travels from a source to a listener in another room.
#[derive(Debug, Clone, PartialEq)]
pub struct RoomRoute<P> {
    pub crossings: Vec<P>,
    pub length: f32,
    pub angle_degrees: f32,
    pub openness: f32,
    pub virtual_position: P,
}

#[cfg(feature = "dimension-2d")]
pub type RoomRoute2D = RoomRoute<glam::Vec2>;
#[cfg(feature = "dimension-3d")]
pub type RoomRoute3D = RoomRoute<glam::Vec3>;

struct Step<P> {
    edge: usize,
    node: usize,
    at: P,
    length: f32,
    previous: usize,
}

pub(super) fn shortest_with_portals<S: RoomSpace>(
    edges: &[Edge<S>],
    (from, source): (usize, S::Point),
    (to, listener): (usize, S::Point),
    hops: usize,
) -> Option<(RoomRoute<S::Point>, Vec<String>)> {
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
                    let total = length + S::distance(at, edge.center);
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
    let remaining = |step: &Step<S::Point>| step.length + S::distance(step.at, listener);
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
    let portal_names = portals.iter().map(|edge| edge.name.clone()).collect();
    Some((measure(&portals, source, listener), portal_names))
}

fn measure<S: RoomSpace>(portals: &[&Edge<S>], source: S::Point, listener: S::Point) -> RoomRoute<S::Point> {
    let crossings = pull_crossings(portals, source, listener);
    let mut length = 0.0;
    let mut angle_degrees = 0.0;
    let mut before = source;
    for (index, crossing) in crossings.iter().enumerate() {
        let after = crossings.get(index + 1).copied().unwrap_or(listener);
        length += S::distance(before, *crossing);
        angle_degrees += turn_degrees::<S>(before, *crossing, after);
        before = *crossing;
    }
    length += S::distance(before, listener);
    let arrival = crossings
        .iter()
        .rev()
        .chain(std::iter::once(&source))
        .find_map(|point| S::try_normalize(S::sub(*point, listener)))
        .unwrap_or_else(S::zero);
    RoomRoute {
        length,
        angle_degrees: angle_degrees.min(180.0),
        openness: portals.iter().map(|portal| portal.openness).product(),
        virtual_position: S::add(listener, S::mul(arrival, length)),
        crossings,
    }
}

fn pull_crossings<S: RoomSpace>(portals: &[&Edge<S>], source: S::Point, listener: S::Point) -> Vec<S::Point> {
    let mut points: Vec<_> = portals.iter().map(|portal| portal.center).collect();
    for _ in 0..PULL_PASSES {
        for index in 0..points.len() {
            let before = index.checked_sub(1).map_or(source, |idx| points[idx]);
            let after = points.get(index + 1).copied().unwrap_or(listener);
            points[index] = nearest_to_leg(portals[index], before, after);
        }
    }
    points
}

fn nearest_to_leg<S: RoomSpace>(portal: &Edge<S>, before: S::Point, after: S::Point) -> S::Point {
    let mut point = portal.center;
    for _ in 0..PROJECTIONS {
        point = S::project(&portal.geometry, nearest_on_segment::<S>(before, after, point));
    }
    point
}

fn nearest_on_segment<S: RoomSpace>(start: S::Point, end: S::Point, point: S::Point) -> S::Point {
    let line = S::sub(end, start);
    let along = S::dot(S::sub(point, start), line) / S::dot(line, line).max(f32::MIN_POSITIVE);
    S::add(start, S::mul(line, along.clamp(0.0, 1.0)))
}

fn turn_degrees<S: RoomSpace>(before: S::Point, at: S::Point, after: S::Point) -> f32 {
    match (
        S::try_normalize(S::sub(at, before)),
        S::try_normalize(S::sub(after, at)),
    ) {
        (Some(incoming), Some(outgoing)) => S::dot(incoming, outgoing).clamp(-1.0, 1.0).acos().to_degrees(),
        _ => 0.0,
    }
}

#[cfg(all(test, feature = "dimension-3d"))]
#[path = "../../tests/spatial/room_routes.rs"]
mod tests;
