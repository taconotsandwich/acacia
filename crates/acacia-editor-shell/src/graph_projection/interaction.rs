use super::*;

pub(super) fn graph_wire_segment(start: [f32; 2], end: [f32; 2]) -> String {
    let tangent = ((end[0] - start[0]).abs() * 0.5).clamp(48.0, 180.0);
    format!(
        "M {} {} C {} {}, {} {}, {} {}",
        css_number(start[0]),
        css_number(start[1]),
        css_number(start[0] + tangent),
        css_number(start[1]),
        css_number(end[0] - tangent),
        css_number(end[1]),
        css_number(end[0]),
        css_number(end[1]),
    )
}

/// Pick the nearest projected cubic wire within `tolerance` canvas pixels.
/// Sampling is deterministic and sufficiently dense for the compact editor
/// curves; stable edge id breaks an exact-distance tie.
pub(crate) fn graph_wire_at(
    wires: &[GraphWireProjection],
    point: [f32; 2],
    tolerance: f32,
) -> Option<EdgeId> {
    let tolerance_sq = tolerance.max(0.0).powi(2);
    wires
        .iter()
        .filter_map(|wire| {
            let tangent = ((wire.end[0] - wire.start[0]).abs() * 0.5).clamp(48.0, 180.0);
            let control_a = [wire.start[0] + tangent, wire.start[1]];
            let control_b = [wire.end[0] - tangent, wire.end[1]];
            let mut previous = wire.start;
            let mut best = f32::INFINITY;
            for step in 1..=24 {
                let current = cubic_point(
                    wire.start,
                    control_a,
                    control_b,
                    wire.end,
                    step as f32 / 24.0,
                );
                best = best.min(point_segment_distance_sq(point, previous, current));
                previous = current;
            }
            (best <= tolerance_sq).then_some((best, wire.id))
        })
        .min_by(|(distance_a, id_a), (distance_b, id_b)| {
            distance_a
                .total_cmp(distance_b)
                .then_with(|| id_a.cmp(id_b))
        })
        .map(|(_, id)| id)
}

/// Classification of the element under a surface-space point, in the same
/// coordinate space `graph_wire_at` samples. `kind` is one of
/// `port`/`node`/`edge`/`group`/`note`, or `""` for empty space.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct GraphHit {
    pub(crate) kind: &'static str,
    pub(crate) id: String,
}

/// Pure hit-test over the projected geometry. Priority, highest first: a port
/// rect, a node rect, a wire within 7px, then a group or note rect; empty space
/// otherwise. Ports and nodes deliberately outrank the wire so grabbing a port
/// that straddles a node edge is never stolen by a wire routed behind it. Same
/// surface coordinate space as `graph_wire_at`; unit-testable without any UI.
///
/// Within a kind, overlapping rects resolve to the one painted on top. The
/// Slint model pushes each kind's rows in ascending-id order (see the
/// `sort_by_key(|.| .id)` passes in `project`) and a Slint `for` paints in
/// model order, so the greatest-id row paints last and lands topmost. Node,
/// group and note passes therefore pick the *greatest*-id covering rect, so a
/// click lands on what the user sees, not on whatever is buried underneath.
/// Ports keep first-match: they are the highest-priority kind and never
/// overlap within a node, so their order is immaterial and cheaper left as-is.
pub(crate) fn graph_hit_at(
    element_rects: &BTreeMap<GraphElementId, GraphRect>,
    wires: &[GraphWireProjection],
    point: [f32; 2],
) -> GraphHit {
    if let Some(id) = first_rect_hit(element_rects, point, |element| match element {
        GraphElementId::Port(id) => Some(id.to_string()),
        _ => None,
    }) {
        return GraphHit { kind: "port", id };
    }
    if let Some(id) = topmost_rect_hit(element_rects, point, |element| match element {
        GraphElementId::Node(id) => Some(id.to_string()),
        _ => None,
    }) {
        return GraphHit { kind: "node", id };
    }
    if let Some(edge) = graph_wire_at(wires, point, 7.0) {
        return GraphHit {
            kind: "edge",
            id: edge.to_string(),
        };
    }
    if let Some(id) = topmost_rect_hit(element_rects, point, |element| match element {
        GraphElementId::Group(id) => Some(id.to_string()),
        _ => None,
    }) {
        return GraphHit { kind: "group", id };
    }
    if let Some(id) = topmost_rect_hit(element_rects, point, |element| match element {
        GraphElementId::Note(id) => Some(id.to_string()),
        _ => None,
    }) {
        return GraphHit { kind: "note", id };
    }
    GraphHit::default()
}

