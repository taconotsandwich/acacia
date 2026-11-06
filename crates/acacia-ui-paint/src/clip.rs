mod mask;

pub use mask::{UiClipMaskUniform, is_maskable};

/// Names one node of a [`ClipTree`].
///
/// A draw batch and a hit test both carry one of these instead of a rectangle
/// of their own, so the nesting behind it is stated once and read the same way
/// by both.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct ClipId(u32);

impl ClipId {
    /// The tree's root: content under it is cut by nothing.
    pub const ROOT: Self = Self(0);
}

/// What one clip node cuts to, in canvas pixels.
///
/// Every shape answers the same two questions: the rectangle it fits inside,
/// and whether it holds a point. The tree asks nothing else, so a shape a
/// scissor cannot express nests exactly like one it can, and the pointer is
/// answered from the shape itself rather than from whatever triangles were fed
/// to the hardware.
#[derive(Debug, Clone, PartialEq)]
pub enum ClipShape {
    /// Nothing is cut away. Only the root carries this.
    Everything,
    /// An axis-aligned rectangle `[x, y, width, height]`. This is the shape a
    /// scissor rectangle expresses exactly, which is what keeps it on the
    /// hardware fast path.
    Rect([f32; 4]),
    /// A rectangle whose corners are rounded by `[top_left, top_right,
    /// bottom_right, bottom_left]` horizontal/vertical pairs, in pixels. CSS's corner overlap rule is
    /// applied before a shape is built, so the radii here already fit.
    RoundedRect {
        rect: [f32; 4],
        radii: [[f32; 2]; 4],
    },
    /// An axis-aligned ellipse. A circle is the case where the two radii agree,
    /// so `circle()` and `ellipse()` are one shape with one containment rule
    /// rather than two spellings of it.
    Ellipse { center: [f32; 2], radii: [f32; 2] },
    /// A closed polygon, and the rule that decides which side of its edges is
    /// inside. Fewer than three points enclose nothing.
    Polygon {
        points: Vec<[f32; 2]>,
        even_odd: bool,
    },
}

/// Everything a clip and its ancestors together let through.
#[derive(Debug, Clone, Copy, PartialEq)]
enum ClipBounds {
    /// The whole canvas.
    Unbounded,
    /// One axis-aligned rectangle `[x, y, width, height]`.
    Rect([f32; 4]),
    /// Nothing at all: the nesting cut every last pixel away.
    Empty,
}

/// One node: a shape, the clip it nests inside, and what the two together let
/// through.
#[derive(Debug, Clone, PartialEq)]
struct ClipNode {
    parent: ClipId,
    shape: ClipShape,
    bounds: ClipBounds,
    /// Whether this node and everything above it are rectangles, so a scissor
    /// cuts them exactly.
    rectangular: bool,
    /// Where this node's shape sits among the frame's mask uniforms, for the
    /// shapes a stencil cuts and nothing for the ones a scissor already does.
    mask_slot: Option<u32>,
}

/// The clips of one painted frame, held once and referred to by [`ClipId`].
///
/// Clipping is nested: a box cuts what it and its descendants paint, inside
/// whatever already cut the box. Rather than every batch and every hit test
/// carrying its own intersection of that chain, the chain is a tree here, and
/// they carry the node they are under. Pushing the same shape under the same
/// parent twice returns the same node, so a subtree that clips its children
/// identically is one node however many batches reference it.
///
/// An axis-aligned rectangle stays exactly a rectangle all the way down, which
/// is what lets a batch under it be drawn with a scissor rather than a mask.
/// A shaped clip keeps its bounding rectangle for the scissor and its own
/// shape for coverage, so the scissor is only ever too generous, never too
/// tight, and [`ClipTree::is_rectangular`] says which of the two a batch needs.
#[derive(Debug, Clone, PartialEq)]
pub struct ClipTree {
    nodes: Vec<ClipNode>,
}

