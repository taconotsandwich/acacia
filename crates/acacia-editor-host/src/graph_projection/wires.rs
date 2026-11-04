//! The curve each wire runs along. Wires between one pair of ports fan apart and a
//! wire from a node to itself loops above it, so each one shows, and takes presses,
//! on its own. A selected edge's fields stand on a card beside its wire.

use acacia_graph::{GraphEdge, GraphVariable};

use super::interaction::cubic_point;
use super::properties::{edge_property_row_count, edge_property_rows};
use super::*;

/// How far apart parallel wires' control points stand.
const WIRE_FAN_STEP: f32 = 28.0;
/// How far a loop's control points stand past its ports and above its node.
const WIRE_LOOP_REACH: f32 = 120.0;
/// How far below the midpoints of its wire and that wire's parallels a card begins.
const EDGE_PANEL_GAP: f32 = 12.0;

/// The curve a wire runs along, in surface space.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct WireCurve {
    pub start: [f32; 2],
    pub control_a: [f32; 2],
    pub control_b: [f32; 2],
    pub end: [f32; 2],
}

impl WireCurve {
    fn between(start: [f32; 2], end: [f32; 2], bend: f32) -> Self {
        let tangent = ((end[0] - start[0]).abs() * 0.5).clamp(48.0, 180.0);
        Self {
            start,
            control_a: [start[0] + tangent, start[1] + bend],
            control_b: [end[0] - tangent, end[1] + bend],
            end,
        }
    }

    fn looped(start: [f32; 2], end: [f32; 2], top: f32, bend: f32) -> Self {
        let height = top - WIRE_LOOP_REACH - bend;
        Self {
            start,
            control_a: [start[0] + WIRE_LOOP_REACH, height],
            control_b: [end[0] - WIRE_LOOP_REACH, height],
            end,
        }
    }

    pub(super) fn path(&self) -> String {
        format!(
            "M {} {} C {} {}, {} {}, {} {}",
            css_number(self.start[0]),
            css_number(self.start[1]),
            css_number(self.control_a[0]),
            css_number(self.control_a[1]),
            css_number(self.control_b[0]),
            css_number(self.control_b[1]),
            css_number(self.end[0]),
            css_number(self.end[1]),
        )
    }

    fn at(&self, t: f32) -> [f32; 2] {
        cubic_point(self.start, self.control_a, self.control_b, self.end, t)
    }

    /// The box around the curve, as near as `graph_wire_at` samples it.
    fn rect(&self) -> GraphRect {
        let (mut min, mut max) = (self.start, self.start);
        for step in 1..=24 {
            let point = self.at(step as f32 / 24.0);
            min = [min[0].min(point[0]), min[1].min(point[1])];
            max = [max[0].max(point[0]), max[1].max(point[1])];
        }
        GraphRect {
            x: min[0],
            y: min[1],
            width: max[0] - min[0],
            height: max[1] - min[1],
        }
    }
}

/// What a projected graph's wires add to its elements. `edges` are in id order,
/// which decides how parallel wires fan.
pub(super) struct WireViews<'a> {
    pub edges: Vec<&'a GraphEdge>,
    pub selected: &'a HashSet<GraphElementId>,
    pub port_anchors: &'a BTreeMap<PortId, [f32; 2]>,
    pub port_tints: &'a HashMap<PortId, [u8; 3]>,
    pub schema: Option<&'a GraphSchema>,
    pub variables: &'a [GraphVariable],
}

impl WireViews<'_> {
    pub(super) fn project(
        &self,
        element_rects: &mut BTreeMap<GraphElementId, GraphRect>,
        properties: &mut Vec<GraphPropertyProjection>,
    ) -> (Vec<GraphWireProjection>, Vec<GraphEdgePanelProjection>) {
        let mut parallel = HashMap::<(PortId, PortId), Vec<EdgeId>>::new();
        for edge in &self.edges {
            if let (Some(from), Some(to)) = (edge.from.port, edge.to.port) {
                parallel.entry((from, to)).or_default().push(edge.id);
            }
        }
        let mut wires = Vec::with_capacity(self.edges.len());
        let mut panels = Vec::new();
        for edge in &self.edges {
            let (Some(from), Some(to)) = (edge.from.port, edge.to.port) else {
                continue;
            };
            let (Some(start), Some(end)) =
                (self.port_anchors.get(&from), self.port_anchors.get(&to))
            else {
                continue;
            };
            let siblings = &parallel[&(from, to)];
            let index = siblings
                .iter()
                .position(|id| *id == edge.id)
                .unwrap_or_default() as f32;
            let top = (edge.from.node == edge.to.node)
                .then(|| element_rects.get(&GraphElementId::Node(edge.from.node)))
                .flatten()
                .map(|node| node.y);
            let middle = (siblings.len() - 1) as f32 / 2.0;
            let curve_at = |index: f32| match top {
                Some(top) => WireCurve::looped(*start, *end, top, index * WIRE_FAN_STEP),
                None => WireCurve::between(*start, *end, (index - middle) * WIRE_FAN_STEP),
            };
            let curve = curve_at(index);
            let selected = self.selected.contains(&GraphElementId::Edge(edge.id));
            wires.push(GraphWireProjection {
                id: edge.id,
                path: curve.path(),
                start: curve.start,
                control_a: curve.control_a,
                control_b: curve.control_b,
                end: curve.end,
                selected,
                tint: self
                    .port_tints
                    .get(&from)
                    .copied()
                    .unwrap_or(TINT_PALETTE[0]),
            });
            element_rects.insert(GraphElementId::Edge(edge.id), curve.rect());
            if selected {
                // The card stands below the whole fan, so each parallel still takes presses.
                let bottom = (0..siblings.len())
                    .map(|sibling| curve_at(sibling as f32).at(0.5)[1])
                    .fold(f32::MIN, f32::max);
                panels.extend(self.panel(edge, &curve, bottom, properties));
            }
        }
        (wires, panels)
    }

    /// The card for a selected edge, when it has fields to show.
    fn panel(
        &self,
        edge: &GraphEdge,
        curve: &WireCurve,
        bottom: f32,
        properties: &mut Vec<GraphPropertyProjection>,
    ) -> Option<GraphEdgePanelProjection> {
        let rows = edge_property_row_count(edge, self.schema);
        if rows == 0 {
            return None;
        }
        let rect = GraphRect {
            x: curve.at(0.5)[0] - NODE_WIDTH / 2.0,
            y: bottom + EDGE_PANEL_GAP,
            width: NODE_WIDTH,
            height: NODE_HEADER_HEIGHT + rows as f32 * PROPERTY_ROW_HEIGHT + 8.0,
        };
        let prop_start = properties.len();
        properties.extend(edge_property_rows(edge, rect, self.schema, self.variables));
        let declared = self
            .schema
            .and_then(|schema| schema.edge_kind(&edge.kind.key));
        Some(GraphEdgePanelProjection {
            id: edge.id,
            title: declared.map_or_else(
                || descriptor_label(&edge.kind.key).to_string(),
                |kind| kind.display_name.clone(),
            ),
            kind: edge.kind.key.to_string(),
            rect,
            prop_start,
            prop_count: properties.len() - prop_start,
        })
    }
}

/// The path of a plain wire between two points, as a wire still being drawn runs.
pub fn graph_wire_segment(start: [f32; 2], end: [f32; 2]) -> String {
    WireCurve::between(start, end, 0.0).path()
}