/// The first element (in ascending id order) of the selected kind whose rect
/// covers the point. Used only for the port pass, where ports never overlap
/// within a node, so first-match is deterministic and paint order is moot.
fn first_rect_hit<F>(
    element_rects: &BTreeMap<GraphElementId, GraphRect>,
    point: [f32; 2],
    mut select: F,
) -> Option<String>
where
    F: FnMut(&GraphElementId) -> Option<String>,
{
    element_rects.iter().find_map(|(element, rect)| {
        let id = select(element)?;
        rect_contains(rect, point).then_some(id)
    })
}

/// The topmost element of the selected kind whose rect covers the point: the
/// greatest-id covering rect, found by scanning the `BTreeMap` in descending
/// order. Greatest id = last pushed to the Slint model = last painted = drawn
/// on top (see `graph_hit_at`), so this returns the element the user sees when
/// same-kind rects overlap. Deterministic, matching the projection's stability.
fn topmost_rect_hit<F>(
    element_rects: &BTreeMap<GraphElementId, GraphRect>,
    point: [f32; 2],
    mut select: F,
) -> Option<String>
where
    F: FnMut(&GraphElementId) -> Option<String>,
{
    element_rects.iter().rev().find_map(|(element, rect)| {
        let id = select(element)?;
        rect_contains(rect, point).then_some(id)
    })
}

fn rect_contains(rect: &GraphRect, point: [f32; 2]) -> bool {
    point[0] >= rect.x
        && point[0] <= rect.x + rect.width
        && point[1] >= rect.y
        && point[1] <= rect.y + rect.height
}

/// Every top-level canvas element whose rect intersects the marquee `band`, in
/// stable id order. Same surface coordinate space as `graph_hit_at`.
///
/// Only nodes, groups and notes participate. Ports are sub-parts of a node -- a
/// rubber-band over a node must not also scoop up its ports -- and an edge's rect
/// is the loose bounding box of a curved wire, whose overlap does not imply the
/// curve actually crosses the band, so both are excluded. Intersection is
/// inclusive of touching edges, matching `rect_contains`'s treatment of a rect
/// boundary as inside.
pub(crate) fn graph_elements_in_rect(
    element_rects: &BTreeMap<GraphElementId, GraphRect>,
    band: GraphRect,
) -> Vec<GraphElementId> {
    element_rects
        .iter()
        .filter(|(element, _)| {
            matches!(
                element,
                GraphElementId::Node(_) | GraphElementId::Group(_) | GraphElementId::Note(_)
            )
        })
        .filter(|(_, rect)| rects_intersect(rect, &band))
        .map(|(element, _)| *element)
        .collect()
}

/// Inclusive rectangle overlap: two rects intersect when they overlap or merely
/// touch at an edge, matching `rect_contains`'s inclusive point test.
fn rects_intersect(a: &GraphRect, b: &GraphRect) -> bool {
    a.x <= b.x + b.width && b.x <= a.x + a.width && a.y <= b.y + b.height && b.y <= a.y + a.height
}

/// One creatable-node candidate the search popover ranks against its filter. Only
/// the two fields the ranker compares are carried; the ranker returns source
/// indices, so the caller keeps the full option (which also holds the `kind` the
/// create command commits).
#[derive(Clone, Copy, Debug)]
pub(crate) struct GraphCreateCandidate<'a> {
    pub(crate) label: &'a str,
    pub(crate) category: &'a str,
}

