use std::cmp::Ordering;
use std::collections::BinaryHeap;

use glam::Vec3;
use hashbrown::HashMap;

use super::{polygon_anchor, restricted_a_star};
use crate::area::MAX_AREAS;
use crate::navmesh::{ClusterId, ClusterPortal, NavMesh3D};
use crate::pathfind::astar;

/// Identifier for an abstract A* node. Mapped at runtime to one of the
/// virtual start, virtual goal, or a real portal index.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum AbstractNode {
    Start,
    Goal,
    /// Index into `navmesh.cluster_portals()`.
    Portal(u32),
}

#[derive(Clone, Copy)]
pub(super) struct Endpoint {
    cluster: ClusterId,
    polygon: u32,
    position: Vec3,
}

impl Endpoint {
    pub(super) const fn new(cluster: ClusterId, polygon: u32, position: Vec3) -> Self {
        Self {
            cluster,
            polygon,
            position,
        }
    }
}

/// Stage 2 of HPA*: cost-aware A* over the abstract cluster-portal graph.
pub(super) fn find_portal_sequence(
    navmesh: &NavMesh3D,
    area_costs: &[f32; MAX_AREAS],
    start: Endpoint,
    goal: Endpoint,
) -> Option<Vec<u32>> {
    if start.cluster == ClusterPortal::CLUSTER_NONE || goal.cluster == ClusterPortal::CLUSTER_NONE {
        return None;
    }
    if navmesh.cluster_count() == 0 {
        return None;
    }

    let portals = navmesh.cluster_portals();
    let heuristic_scale = astar::heuristic_scale(navmesh, area_costs);

    let portal_passable = |portal: &ClusterPortal| -> bool {
        let from_area = navmesh
            .polygons()
            .get(portal.from_polygon as usize)
            .map(|polygon| polygon.area as usize)
            .unwrap_or(0);
        let to_area = navmesh
            .polygons()
            .get(portal.to_polygon as usize)
            .map(|polygon| polygon.area as usize)
            .unwrap_or(0);
        let from_cost = area_costs.get(from_area).copied().unwrap_or(0.0);
        let to_cost = area_costs.get(to_area).copied().unwrap_or(0.0);
        from_cost > 0.0 && to_cost > 0.0
    };

    let mut edge_costs: HashMap<(AbstractNode, AbstractNode), Option<f32>> = HashMap::new();
    let mut g_score: HashMap<AbstractNode, f32> = HashMap::new();
    let mut came_from: HashMap<AbstractNode, AbstractNode> = HashMap::new();
    let mut open: BinaryHeap<OpenAbstract> = BinaryHeap::new();

    g_score.insert(AbstractNode::Start, 0.0);
    open.push(OpenAbstract {
        f: start.position.distance(goal.position) * heuristic_scale,
        g: 0.0,
        node: AbstractNode::Start,
    });

    while let Some(current) = open.pop() {
        if let Some(&best_g) = g_score.get(&current.node) {
            if current.g > best_g {
                continue;
            }
        }
        if current.node == AbstractNode::Goal {
            return Some(reconstruct(&came_from, current.node));
        }

        let (current_cluster, current_poly, current_pos) = match current.node {
            AbstractNode::Start => (start.cluster, start.polygon, start.position),
            AbstractNode::Goal => (goal.cluster, goal.polygon, goal.position),
            AbstractNode::Portal(index) => {
                let portal = &portals[index as usize];
                (
                    portal.to_cluster,
                    portal.to_polygon,
                    polygon_anchor(
                        navmesh,
                        portal.to_polygon,
                        start.polygon,
                        start.position,
                        goal.polygon,
                        goal.position,
                    ),
                )
            }
        };

        for portal in navmesh.portals_from(current_cluster) {
            if !portal_passable(portal) {
                continue;
            }
            let portal_index = portal_index(navmesh, portal);
            let neighbor = AbstractNode::Portal(portal_index);
            let portal_from_pos = polygon_anchor(
                navmesh,
                portal.from_polygon,
                start.polygon,
                start.position,
                goal.polygon,
                goal.position,
            );
            let Some(intra_cluster) = intra_cluster_cost(
                &mut edge_costs,
                navmesh,
                area_costs,
                current.node,
                neighbor,
                current_cluster,
                current_poly,
                current_pos,
                portal.from_polygon,
                portal_from_pos,
            ) else {
                continue;
            };
            let portal_to_pos = polygon_anchor(
                navmesh,
                portal.to_polygon,
                start.polygon,
                start.position,
                goal.polygon,
                goal.position,
            );
            let edge = intra_cluster
                + portal_transition_cost(
                    navmesh,
                    area_costs,
                    portal,
                    portal_from_pos,
                    portal_to_pos,
                );
            let tentative = current.g + edge;
            if improves(&g_score, neighbor, tentative) {
                g_score.insert(neighbor, tentative);
                came_from.insert(neighbor, current.node);
                let h = portal_to_pos.distance(goal.position) * heuristic_scale;
                open.push(OpenAbstract {
                    f: tentative + h,
                    g: tentative,
                    node: neighbor,
                });
            }
        }

        if current_cluster == goal.cluster {
            let Some(edge) = intra_cluster_cost(
                &mut edge_costs,
                navmesh,
                area_costs,
                current.node,
                AbstractNode::Goal,
                current_cluster,
                current_poly,
                current_pos,
                goal.polygon,
                goal.position,
            ) else {
                continue;
            };
            let tentative = current.g + edge;
            if improves(&g_score, AbstractNode::Goal, tentative) {
                g_score.insert(AbstractNode::Goal, tentative);
                came_from.insert(AbstractNode::Goal, current.node);
                open.push(OpenAbstract {
                    f: tentative,
                    g: tentative,
                    node: AbstractNode::Goal,
                });
            }
        }
    }

    None
}