impl ClipTree {
    pub fn new() -> Self {
        Self {
            nodes: vec![ClipNode {
                parent: ClipId::ROOT,
                shape: ClipShape::Everything,
                bounds: ClipBounds::Unbounded,
                rectangular: true,
                mask_slot: None,
            }],
        }
    }

    /// Forget every clip but the root.
    pub fn clear(&mut self) {
        self.nodes.truncate(1);
    }

    /// How many nodes the tree holds, the root included.
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    /// Whether the tree holds nothing but its root.
    pub fn is_empty(&self) -> bool {
        self.nodes.len() == 1
    }

    /// The clip an axis-aligned rectangle states inside `parent`.
    ///
    /// The same rectangle under the same parent is the same clip, so this
    /// returns the node that already says it when there is one.
    pub fn push_rect(&mut self, parent: ClipId, rect: [f32; 4]) -> ClipId {
        self.push_shape(parent, ClipShape::Rect(rect))
    }

    /// The clip `shape` states inside `parent`, deduplicated the same way.
    pub fn push_shape(&mut self, parent: ClipId, shape: ClipShape) -> ClipId {
        if let Some(index) = self
            .nodes
            .iter()
            .position(|node| node.parent == parent && node.shape == shape)
        {
            return ClipId(index as u32);
        }
        let bounds = self.bounds_of(parent).intersect(shape.bounds());
        let rectangular = self.node(parent).rectangular && shape.is_rectangular();
        let mask_slot = mask::is_maskable(&shape).then(|| self.mask_count() as u32);
        self.nodes.push(ClipNode {
            parent,
            shape,
            bounds,
            rectangular,
            mask_slot,
        });
        ClipId(self.nodes.len() as u32 - 1)
    }

    /// The clip `id` nests inside. The root is its own parent.
    pub fn parent(&self, id: ClipId) -> ClipId {
        self.node(id).parent
    }

    /// What `id` itself cuts to, ignoring everything it nests inside.
    pub fn shape(&self, id: ClipId) -> &ClipShape {
        &self.node(id).shape
    }

    /// Whether a scissor rectangle cuts `id` exactly.
    ///
    /// Rectangles intersect to a rectangle however deep they nest, and the
    /// hardware scissor states that for free. One shaped clip anywhere in the
    /// chain and it no longer does: what lies between the shape and its
    /// bounding rectangle has to be masked per fragment instead.
    pub fn is_rectangular(&self, id: ClipId) -> bool {
        self.node(id).rectangular
    }

    /// How many of the tree's shapes a stencil cuts, which is how many mask
    /// uniforms the frame needs.
    pub fn mask_count(&self) -> usize {
        self.nodes
            .iter()
            .filter(|node| node.mask_slot.is_some())
            .count()
    }

