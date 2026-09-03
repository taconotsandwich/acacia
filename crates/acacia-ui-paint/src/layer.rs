//! The layer graph: which subtrees of a frame are drawn into a surface of
//! their own before they reach the target, and where each one goes back.
//!
//! A layer is a range of batches plus the surface it resolves into -- the same
//! shape a canvas already has, which is a batch range plus the view it is drawn
//! through. Nothing about a batch changes on the way into one: it still names a
//! node of the frame's one [`crate::ClipTree`], it still names the view slot
//! its transform was interned at, and an image it samples is still named by the
//! identity its owner gave it. That is what carries clips, transforms and a
//! dynamic source's pixels across a layer boundary without a second
//! representation of any of them.
//!
//! What isolation buys is a place to apply something to a subtree once instead
//! of to each box in it. The effects that want that -- a mask, a filter -- say
//! only how far outside the subtree's own boxes they read; the surface is sized
//! from that here, so an effect never sizes a surface itself.

use std::ops::Range;

mod surface;

pub use surface::{padded_surface_size, UiLayerSurfaceId, UiLayerSurfaces};

/// Names one node of a frame's layer graph.
///
/// [`UiLayerId::ROOT`] is the frame itself. What it holds is drawn straight to
/// the target and never into a surface of its own, so it is the one layer that
/// has no bounds and is never resolved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct UiLayerId(u32);

impl UiLayerId {
    pub const ROOT: Self = Self(0);

    pub fn index(self) -> usize {
        self.0 as usize
    }
}

impl Default for UiLayerId {
    fn default() -> Self {
        Self::ROOT
    }
}

/// One step of drawing a layer's batch range in order.
///
/// This is the whole of subtree replay: a compositor walks these, draws the
/// batch ranges it is given and composites each child's resolved surface where
/// that child's batches sat. Because a child's span is exactly where its
/// batches were emitted, an isolated subtree lands back in the order it was
/// painted in rather than on top of everything.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UiLayerStep {
    /// Draw this range of the layer's own batches.
    Batches(Range<usize>),
    /// Composite the surface this child layer resolved into.
    Composite(UiLayerId),
}

#[derive(Debug, Clone)]
struct UiLayerNode {
    parent: UiLayerId,
    batch_start: usize,
    batch_count: usize,
    /// Where the subtree drew, in canvas space, or `None` while it has drawn
    /// nothing. A layer with no content resolves into no surface.
    content: Option<[f32; 4]>,
    reach: f32,
}

impl UiLayerNode {
    fn root() -> Self {
        Self {
            parent: UiLayerId::ROOT,
            batch_start: 0,
            batch_count: 0,
            content: None,
            reach: 0.0,
        }
    }
}

/// Every layer a frame isolated, nested once here rather than carried per
/// batch.
#[derive(Debug, Clone)]
pub struct UiLayerTree {
    nodes: Vec<UiLayerNode>,
}

impl UiLayerTree {
    pub fn new() -> Self {
        Self {
            nodes: vec![UiLayerNode::root()],
        }
    }

    /// Drop every layer, leaving the root a frame starts from.
    pub fn clear(&mut self) {
        self.nodes.clear();
        self.nodes.push(UiLayerNode::root());
    }

    /// How many layers the frame has, the root included.
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    /// Whether the frame isolated nothing: the root on its own.
    pub fn is_empty(&self) -> bool {
        self.nodes.len() <= 1
    }

    /// Open a layer under `parent`, isolating everything drawn from
    /// `batch_start` until it is closed.
    ///
    /// `reach` is how far outside the subtree's own boxes whatever composites
    /// the layer reads: a blur radius, and zero for an effect that reads only
    /// what it is handed.
    ///
    /// A layer is always opened under a parent that already exists, so a
    /// layer's id is always above its parent's. Everything below relies on
    /// that: it is what makes counting down from the last layer a walk that
    /// reaches every child before the layer that composites it.
    pub fn open(&mut self, parent: UiLayerId, batch_start: usize, reach: f32) -> UiLayerId {
        let parent = if parent.index() < self.nodes.len() {
            parent
        } else {
            UiLayerId::ROOT
        };
        let id = UiLayerId(self.nodes.len() as u32);
        self.nodes.push(UiLayerNode {
            parent,
            batch_start,
            batch_count: 0,
            content: None,
            reach: reach.max(0.0),
        });
        id
    }

    /// Close `layer` at `batch_end`: everything from where it opened up to
    /// here is what it draws, its own batches and its children's alike.
    pub fn close(&mut self, layer: UiLayerId, batch_end: usize) {
        let Some(node) = self.nodes.get_mut(layer.index()) else {
            return;
        };
        node.batch_count = batch_end.saturating_sub(node.batch_start);
    }

    /// Grow `layer` to hold `rect`, a box its subtree drew in canvas space.
    pub fn grow(&mut self, layer: UiLayerId, rect: [f32; 4]) {
        let Some(node) = self.nodes.get_mut(layer.index()) else {
            return;
        };
        let rect = normalized(rect);
        node.content = Some(match node.content {
            Some(current) => union(current, rect),
            None => rect,
        });
    }

    /// The layer `layer` composites into, or `None` for the root.
    pub fn parent(&self, layer: UiLayerId) -> Option<UiLayerId> {
        if layer == UiLayerId::ROOT {
            return None;
        }
        self.nodes.get(layer.index()).map(|node| node.parent)
    }