fn portal_transition_cost(
    navmesh: &NavMesh3D,
    area_costs: &[f32; MAX_AREAS],
    portal: &ClusterPortal,
    from_pos: Vec3,
    to_pos: Vec3,
) -> f32 {
    let polygon = &navmesh.polygons()[portal.to_polygon as usize];
    from_pos.distance(to_pos) * area_costs[polygon.area as usize]
}

#[allow(clippy::too_many_arguments)]
fn intra_cluster_cost(
    cache: &mut HashMap<(AbstractNode, AbstractNode), Option<f32>>,
    navmesh: &NavMesh3D,
    area_costs: &[f32; MAX_AREAS],
    from: AbstractNode,
    to: AbstractNode,
    cluster: ClusterId,
    start_poly: u32,
    start_pos: Vec3,
    goal_poly: u32,
    goal_pos: Vec3,
) -> Option<f32> {
    if let Some(&cost) = cache.get(&(from, to)) {
        return cost;
    }
    let corridor = restricted_a_star(
        navmesh, area_costs, cluster, start_poly, start_pos, goal_poly, goal_pos,
    );
    let cost = (!corridor.polygons.is_empty()).then_some(corridor.cost);
    cache.insert((from, to), cost);
    cost
}

fn improves(g_score: &HashMap<AbstractNode, f32>, node: AbstractNode, tentative: f32) -> bool {
    match g_score.get(&node) {
        Some(&existing) => tentative < existing,
        None => true,
    }
}

/// Compute the index of `portal` inside `navmesh.cluster_portals()`.
fn portal_index(navmesh: &NavMesh3D, portal: &ClusterPortal) -> u32 {
    let base = navmesh.cluster_portals().as_ptr();
    let here = portal as *const ClusterPortal;
    // SAFETY: `portal` was obtained from `navmesh.cluster_portals()`.
    let offset = unsafe { here.offset_from(base) };
    debug_assert!(offset >= 0);
    offset as u32
}

fn reconstruct(came_from: &HashMap<AbstractNode, AbstractNode>, goal: AbstractNode) -> Vec<u32> {
    let mut chain = Vec::new();
    let mut current = goal;
    loop {
        chain.push(current);
        match came_from.get(&current) {
            Some(&previous) => current = previous,
            None => break,
        }
    }
    chain.reverse();
    chain
        .into_iter()
        .filter_map(|node| match node {
            AbstractNode::Portal(index) => Some(index),
            AbstractNode::Start | AbstractNode::Goal => None,
        })
        .collect()
}

#[derive(Clone, Copy, Debug)]
struct OpenAbstract {
    f: f32,
    g: f32,
    node: AbstractNode,
}

impl PartialEq for OpenAbstract {
    fn eq(&self, other: &Self) -> bool {
        self.f == other.f && self.g == other.g && self.node == other.node
    }
}

impl Eq for OpenAbstract {}

impl Ord for OpenAbstract {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .f
            .partial_cmp(&self.f)
            .unwrap_or(Ordering::Equal)
            .then_with(|| self.g.partial_cmp(&other.g).unwrap_or(Ordering::Equal))
            .then_with(|| abstract_node_key(other.node).cmp(&abstract_node_key(self.node)))
    }
}

impl PartialOrd for OpenAbstract {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

fn abstract_node_key(node: AbstractNode) -> u32 {
    match node {
        AbstractNode::Start => 0,
        AbstractNode::Goal => 1,
        AbstractNode::Portal(index) => 2 + index,
    }
}
