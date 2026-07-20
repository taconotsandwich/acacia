use super::*;

pub(crate) fn graph_bounds(graph: &GraphDocument) -> GraphRect {
    let mut min_x = 0.0f32;
    let mut min_y = 0.0f32;
    let mut max_x = 0.0f32;
    let mut max_y = 0.0f32;
    let mut initialized = false;
    for node in &graph.nodes {
        let layout = node_layout(node, [0.0, 0.0]);
        include_rect(
            &mut min_x,
            &mut min_y,
            &mut max_x,
            &mut max_y,
            &mut initialized,
            layout,
        );
    }
    for group in &graph.groups {
        include_rect(
            &mut min_x,
            &mut min_y,
            &mut max_x,
            &mut max_y,
            &mut initialized,
            GraphRect {
                x: group.bounds[0],
                y: group.bounds[1],
                width: group.bounds[2],
                height: group.bounds[3],
            },
        );
    }
    for note in &graph.notes {
        include_rect(
            &mut min_x,
            &mut min_y,
            &mut max_x,
            &mut max_y,
            &mut initialized,
            GraphRect {
                x: note.position[0],
                y: note.position[1],
                width: note.size[0],
                height: note.size[1],
            },
        );
    }
    GraphRect {
        x: min_x,
        y: min_y,
        width: (max_x - min_x).max(1.0),
        height: (max_y - min_y).max(1.0),
    }
}

#[allow(clippy::too_many_arguments)]
fn include_rect(
    min_x: &mut f32,
    min_y: &mut f32,
    max_x: &mut f32,
    max_y: &mut f32,
    initialized: &mut bool,
    rect: GraphRect,
) {
    if !*initialized {
        *min_x = rect.x;
        *min_y = rect.y;
        *max_x = rect.x + rect.width;
        *max_y = rect.y + rect.height;
        *initialized = true;
        return;
    }
    *min_x = min_x.min(rect.x);
    *min_y = min_y.min(rect.y);
    *max_x = max_x.max(rect.x + rect.width);
    *max_y = max_y.max(rect.y + rect.height);
}

/// The uniform, aspect-preserving projection of a surface-space region into the
/// minimap box, centered within it. `scale` is minimap-pixels per surface unit,
/// and `offset` is the top-left of the fitted region inside the box, so a surface
/// point `p` lands at minimap-local
/// `[offset[0] + (p.x - region.x) * scale, offset[1] + (p.y - region.y) * scale]`.
///
/// The Slint minimap mirrors this exact arithmetic *reactively*: during a pan or
/// a minimap drag the viewport rect (and thus the fit) shifts every frame with no
/// round-trip through Rust (the capture invariant keeps the gesture local), so the
/// transform cannot be pushed pre-computed. This helper is the unit-tested oracle
/// for that declarative mirror, the same way [`graph_wire_segment`] mirrors the
/// wire overlay.
#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) struct MinimapTransform {
    pub(crate) region: GraphRect,
    pub(crate) scale: f32,
    pub(crate) offset: [f32; 2],
}

/// The surface-space region a minimap frames: the union of the graph's content
/// bounds and the current viewport rect, so both the whole graph and where the
/// user is currently looking stay visible. A zero-size `content` rect is the
/// empty-graph sentinel and drops out, leaving the viewport rect to fill the box.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn minimap_fit_region(content: GraphRect, viewport: GraphRect) -> GraphRect {
    if content.width <= 0.0 || content.height <= 0.0 {
        return viewport;
    }
    let min_x = content.x.min(viewport.x);
    let min_y = content.y.min(viewport.y);
    let max_x = (content.x + content.width).max(viewport.x + viewport.width);
    let max_y = (content.y + content.height).max(viewport.y + viewport.height);
    GraphRect {
        x: min_x,
        y: min_y,
        width: max_x - min_x,
        height: max_y - min_y,
    }
}

/// Fit `region` into a `box_size` (`[width, height]`) minimap. See
/// [`MinimapTransform`]. A degenerate region yields a zero scale (the caller draws
/// nothing meaningful) rather than a division by zero.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn minimap_transform(region: GraphRect, box_size: [f32; 2]) -> MinimapTransform {
    let scale = if region.width <= 0.0 || region.height <= 0.0 {
        0.0
    } else {
        (box_size[0] / region.width).min(box_size[1] / region.height)
    };
    let offset = [
        (box_size[0] - region.width * scale) / 2.0,
        (box_size[1] - region.height * scale) / 2.0,
    ];
    MinimapTransform {
        region,
        scale,
        offset,
    }
}
