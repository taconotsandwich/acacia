use crate::session::GraphEditing;
use acacia_core::AssetId;
use acacia_editor::session::{EditorCommandResult, EditorSession};
use acacia_graph::{NodeId, PortDirection};

use super::GraphSurfaceState;
use crate::graph_projection::{GraphGuide, GraphHit, GraphRect};

#[derive(Clone, Debug)]
pub enum GraphPress {
    Canvas,
    Pan { context_menu: bool },
    Center { viewport: [f32; 2] },
    Node(String),
    Port(String),
}

#[derive(Clone, Default)]
pub struct GraphGesturePreview {
    pub pan: Option<[f32; 2]>,
    pub node: Option<(String, [f32; 2])>,
    pub guides: Vec<GraphGuide>,
    pub marquee: Option<GraphRect>,
    pub wire: Option<GraphWirePreview>,
}

#[derive(Clone)]
pub struct GraphWirePreview {
    pub source: String,
    pub origin: [f32; 2],
    pub cursor: [f32; 2],
    pub output: bool,
    pub tint: [u8; 3],
}

#[derive(Default)]
pub struct GraphGestureEnd {
    pub command: Option<EditorCommandResult>,
    pub canvas_click: bool,
    pub context_menu: bool,
    pub rejected_port: String,
    /// The node a press released without moving, for a caller counting clicks.
    pub node_click: Option<String>,
}

#[derive(Clone)]
struct Capture {
    document: AssetId,
    revision: u64,
    region: Vec<NodeId>,
    start: [f32; 2],
    cursor: [f32; 2],
    pan: [f32; 2],
    zoom: f32,
    origin: [f32; 2],
    additive: bool,
    moved: bool,
    gesture: Gesture,
}

#[derive(Clone)]
enum Gesture {
    Canvas(GraphHit),
    Pan {
        context_menu: bool,
    },
    Center {
        viewport: [f32; 2],
    },
    Node {
        id: String,
        start: [f32; 2],
    },
    Port {
        id: String,
        origin: [f32; 2],
        output: bool,
        tint: [u8; 3],
    },
}

/// One window's pointer capture. Motion produces only transient geometry;
/// release is the only path that can author a graph or change selection.
#[derive(Clone, Default)]
pub struct GraphGesture {
    capture: Option<Capture>,
}

impl GraphGesture {
    pub fn begin(
        &mut self,
        session: &EditorSession,
        surface: &GraphSurfaceState,
        press: GraphPress,
        point: [f32; 2],
        additive: bool,
    ) -> GraphGesturePreview {
        self.capture = None;
        let Some(snapshot) = session.graphs().graph_snapshot() else {
            return GraphGesturePreview::default();
        };
        if !point.into_iter().all(f32::is_finite) {
            return GraphGesturePreview::default();
        }
        let origin = surface
            .last_origin
            .get()
            .map(|(_, origin)| origin)
            .unwrap_or([0.0; 2]);
        let gesture = match press {
            GraphPress::Canvas => Gesture::Canvas(surface.hit_at(surface_point(
                point,
                snapshot.view.pan,
                snapshot.view.zoom,
            ))),
            GraphPress::Pan { context_menu } => Gesture::Pan { context_menu },
            GraphPress::Center { viewport } => Gesture::Center { viewport },
            GraphPress::Node(id) => {
                let Some(node) = snapshot
                    .document
                    .nodes
                    .iter()
                    .find(|node| node.id.to_string() == id)
                else {
                    return GraphGesturePreview::default();
                };
                Gesture::Node {
                    id,
                    start: [node.position[0] + origin[0], node.position[1] + origin[1]],
                }
            }
            GraphPress::Port(id) => {
                let projection = surface.hit_projection.borrow();
                let Some(port) = projection.as_ref().and_then(|projection| {
                    projection
                        .ports
                        .iter()
                        .find(|port| port.id.to_string() == id)
                }) else {
                    return GraphGesturePreview::default();
                };
                Gesture::Port {
                    id,
                    origin: port.anchor,
                    output: port.direction == PortDirection::Output,
                    tint: port.tint,
                }
            }
        };
        self.capture = Some(Capture {
            document: snapshot.asset_id,
            revision: snapshot.revision,
            region: snapshot.view.region.clone(),
            start: point,
            cursor: point,
            pan: snapshot.view.pan,
            zoom: snapshot.view.zoom,
            origin,
            additive,
            moved: false,
            gesture,
        });
        self.preview(surface)
    }