    /// Every shape a stencil cuts, with the slot it was given.
    pub fn mask_shapes(&self) -> impl Iterator<Item = (u32, &ClipShape)> + '_ {
        self.nodes
            .iter()
            .filter_map(|node| Some((node.mask_slot?, &node.shape)))
    }

    /// The shapes that have to be marked in the stencil before a batch under
    /// `id` is drawn, innermost first.
    ///
    /// A rectangular node contributes nothing: the scissor cuts it exactly
    /// already, and marking it would only be a slower way of saying the same
    /// thing. Every shaped ancestor participates in the intersection.
    pub fn stencil_chain(&self, id: ClipId) -> Vec<u32> {
        self.stencil_chain_since(id, ClipId::ROOT)
    }

    /// Shapes inside an isolation boundary; the boundary is applied at composite time.
    pub fn stencil_chain_since(&self, id: ClipId, stop: ClipId) -> Vec<u32> {
        let mut chain = Vec::new();
        let mut current = id;
        while current != stop && current != ClipId::ROOT {
            let node = self.node(current);
            if let Some(slot) = node.mask_slot {
                chain.push(slot);
            }
            current = node.parent;
        }
        chain
    }

    pub fn rect_since(&self, id: ClipId, stop: ClipId) -> Option<[f32; 4]> {
        let mut bounds = ClipBounds::Unbounded;
        let mut current = id;
        while current != stop && current != ClipId::ROOT {
            let node = self.node(current);
            bounds = bounds.intersect(node.shape.bounds());
            current = node.parent;
        }
        match bounds {
            ClipBounds::Unbounded => None,
            ClipBounds::Rect(rect) => Some(rect),
            ClipBounds::Empty => Some([0.0; 4]),
        }
    }

    /// The rectangle `id` and its ancestors together let through, or `None`
    /// when they cut nothing away.
    ///
    /// A clip that lets nothing through reports an empty rectangle rather than
    /// `None`, so a caller that draws what it is given draws nothing. A shaped
    /// clip reports the rectangle its shape fits inside.
    pub fn rect(&self, id: ClipId) -> Option<[f32; 4]> {
        match self.bounds_of(id) {
            ClipBounds::Unbounded => None,
            ClipBounds::Rect(rect) => Some(rect),
            ClipBounds::Empty => Some([0.0, 0.0, 0.0, 0.0]),
        }
    }

    /// The scissor rectangle a batch under `id` is drawn with, or `None` when
    /// the whole target is free.
    pub fn scissor(&self, id: ClipId) -> Option<[u32; 4]> {
        self.rect(id).map(|rect| {
            [
                rect[0].max(0.0) as u32,
                rect[1].max(0.0) as u32,
                rect[2].max(0.0) as u32,
                rect[3].max(0.0) as u32,
            ]
        })
    }

    /// Whether `point` survives `id` and everything it nests inside.
    ///
    /// This is the question hit testing asks, and it is answered from the same
    /// shapes the scissor comes from, so what the pointer reaches is what the
    /// screen shows. The bounding rectangle settles it for a chain that closed
    /// to nothing; every shape along the chain then settles the pixels the
    /// bounding rectangle was too generous about.
    pub fn contains(&self, id: ClipId, point: [f32; 2]) -> bool {
        if !self.bounds_of(id).contains(point) {
            return false;
        }
        let mut current = id;
        loop {
            let node = self.node(current);
            if !node.shape.contains(point) {
                return false;
            }
            if current == ClipId::ROOT {
                return true;
            }
            current = node.parent;
        }
    }

    fn node(&self, id: ClipId) -> &ClipNode {
        &self.nodes[id.0 as usize]
    }

    fn bounds_of(&self, id: ClipId) -> ClipBounds {
        self.node(id).bounds
    }
}

impl Default for ClipTree {
    fn default() -> Self {
        Self::new()
    }
}

impl ClipShape {
    /// A rounded rectangle, or the plain rectangle it is when no corner is
    /// rounded. Naming the square case keeps it on the scissor fast path
    /// however it was written.
    pub fn rounded_rect(rect: [f32; 4], radii: [[f32; 2]; 4]) -> Self {
        let radii = constrain_corner_radii(radii, rect[2], rect[3]);
        if radii
            .iter()
            .all(|radius| radius[0] <= 0.0 || radius[1] <= 0.0)
        {
            Self::Rect(rect)
        } else {
            Self::RoundedRect { rect, radii }
        }
    }

    /// Whether a scissor rectangle expresses this shape exactly.
    pub fn is_rectangular(&self) -> bool {
        matches!(self, Self::Everything | Self::Rect(_))
    }

    /// Whether this shape holds `point`. The boundary counts as inside, so a
    /// pointer on the last row of pixels a shape keeps reaches what it is
    /// over.
    pub fn contains(&self, point: [f32; 2]) -> bool {
        match self {
            Self::Everything => true,
            Self::Rect(rect) => rect_contains(*rect, point),
            Self::RoundedRect { rect, radii } => rounded_rect_contains(*rect, *radii, point),
            Self::Ellipse { center, radii } => ellipse_contains(*center, *radii, point),
            Self::Polygon { points, even_odd } => polygon_contains(points, *even_odd, point),
        }
    }