    /// How far outside its content whatever composites `layer` reads.
    pub fn reach(&self, layer: UiLayerId) -> f32 {
        self.nodes.get(layer.index()).map_or(0.0, |node| node.reach)
    }

    /// Where `layer`'s subtree drew, in canvas space, before inflation.
    pub fn content(&self, layer: UiLayerId) -> Option<[f32; 4]> {
        self.nodes.get(layer.index()).and_then(|node| node.content)
    }

    /// [`Self::content`] grown by [`Self::reach`] on every side: what the
    /// layer's surface has to cover for whatever composites it to read
    /// everything it reaches for.
    pub fn bounds(&self, layer: UiLayerId) -> Option<[f32; 4]> {
        let node = self.nodes.get(layer.index())?;
        let [x, y, width, height] = node.content?;
        let reach = node.reach;
        Some([
            x - reach,
            y - reach,
            width + reach * 2.0,
            height + reach * 2.0,
        ])
    }

    /// The surface `layer` resolves into, in whole pixels.
    ///
    /// Bounds are rounded out rather than to nearest, because a surface that
    /// fell half a pixel short of what the layer drew would cut it.
    pub fn surface_size(&self, layer: UiLayerId) -> Option<(u32, u32)> {
        let [_, _, width, height] = self.bounds(layer)?;
        Some((whole_pixels(width), whole_pixels(height)))
    }

    /// Every batch drawn inside `layer`, its children's included.
    pub fn batches(&self, layer: UiLayerId) -> Range<usize> {
        match self.nodes.get(layer.index()) {
            Some(node) => node.batch_start..node.batch_start + node.batch_count,
            None => 0..0,
        }
    }

    /// The layers `layer` composites, in the order they were opened.
    pub fn children(&self, layer: UiLayerId) -> impl Iterator<Item = UiLayerId> + '_ {
        self.nodes
            .iter()
            .enumerate()
            .skip(1)
            .filter(move |(_, node)| node.parent == layer)
            .map(|(index, _)| UiLayerId(index as u32))
    }

    /// How deep `layer` sits below the root.
    pub fn depth(&self, layer: UiLayerId) -> usize {
        let mut depth = 0;
        let mut current = layer;
        while let Some(parent) = self.parent(current) {
            depth += 1;
            current = parent;
        }
        depth
    }

    /// Every layer that resolves into a surface, deepest first.
    ///
    /// A layer's id is always above its parent's, so counting down reaches
    /// every child before the layer that composites it. The root is not here:
    /// it has no surface.
    pub fn resolve_order(&self) -> impl Iterator<Item = UiLayerId> + '_ {
        (1..self.nodes.len())
            .rev()
            .map(|index| UiLayerId(index as u32))
    }

    /// How to draw what `layer` holds: its own batches in order, with each
    /// child composited where that child's batches sit.
    ///
    /// The root holds no span of its own -- a canvas names the batches it
    /// draws -- so use [`Self::canvas_steps`] for those.
    pub fn steps(&self, layer: UiLayerId) -> Vec<UiLayerStep> {
        self.steps_in(layer, self.batches(layer))
    }

    /// The same, for one canvas's batches.
    pub fn canvas_steps(&self, span: Range<usize>) -> Vec<UiLayerStep> {
        self.steps_in(UiLayerId::ROOT, span)
    }

    fn steps_in(&self, parent: UiLayerId, span: Range<usize>) -> Vec<UiLayerStep> {
        let mut children: Vec<(Range<usize>, UiLayerId)> = self
            .children(parent)
            .map(|child| (self.batches(child), child))
            .filter(|(range, _)| {
                range.start < range.end && range.start >= span.start && range.end <= span.end
            })
            .collect();
        children.sort_by_key(|(range, _)| range.start);

        let mut steps = Vec::with_capacity(children.len() * 2 + 1);
        let mut cursor = span.start;
        for (range, child) in children {
            if range.start > cursor {
                steps.push(UiLayerStep::Batches(cursor..range.start));
            }
            steps.push(UiLayerStep::Composite(child));
            cursor = cursor.max(range.end);
        }
        if cursor < span.end {
            steps.push(UiLayerStep::Batches(cursor..span.end));
        }
        steps
    }
}

impl Default for UiLayerTree {
    fn default() -> Self {
        Self::new()
    }
}

/// A rectangle stated with a negative extent, turned into the one it covers.
fn normalized([x, y, width, height]: [f32; 4]) -> [f32; 4] {
    [
        if width < 0.0 { x + width } else { x },
        if height < 0.0 { y + height } else { y },
        width.abs(),
        height.abs(),
    ]
}

fn union(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    let left = a[0].min(b[0]);
    let top = a[1].min(b[1]);
    let right = (a[0] + a[2]).max(b[0] + b[2]);
    let bottom = (a[1] + a[3]).max(b[1] + b[3]);
    [left, top, right - left, bottom - top]
}

fn whole_pixels(extent: f32) -> u32 {
    if !extent.is_finite() || extent <= 0.0 {
        return 0;
    }
    extent.ceil() as u32
}

#[cfg(test)]
#[path = "tests/layer/mod.rs"]
mod tests;