    pub fn update(&mut self, surface: &GraphSurfaceState, point: [f32; 2]) -> GraphGesturePreview {
        if !point.into_iter().all(f32::is_finite) {
            return self.preview(surface);
        }
        if let Some(capture) = &mut self.capture {
            capture.cursor = point;
            let threshold = match &capture.gesture {
                Gesture::Canvas(hit) if hit.kind.is_empty() => 4.0,
                Gesture::Port { .. } => 4.0,
                Gesture::Pan { .. } => 0.0,
                Gesture::Center { .. } => 0.0,
                _ => 2.0,
            };
            capture.moved |= (point[0] - capture.start[0]).abs() > threshold
                || (point[1] - capture.start[1]).abs() > threshold;
        }
        self.preview(surface)
    }

    pub fn cancel(&mut self) {
        self.capture = None;
    }

    pub fn finish(
        &mut self,
        session: &mut EditorSession,
        surface: &GraphSurfaceState,
        point: [f32; 2],
        cancelled: bool,
    ) -> GraphGestureEnd {
        let preview = self.update(surface, point);
        let Some(capture) = self.capture.take() else {
            return GraphGestureEnd::default();
        };
        if cancelled
            || !session.graphs().graph_snapshot().is_some_and(|snapshot| {
                snapshot.asset_id == capture.document
                    && snapshot.revision == capture.revision
                    && snapshot.view.region == capture.region
            })
        {
            return GraphGestureEnd::default();
        }
        let mut end = GraphGestureEnd::default();
        end.command = match capture.gesture {
            Gesture::Pan { context_menu } => {
                end.context_menu = context_menu && !capture.moved;
                capture.moved.then(|| {
                    session
                        .graphs_mut()
                        .set_graph_viewport(preview.pan.unwrap_or(capture.pan), capture.zoom)
                })
            }
            Gesture::Center { .. } => Some(
                session
                    .graphs_mut()
                    .set_graph_viewport(preview.pan.unwrap_or(capture.pan), capture.zoom),
            ),
            Gesture::Canvas(hit) => {
                if let Some(band) = preview.marquee {
                    let start = surface_point([band.x, band.y], capture.pan, capture.zoom);
                    let elements = surface.elements_in_rect(GraphRect {
                        x: start[0],
                        y: start[1],
                        width: band.width / capture.zoom,
                        height: band.height / capture.zoom,
                    });
                    Some(
                        session
                            .graphs_mut()
                            .select_graph_elements(elements, capture.additive),
                    )
                } else if !capture.moved {
                    end.canvas_click = true;
                    Some(session.graphs_mut().select_graph_element_by_id(
                        hit.kind,
                        &hit.id,
                        capture.additive,
                    ))
                } else {
                    None
                }
            }
            Gesture::Node { id, .. } => {
                let landing = surface
                    .node_at(
                        surface_point(capture.cursor, capture.pan, capture.zoom),
                        &id,
                    )
                    .filter(|parent| {
                        capture.moved && session.graphs().graph_node_accepts(parent, &id)
                    });
                if let Some(parent) = landing {
                    Some(
                        session
                            .graphs_mut()
                            .move_graph_node_to_region(&id, Some(&parent))
                            .0,
                    )
                } else if capture.moved {
                    let (_, position) = preview.node.expect("captured node preview");
                    let result = session
                        .graphs_mut()
                        .move_graph_node(
                            &id,
                            position[0] - capture.origin[0],
                            position[1] - capture.origin[1],
                        )
                        .0;
                    if result.is_success() {
                        session
                            .graphs_mut()
                            .select_graph_element_by_id("node", &id, false);
                    }
                    Some(result)
                } else {
                    let selected = session.graphs_mut().select_graph_element_by_id(
                        "node",
                        &id,
                        capture.additive,
                    );
                    end.node_click = Some(id);
                    Some(selected)
                }
            }
            Gesture::Port { id, .. } => {
                if capture.moved {
                    let hit = surface.port_at(
                        surface_point(capture.cursor, capture.pan, capture.zoom),
                        capture.zoom,
                    );
                    if let Some(hit) = hit.filter(|hit| hit != &id) {
                        if session.graphs().graph_ports_can_connect(&id, &hit) {
                            Some(session.graphs_mut().connect_graph_ports(&id, &hit).0)
                        } else {
                            end.rejected_port = hit;
                            None
                        }
                    } else {
                        None
                    }
                } else {
                    Some(surface.select_port(session, &id))
                }
            }
        };
        end
    }

