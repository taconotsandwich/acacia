use crate::session::GraphEditing;
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;

use crate::graph_authoring::GraphNodeCreateOption;
use acacia_core::AssetId;
use acacia_graph::{EdgeId, GraphElementId, NodeId};

use crate::graph_projection::{
    GRAPH_ALIGN_THRESHOLD, GRAPH_SNAP_GRID, GraphCreateCandidate, GraphHit, GraphProjection,
    GraphRect, GraphSnap, GraphWireProjection, graph_drag_snap, graph_edge_panel_at,
    graph_elements_in_rect, graph_hit_at, graph_node_at, rank_graph_create_options,
};

struct GraphHitProjection {
    element_rects: BTreeMap<GraphElementId, GraphRect>,
    wires: Vec<GraphWireProjection>,
    ports: Vec<crate::graph_projection::GraphPortProjection>,
    edge_panels: Vec<(EdgeId, GraphRect)>,
}

pub struct GraphSurfaceState {
    hit_projection: RefCell<Option<GraphHitProjection>>,
    view: RefCell<GraphView>,
    create_source: RefCell<Vec<GraphNodeCreateOption>>,
    last_origin: Cell<Option<(AssetId, [f32; 2])>>,
    last_region: Cell<Option<NodeId>>,
    menus: RefCell<
        Vec<(
            acacia_editor::dock::controller::DockWindow,
            menus::GraphMenus,
        )>,
    >,
}

impl Default for GraphSurfaceState {
    fn default() -> Self {
        Self::new()
    }
}

impl GraphSurfaceState {
    pub fn new() -> Self {
        Self {
            hit_projection: RefCell::new(None),
            view: RefCell::new(GraphView::default()),
            create_source: RefCell::new(Vec::new()),
            last_origin: Cell::new(None),
            last_region: Cell::new(None),
            menus: RefCell::new(Vec::new()),
        }
    }

    pub fn set_projection(&self, projection: &GraphProjection) {
        *self.hit_projection.borrow_mut() = Some(GraphHitProjection {
            element_rects: projection.element_rects.clone(),
            wires: projection.wires.clone(),
            ports: projection.ports.clone(),
            edge_panels: projection
                .edge_panels
                .iter()
                .map(|panel| (panel.id, panel.rect))
                .collect(),
        });
    }

    pub fn clear_projection(&self) {
        *self.hit_projection.borrow_mut() = None;
    }

    pub fn clear_document(&self) {
        self.clear_projection();
        self.menus.borrow_mut().clear();
        self.create_source.borrow_mut().clear();
        self.last_origin.set(None);
        self.last_region.set(None);
        self.clear_pending_port();
    }

    pub fn replace_create_source(&self, source: Vec<GraphNodeCreateOption>) {
        *self.create_source.borrow_mut() = source;
    }

    pub fn ranked_create_options(&self, filter: &str) -> Vec<GraphNodeCreateOption> {
        let source = self.create_source.borrow();
        let candidates = source
            .iter()
            .map(|option| GraphCreateCandidate {
                label: option.label.as_str(),
                category: option.category.as_str(),
            })
            .collect::<Vec<_>>();
        rank_graph_create_options(&candidates, filter)
            .into_iter()
            .map(|index| source[index].clone())
            .collect()
    }

    pub fn hit_at(&self, point: [f32; 2]) -> GraphHit {
        self.hit_projection
            .borrow()
            .as_ref()
            .map(
                |projection| match graph_edge_panel_at(&projection.edge_panels, point) {
                    Some(edge) => GraphHit {
                        kind: "edge",
                        id: edge.to_string(),
                    },
                    None => graph_hit_at(&projection.element_rects, &projection.wires, point),
                },
            )
            .unwrap_or_default()
    }

    /// The node a dragged node would land on.
    fn node_at(&self, point: [f32; 2], dragged: &str) -> Option<String> {
        graph_node_at(
            &self.hit_projection.borrow().as_ref()?.element_rects,
            point,
            dragged,
        )
    }

    fn port_at(&self, point: [f32; 2], zoom: f32) -> Option<String> {
        let projection = self.hit_projection.borrow();
        let radius = 6.0_f32.max(5.0 / zoom);
        projection
            .as_ref()?
            .ports
            .iter()
            .filter(|port| {
                (point[0] - port.anchor[0]).abs() <= radius
                    && (point[1] - port.anchor[1]).abs() <= radius
            })
            .max_by_key(|port| port.id)
            .map(|port| port.id.to_string())
    }