/// Rank the create-popover `candidates` against a search `filter`, returning the
/// surviving source indices in ranked order. The match tiers, best first, are:
///
/// 1. the filter is a case-insensitive prefix of the candidate's label,
/// 2. the filter appears anywhere in the label (a non-prefix substring),
/// 3. the filter appears in the candidate's category (a candidate that already
///    matched on its label is never re-listed under its category).
///
/// A candidate matching none of the three is dropped. Within a tier the source
/// order is preserved (a stable partition), so the palette keeps its authored
/// grouping among equally-ranked entries. An empty or whitespace-only filter is
/// the passthrough case: every index in source order, so the popover shows the
/// full categorized list unchanged. Pure and UI-free, so it is unit-testable
/// without any Slint or editor state.
pub(crate) fn rank_graph_create_options(
    candidates: &[GraphCreateCandidate<'_>],
    filter: &str,
) -> Vec<usize> {
    let needle = filter.trim().to_lowercase();
    if needle.is_empty() {
        return (0..candidates.len()).collect();
    }
    let mut prefix = Vec::new();
    let mut substring = Vec::new();
    let mut category = Vec::new();
    for (index, candidate) in candidates.iter().enumerate() {
        let label = candidate.label.to_lowercase();
        if label.starts_with(&needle) {
            prefix.push(index);
        } else if label.contains(&needle) {
            substring.push(index);
        } else if candidate.category.to_lowercase().contains(&needle) {
            category.push(index);
        }
    }
    prefix.extend(substring);
    prefix.extend(category);
    prefix
}

/// Grid that the drag snap rounds an unaligned axis to, in surface pixels. Small
/// enough to feel free while dragging, large enough to line rows and columns up.
pub(crate) const GRAPH_SNAP_GRID: f32 = 8.0;

/// Alignment capture radius in surface pixels. A dragged edge or center within
/// this distance of another element's matching feature snaps to exact alignment.
/// Kept a hair tighter than one grid cell so alignment reads as intentional
/// rather than sticky.
pub(crate) const GRAPH_ALIGN_THRESHOLD: f32 = 6.0;

/// One alignment guide emitted by `graph_drag_snap`, in surface coordinates. A
/// `vertical` guide is a column at `position` on the x axis spanning `span_from`
/// to `span_to` in y; a `horizontal` guide is the transpose. The span always
/// covers both the dragged element (at its snapped position) and the element it
/// aligned to, so the drawn line visibly ties the two together.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct GraphGuide {
    pub(crate) orientation: &'static str,
    pub(crate) position: f32,
    pub(crate) span_from: f32,
    pub(crate) span_to: f32,
}

/// Result of snapping a dragged element's desired top-left: the resolved surface
/// position plus any alignment guides to draw. Computed purely from geometry, so
/// it is unit-testable without any UI.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct GraphSnap {
    pub(crate) position: [f32; 2],
    pub(crate) guides: Vec<GraphGuide>,
}

/// Snap a dragged element's desired top-left against the rest of the canvas.
///
/// Each axis resolves independently. If any edge or center of the dragged rect
/// (at the desired position) lands within `threshold` of the matching feature of
/// another top-level element, that axis snaps to the exact alignment and a guide
/// is emitted; otherwise the axis rounds to the nearest `grid` multiple and emits
/// no guide. Alignment always beats grid on an axis, and because the axes resolve
/// separately x can align while y grids. Only nodes, groups and notes take part --
/// ports and edges are sub-parts, and the dragged element never aligns to itself.
///
/// Ties resolve deterministically: the nearest candidate wins, and on an exact
/// distance tie the first in iteration order (BTreeMap id order, then the dragged
/// rect's low/center/high feature order) is kept.
pub(crate) fn graph_drag_snap(
    element_rects: &BTreeMap<GraphElementId, GraphRect>,
    dragged: GraphElementId,
    desired: [f32; 2],
    grid: f32,
    threshold: f32,
) -> GraphSnap {
    let Some(dragged_rect) = element_rects.get(&dragged) else {
        // Nothing to align against the missing rect -- fall back to a pure grid
        // snap so the caller still gets a lattice-aligned position.
        return GraphSnap {
            position: [grid_snap(desired[0], grid), grid_snap(desired[1], grid)],
            guides: Vec::new(),
        };
    };

    let others: Vec<GraphRect> = element_rects
        .iter()
        .filter(|(id, _)| **id != dragged)
        .filter(|(id, _)| {
            matches!(
                **id,
                GraphElementId::Node(_) | GraphElementId::Group(_) | GraphElementId::Note(_)
            )
        })
        .map(|(_, rect)| *rect)
        .collect();

    let x_align = axis_alignment(desired[0], dragged_rect.width, &others, threshold, |rect| {
        (rect.x, rect.x + rect.width)
    });
    let y_align = axis_alignment(
        desired[1],
        dragged_rect.height,
        &others,
        threshold,
        |rect| (rect.y, rect.y + rect.height),
    );

    let snapped_x = x_align
        .as_ref()
        .map(|alignment| alignment.coord)
        .unwrap_or_else(|| grid_snap(desired[0], grid));
    let snapped_y = y_align
        .as_ref()
        .map(|alignment| alignment.coord)
        .unwrap_or_else(|| grid_snap(desired[1], grid));

    let mut guides = Vec::new();
    if let Some(alignment) = &x_align {
        // Vertical guide: the aligned column, spanning y across both the snapped
        // dragged rect and the rect it matched.
        let from = snapped_y.min(alignment.other.y);
        let to = (snapped_y + dragged_rect.height).max(alignment.other.y + alignment.other.height);
        guides.push(GraphGuide {
            orientation: "vertical",
            position: alignment.line,
            span_from: from,
            span_to: to,
        });
    }
    if let Some(alignment) = &y_align {
        // Horizontal guide: the aligned row, spanning x across both rects.
        let from = snapped_x.min(alignment.other.x);
        let to = (snapped_x + dragged_rect.width).max(alignment.other.x + alignment.other.width);
        guides.push(GraphGuide {
            orientation: "horizontal",
            position: alignment.line,
            span_from: from,
            span_to: to,
        });
    }

    GraphSnap {
        position: [snapped_x, snapped_y],
        guides,
    }
}