    fn preview(&self, surface: &GraphSurfaceState) -> GraphGesturePreview {
        let Some(capture) = &self.capture else {
            return GraphGesturePreview::default();
        };
        let delta = [
            capture.cursor[0] - capture.start[0],
            capture.cursor[1] - capture.start[1],
        ];
        let mut preview = GraphGesturePreview::default();
        match &capture.gesture {
            Gesture::Pan { .. } => {
                preview.pan = Some([capture.pan[0] + delta[0], capture.pan[1] + delta[1]])
            }
            Gesture::Center { viewport } => {
                preview.pan = Some([
                    viewport[0] / 2.0 - capture.cursor[0] * capture.zoom,
                    viewport[1] / 2.0 - capture.cursor[1] * capture.zoom,
                ])
            }
            Gesture::Node { id, start } => {
                let desired = [
                    start[0] + delta[0] / capture.zoom,
                    start[1] + delta[1] / capture.zoom,
                ];
                if capture.moved {
                    let snap = surface.drag_snap(id, desired);
                    preview.node = Some((id.clone(), snap.position));
                    preview.guides = snap.guides;
                } else {
                    preview.node = Some((id.clone(), *start));
                }
            }
            Gesture::Canvas(hit) if hit.kind.is_empty() && capture.moved => {
                preview.marquee = Some(GraphRect {
                    x: capture.start[0].min(capture.cursor[0]),
                    y: capture.start[1].min(capture.cursor[1]),
                    width: delta[0].abs(),
                    height: delta[1].abs(),
                });
            }
            Gesture::Port {
                id,
                origin,
                output,
                tint,
            } if capture.moved => {
                preview.wire = Some(GraphWirePreview {
                    source: id.clone(),
                    origin: *origin,
                    cursor: surface_point(capture.cursor, capture.pan, capture.zoom),
                    output: *output,
                    tint: *tint,
                });
            }
            _ => {}
        }
        preview
    }
}

pub fn zoom_graph_at(
    session: &mut EditorSession,
    zoom: f32,
    point: [f32; 2],
) -> Option<EditorCommandResult> {
    if !zoom.is_finite() || !point.into_iter().all(f32::is_finite) {
        return None;
    }
    let view = session.graphs().graph_snapshot()?.view;
    let zoom = zoom.clamp(0.2, 4.0);
    if view.zoom == zoom {
        return None;
    }
    let under_pointer = surface_point(point, view.pan, view.zoom);
    Some(session.graphs_mut().set_graph_viewport(
        [
            point[0] - under_pointer[0] * zoom,
            point[1] - under_pointer[1] * zoom,
        ],
        zoom,
    ))
}

fn surface_point(point: [f32; 2], pan: [f32; 2], zoom: f32) -> [f32; 2] {
    [(point[0] - pan[0]) / zoom, (point[1] - pan[1]) / zoom]
}

#[cfg(test)]
#[path = "../tests/graph_gesture.rs"]
mod tests;