    fn bounds(&self) -> ClipBounds {
        match self {
            Self::Everything => ClipBounds::Unbounded,
            Self::Rect(rect) | Self::RoundedRect { rect, .. } => ClipBounds::of_rect(*rect),
            Self::Ellipse { center, radii } => ClipBounds::of_rect([
                center[0] - radii[0],
                center[1] - radii[1],
                radii[0] * 2.0,
                radii[1] * 2.0,
            ]),
            Self::Polygon { points, .. } => polygon_bounds(points),
        }
    }
}

/// Apply CSS's shared corner-overlap scale to horizontal and vertical radii.
pub fn constrain_corner_radii(radii: [[f32; 2]; 4], width: f32, height: f32) -> [[f32; 2]; 4] {
    let radii = radii.map(|radius| radius.map(|value| value.max(0.0)));
    let [tl, tr, br, bl] = radii;
    let mut scale = 1.0f64;
    for (a, b, extent) in [
        (tl[0], tr[0], width),
        (bl[0], br[0], width),
        (tl[1], bl[1], height),
        (tr[1], br[1], height),
    ] {
        let sum = f64::from(a) + f64::from(b);
        if sum > 0.0 {
            scale = scale.min(f64::from(extent.max(0.0)) / sum);
        }
    }
    radii.map(|radius| radius.map(|value| (f64::from(value) * scale) as f32))
}

impl ClipBounds {
    /// The bounds a rectangle states. One with no area cuts everything away,
    /// which is a rectangle no pixel is inside rather than a hairline one.
    fn of_rect(rect: [f32; 4]) -> Self {
        if rect[2] > 0.0 && rect[3] > 0.0 {
            Self::Rect(rect)
        } else {
            Self::Empty
        }
    }

    /// What survives both. Nesting is repeated intersection, so this is the one
    /// place the nesting rule is written.
    fn intersect(self, inner: Self) -> Self {
        match (self, inner) {
            (Self::Empty, _) | (_, Self::Empty) => Self::Empty,
            (Self::Unbounded, other) | (other, Self::Unbounded) => other,
            (Self::Rect(a), Self::Rect(b)) => {
                let x = a[0].max(b[0]);
                let y = a[1].max(b[1]);
                let right = (a[0] + a[2]).min(b[0] + b[2]);
                let bottom = (a[1] + a[3]).min(b[1] + b[3]);
                if right > x && bottom > y {
                    Self::Rect([x, y, right - x, bottom - y])
                } else {
                    Self::Empty
                }
            }
        }
    }

    fn contains(self, point: [f32; 2]) -> bool {
        match self {
            Self::Unbounded => true,
            Self::Rect(rect) => rect_contains(rect, point),
            Self::Empty => false,
        }
    }
}

fn rect_contains([x, y, width, height]: [f32; 4], [px, py]: [f32; 2]) -> bool {
    width > 0.0 && height > 0.0 && px >= x && px <= x + width && py >= y && py <= y + height
}

/// Inside the rectangle, and inside the arc of whichever corner claims the
/// point. A corner only claims points inside its own rectangle, so the straight
/// stretches of every edge never consult an arc at all.
fn rounded_rect_contains(rect: [f32; 4], radii: [[f32; 2]; 4], [px, py]: [f32; 2]) -> bool {
    if !rect_contains(rect, [px, py]) {
        return false;
    }
    let [x, y, width, height] = rect;
    let [top_left, top_right, bottom_right, bottom_left] = radii;
    let right = x + width;
    let bottom = y + height;
    if px < x + top_left[0] && py < y + top_left[1] {
        return ellipse_contains([x + top_left[0], y + top_left[1]], top_left, [px, py]);
    }
    if px > right - top_right[0] && py < y + top_right[1] {
        return ellipse_contains(
            [right - top_right[0], y + top_right[1]],
            top_right,
            [px, py],
        );
    }
    if px > right - bottom_right[0] && py > bottom - bottom_right[1] {
        return ellipse_contains(
            [right - bottom_right[0], bottom - bottom_right[1]],
            bottom_right,
            [px, py],
        );
    }
    if px < x + bottom_left[0] && py > bottom - bottom_left[1] {
        return ellipse_contains(
            [x + bottom_left[0], bottom - bottom_left[1]],
            bottom_left,
            [px, py],
        );
    }
    true
}