/// Round `value` to the nearest multiple of `grid`. A non-positive grid disables
/// rounding (returns the value unchanged) as a defensive no-op guard.
fn grid_snap(value: f32, grid: f32) -> f32 {
    if grid <= 0.0 {
        value
    } else {
        (value / grid).round() * grid
    }
}

/// The winning alignment on one axis: the snapped top-left `coord`, the aligned
/// line `position`, and the `other` rect that was matched (for the guide span).
struct AxisAlignment {
    coord: f32,
    line: f32,
    other: GraphRect,
}

/// Best alignment of the dragged rect's three features (low edge, center, high
/// edge) against the same three features of every other rect on one axis, within
/// `threshold`. `extent` yields each rect's (low, high) on the axis; `desired` and
/// `size` are the dragged rect's desired low edge and size on that axis. Returns
/// the nearest match, first-in-iteration-order on an exact tie, or `None`.
fn axis_alignment(
    desired: f32,
    size: f32,
    others: &[GraphRect],
    threshold: f32,
    extent: impl Fn(&GraphRect) -> (f32, f32),
) -> Option<AxisAlignment> {
    // Dragged features and the offset from each back to the rect's low edge, so a
    // matched line maps straight to a snapped top-left (`coord = line - offset`).
    let features = [desired, desired + size / 2.0, desired + size];
    let offsets = [0.0, size / 2.0, size];
    let mut best: Option<(f32, AxisAlignment)> = None;
    for other in others {
        let (low, high) = extent(other);
        let targets = [low, (low + high) / 2.0, high];
        for (feature, offset) in features.iter().zip(offsets.iter()) {
            for target in targets {
                let distance = (target - feature).abs();
                if distance > threshold {
                    continue;
                }
                // Strictly-nearest wins; on an exact tie the earlier candidate
                // (outer-to-inner iteration order) is kept, so results are stable.
                let closer = match &best {
                    Some((best_distance, _)) => distance < *best_distance,
                    None => true,
                };
                if closer {
                    best = Some((
                        distance,
                        AxisAlignment {
                            coord: target - offset,
                            line: target,
                            other: *other,
                        },
                    ));
                }
            }
        }
    }
    best.map(|(_, alignment)| alignment)
}

pub(super) fn cubic_point(
    start: [f32; 2],
    control_a: [f32; 2],
    control_b: [f32; 2],
    end: [f32; 2],
    t: f32,
) -> [f32; 2] {
    let inverse = 1.0 - t;
    let a = inverse.powi(3);
    let b = 3.0 * inverse.powi(2) * t;
    let c = 3.0 * inverse * t.powi(2);
    let d = t.powi(3);
    [
        start[0] * a + control_a[0] * b + control_b[0] * c + end[0] * d,
        start[1] * a + control_a[1] * b + control_b[1] * c + end[1] * d,
    ]
}

fn point_segment_distance_sq(point: [f32; 2], start: [f32; 2], end: [f32; 2]) -> f32 {
    let segment = [end[0] - start[0], end[1] - start[1]];
    let length_sq = segment[0] * segment[0] + segment[1] * segment[1];
    if length_sq <= f32::EPSILON {
        return (point[0] - start[0]).powi(2) + (point[1] - start[1]).powi(2);
    }
    let t = (((point[0] - start[0]) * segment[0] + (point[1] - start[1]) * segment[1]) / length_sq)
        .clamp(0.0, 1.0);
    let closest = [start[0] + segment[0] * t, start[1] + segment[1] * t];
    (point[0] - closest[0]).powi(2) + (point[1] - closest[1]).powi(2)
}