    pub fn elements_in_rect(&self, band: GraphRect) -> Vec<GraphElementId> {
        self.hit_projection
            .borrow()
            .as_ref()
            .map(|projection| graph_elements_in_rect(&projection.element_rects, band))
            .unwrap_or_default()
    }

    pub fn selectable_elements(&self) -> Vec<GraphElementId> {
        self.hit_projection
            .borrow()
            .as_ref()
            .map(|projection| {
                // Match graph_elements_in_rect's top-level rule and stable id order.
                projection
                    .element_rects
                    .keys()
                    .copied()
                    .filter(|element| {
                        matches!(
                            element,
                            GraphElementId::Node(_)
                                | GraphElementId::Group(_)
                                | GraphElementId::Note(_)
                        )
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn drag_snap(&self, dragged: &str, desired: [f32; 2]) -> GraphSnap {
        if !self.view.borrow().snap_enabled {
            return GraphSnap {
                position: desired,
                guides: Vec::new(),
            };
        }
        let projection = self.hit_projection.borrow();
        let Some(projection) = projection.as_ref() else {
            return GraphSnap {
                position: desired,
                guides: Vec::new(),
            };
        };
        let dragged_id = projection.element_rects.keys().copied().find(
            |element| matches!(element, GraphElementId::Node(node) if node.to_string() == dragged),
        );
        match dragged_id {
            Some(id) => graph_drag_snap(
                &projection.element_rects,
                id,
                desired,
                GRAPH_SNAP_GRID,
                GRAPH_ALIGN_THRESHOLD,
            ),
            None => GraphSnap {
                position: desired,
                guides: Vec::new(),
            },
        }
    }

    pub fn compensate_origin(
        &self,
        document: AssetId,
        pan: [f32; 2],
        zoom: f32,
        new_origin: [f32; 2],
    ) -> [f32; 2] {
        let previous = self.last_origin.get();
        let compensated = match previous {
            Some((previous_document, previous_origin)) if previous_document == document => {
                let delta = [
                    new_origin[0] - previous_origin[0],
                    new_origin[1] - previous_origin[1],
                ];
                if delta[0] != 0.0 || delta[1] != 0.0 {
                    [pan[0] - delta[0] * zoom, pan[1] - delta[1] * zoom]
                } else {
                    pan
                }
            }
            _ => pan,
        };
        self.last_origin.set(Some((document, new_origin)));
        compensated
    }
}

pub mod commands;
pub mod gesture;
mod menus;
pub use menus::{ContextAction, GraphMenuView};
mod project;
pub use project::{
    GraphCrumb, GraphPanel, project_graph_snapshot, project_node_preview,
    reconcile_graph_origin_shift,
};

#[cfg(test)]
#[path = "tests/graph_surface/mod.rs"]
mod tests;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphView {
    pub snap_enabled: bool,
    pub minimap_visible: bool,
    pub pending_port: String,
}

impl Default for GraphView {
    fn default() -> Self {
        Self {
            snap_enabled: true,
            minimap_visible: true,
            pending_port: String::new(),
        }
    }
}

impl GraphSurfaceState {
    pub fn view(&self) -> GraphView {
        self.view.borrow().clone()
    }
    pub fn set_snap_enabled(&self, enabled: bool) {
        self.view.borrow_mut().snap_enabled = enabled;
    }
    pub fn set_minimap_visible(&self, visible: bool) {
        self.view.borrow_mut().minimap_visible = visible;
    }
    pub fn clear_pending_port(&self) {
        self.view.borrow_mut().pending_port.clear();
    }

    pub fn select_port(
        &self,
        session: &mut acacia_editor::session::EditorSession,
        port: &str,
    ) -> acacia_editor::session::EditorCommandResult {
        let result = session
            .graphs_mut()
            .select_graph_element_by_id("port", port, false);
        if !result.is_success() {
            return result;
        }
        let pending = std::mem::take(&mut self.view.borrow_mut().pending_port);
        if pending.is_empty() {
            self.view.borrow_mut().pending_port = port.to_owned();
            result
        } else if pending == port {
            result
        } else {
            session.graphs_mut().connect_graph_ports(&pending, port).0
        }
    }
}

#[cfg(test)]
#[path = "tests/graph_menus.rs"]
mod menu_tests;
