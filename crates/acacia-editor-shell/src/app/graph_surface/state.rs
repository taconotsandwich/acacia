use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;

use acacia_core::AssetId;
use acacia_editor::graph_authoring::GraphNodeCreateOption;
use acacia_graph::GraphElementId;

use crate::graph_projection::{
    graph_drag_snap, graph_elements_in_rect, graph_hit_at, rank_graph_create_options,
    GraphCreateCandidate, GraphHit, GraphProjection, GraphRect, GraphSnap, GraphWireProjection,
    GRAPH_ALIGN_THRESHOLD, GRAPH_SNAP_GRID,
};

struct GraphHitProjection {
    element_rects: BTreeMap<GraphElementId, GraphRect>,
    wires: Vec<GraphWireProjection>,
}

pub(in crate::app) struct GraphSurfaceState {
    hit_projection: RefCell<Option<GraphHitProjection>>,
    create_source: RefCell<Vec<GraphNodeCreateOption>>,
    last_origin: Cell<Option<(AssetId, [f32; 2])>>,
}

impl GraphSurfaceState {
    pub(in crate::app) fn new() -> Self {
        Self {
            hit_projection: RefCell::new(None),
            create_source: RefCell::new(Vec::new()),
            last_origin: Cell::new(None),
        }
    }

    pub(super) fn set_projection(&self, projection: &GraphProjection) {
        *self.hit_projection.borrow_mut() = Some(GraphHitProjection {
            element_rects: projection.element_rects.clone(),
            wires: projection.wires.clone(),
        });
    }

    pub(super) fn clear_projection(&self) {
        *self.hit_projection.borrow_mut() = None;
    }

    pub(super) fn clear_document(&self) {
        self.clear_projection();
        self.create_source.borrow_mut().clear();
        self.last_origin.set(None);
    }

    pub(super) fn replace_create_source(&self, source: Vec<GraphNodeCreateOption>) {
        *self.create_source.borrow_mut() = source;
    }

    pub(super) fn ranked_create_options(&self, filter: &str) -> Vec<GraphNodeCreateOption> {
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

    pub(super) fn hit_at(&self, point: [f32; 2]) -> GraphHit {
        self.hit_projection
            .borrow()
            .as_ref()
            .map(|projection| graph_hit_at(&projection.element_rects, &projection.wires, point))
            .unwrap_or_default()
    }

    pub(super) fn elements_in_rect(&self, band: GraphRect) -> Vec<GraphElementId> {
        self.hit_projection
            .borrow()
            .as_ref()
            .map(|projection| graph_elements_in_rect(&projection.element_rects, band))
            .unwrap_or_default()
    }

    pub(super) fn selectable_elements(&self) -> Vec<GraphElementId> {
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

    pub(super) fn drag_snap(&self, dragged: &str, desired: [f32; 2]) -> GraphSnap {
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

    pub(super) fn compensate_origin(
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