fn ellipse_contains([cx, cy]: [f32; 2], [rx, ry]: [f32; 2], [px, py]: [f32; 2]) -> bool {
    if rx <= 0.0 || ry <= 0.0 {
        return false;
    }
    let dx = (px - cx) / rx;
    let dy = (py - cy) / ry;
    dx * dx + dy * dy <= 1.0
}

/// Cast a ray to the right and count the edges it crosses. Counting them is the
/// even-odd rule; adding up which way each was crossed is the nonzero rule, so
/// both answers come out of the one walk around the outline.
fn polygon_contains(points: &[[f32; 2]], even_odd: bool, [px, py]: [f32; 2]) -> bool {
    if points.len() < 3 {
        return false;
    }
    // A point on an edge is inside, as it is on a rectangle's edge. The
    // crossing rule alone would answer that one by which way the edge happens
    // to run, and a polygon written around the whole box would then lose the
    // edge a rectangular clip keeps.
    if edges(points).any(|(start, end)| on_segment(start, end, [px, py])) {
        return true;
    }
    let mut crossings = 0u32;
    let mut winding = 0i32;
    for ([x0, y0], [x1, y1]) in edges(points) {
        // Each edge is half open in y, so a vertex is counted by exactly one of
        // the two edges that meet there.
        if (y0 <= py) == (y1 <= py) {
            continue;
        }
        if x0 + (py - y0) / (y1 - y0) * (x1 - x0) > px {
            crossings += 1;
            winding += if y1 > y0 { 1 } else { -1 };
        }
    }
    if even_odd {
        crossings % 2 == 1
    } else {
        winding != 0
    }
}

/// The closed outline: every point paired with the one after it, the last with
/// the first.
fn edges(points: &[[f32; 2]]) -> impl Iterator<Item = ([f32; 2], [f32; 2])> + '_ {
    points
        .iter()
        .enumerate()
        .map(|(index, &start)| (start, points[(index + 1) % points.len()]))
}

/// Whether `point` lies on the segment from `start` to `end`.
///
/// Collinearity is asked for exactly rather than within a tolerance: an
/// authored edge that runs along an axis answers it exactly, and a diagonal one
/// is left to the crossing rule instead of to a guess about how close is close
/// enough.
fn on_segment([ax, ay]: [f32; 2], [bx, by]: [f32; 2], [px, py]: [f32; 2]) -> bool {
    (bx - ax) * (py - ay) == (by - ay) * (px - ax)
        && px >= ax.min(bx)
        && px <= ax.max(bx)
        && py >= ay.min(by)
        && py <= ay.max(by)
}

fn polygon_bounds(points: &[[f32; 2]]) -> ClipBounds {
    if points.len() < 3 {
        return ClipBounds::Empty;
    }
    let mut left = f32::INFINITY;
    let mut top = f32::INFINITY;
    let mut right = f32::NEG_INFINITY;
    let mut bottom = f32::NEG_INFINITY;
    for &[x, y] in points {
        left = left.min(x);
        top = top.min(y);
        right = right.max(x);
        bottom = bottom.max(y);
    }
    ClipBounds::of_rect([left, top, right - left, bottom - top])
}

#[cfg(test)]
#[path = "tests/clip/mod.rs"]
mod tests;
