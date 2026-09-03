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
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ClipShape {
    /// Nothing is cut away. Only the root carries this.
    Everything,
    /// An axis-aligned rectangle `[x, y, width, height]`. This is the shape a
    /// scissor rectangle expresses exactly, which is what keeps it on the
    /// hardware fast path.
    Rect([f32; 4]),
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
#[derive(Debug, Clone, Copy, PartialEq)]
struct ClipNode {
    parent: ClipId,
    shape: ClipShape,
    bounds: ClipBounds,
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
        self.push(parent, ClipShape::Rect(rect))
    }

    fn push(&mut self, parent: ClipId, shape: ClipShape) -> ClipId {
        if let Some(index) = self
            .nodes
            .iter()
            .position(|node| node.parent == parent && node.shape == shape)
        {
            return ClipId(index as u32);
        }
        let bounds = self.bounds_of(parent).intersect(shape.bounds());
        self.nodes.push(ClipNode {
            parent,
            shape,
            bounds,
        });
        ClipId(self.nodes.len() as u32 - 1)
    }

    /// The clip `id` nests inside. The root is its own parent.
    pub fn parent(&self, id: ClipId) -> ClipId {
        self.node(id).parent
    }

    /// What `id` itself cuts to, ignoring everything it nests inside.
    pub fn shape(&self, id: ClipId) -> ClipShape {
        self.node(id).shape
    }

    /// The rectangle `id` and its ancestors together let through, or `None`
    /// when they cut nothing away.
    ///
    /// A clip that lets nothing through reports an empty rectangle rather than
    /// `None`, so a caller that draws what it is given draws nothing.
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
    /// screen shows.
    pub fn contains(&self, id: ClipId, point: [f32; 2]) -> bool {
        match self.bounds_of(id) {
            ClipBounds::Unbounded => true,
            ClipBounds::Rect(rect) => {
                point[0] >= rect[0]
                    && point[0] <= rect[0] + rect[2]
                    && point[1] >= rect[1]
                    && point[1] <= rect[1] + rect[3]
            }
            ClipBounds::Empty => false,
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
    fn bounds(self) -> ClipBounds {
        match self {
            Self::Everything => ClipBounds::Unbounded,
            Self::Rect(rect) => {
                if rect[2] > 0.0 && rect[3] > 0.0 {
                    ClipBounds::Rect(rect)
                } else {
                    ClipBounds::Empty
                }
            }
        }
    }
}

impl ClipBounds {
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
}

#[cfg(test)]
#[path = "tests/clip/mod.rs"]
mod tests;
