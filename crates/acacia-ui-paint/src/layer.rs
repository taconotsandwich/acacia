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

mod effect;
mod plan;
mod surface;

pub use effect::{UiColorTransform, UiFilterPass, UiLayerComposite, COLOR_IDENTITY};
pub use plan::{
    padded_surface_size, ui_canvas_steps, ui_layer_plan, ui_layer_plans, ui_layer_steps,
    ui_layer_view_end, UiLayerPlan,
};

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

/// Which channel of a mask image says how much of a layer survives.
///
/// This is paint's own vocabulary rather than the style crate's, for the same
/// reason a batch's transform is six floats: paint never reads a computed
/// style. `match-source` is not here, because by the time a mask reaches paint
/// the source is known and the question it asks has been answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UiMaskMode {
    /// The mask's alpha decides.
    #[default]
    Alpha,
    /// The mask's brightness decides, its own alpha still counting.
    Luminance,
}

/// One operation a filtered layer's pixels are put through.
///
/// The amounts are multipliers rather than the percentages an author may have
/// written, and a blur carries the standard deviation itself rather than the
/// distance it reaches: how far a layer's surface has to grow for one is the
/// tree's own question, answered once when the layer is opened.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum UiFilterOp {
    /// Gaussian blur of this standard deviation, in layer pixels.
    Blur(f32),
    /// Scale the colour by this multiplier.
    Brightness(f32),
    /// Push the colour away from mid grey by this multiplier.
    Contrast(f32),
    /// Drain this fraction of the colour.
    Grayscale(f32),
    /// Scale the alpha by this multiplier.
    Opacity(f32),
    /// Scale the distance from luminance by this multiplier.
    Saturate(f32),
}

/// What composites a layer into the one above it.
///
/// A layer exists because something wants to be applied to a subtree once
/// rather than to each box in it. That something is here, and it is the whole
/// reason the subtree was isolated: a layer carrying [`UiLayerEffect::None`]
/// resolves into a surface and is drawn back unchanged, which is exactly what
/// the subtree would have looked like undisturbed.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum UiLayerEffect {
    /// Draw the layer back as it is.
    #[default]
    None,
    /// Scale what the layer drew by a mask image, read over the layer's own
    /// bounds so the mask covers the subtree rather than any one box of it.
    Mask {
        source: crate::instance::UiImageSource,
        mode: UiMaskMode,
    },
    /// Put what the layer drew through these operations, in order, each
    /// reading what the one before it wrote.
    Filter(Vec<UiFilterOp>),
    /// Filter only the parent's paint preceding this layer.
    Backdrop {
        filters: Vec<UiFilterOp>,
        opacity: f32,
    },
}

impl UiLayerEffect {
    /// The image this effect samples, or `None` when it samples none.
    ///
    /// Everything that resolves images for a frame reads this, so a mask is
    /// asked of the asset server and measured on the GPU by the very code that
    /// answers for a background image, and a dynamic source used as a mask
    /// needs nothing of its own.
    pub fn image_source(&self) -> Option<&crate::instance::UiImageSource> {
        match self {
            Self::None | Self::Filter(_) | Self::Backdrop { .. } => None,
            Self::Mask { source, .. } => Some(source),
        }
    }

    /// The operations a filter applies, or nothing when this is no filter.
    pub fn filter_ops(&self) -> &[UiFilterOp] {
        match self {
            Self::None | Self::Mask { .. } => &[],
            Self::Filter(ops) => ops,
            Self::Backdrop { filters, .. } => filters,
        }
    }
}

#[derive(Debug, Clone)]
struct UiLayerNode {
    parent: UiLayerId,
    canvas: Option<crate::UiDrawEntryId>,
    boundary_clip: crate::ClipId,
    batch_start: usize,
    batch_count: usize,
    /// Where the subtree drew, in canvas space, or `None` while it has drawn
    /// nothing. A layer with no content resolves into no surface.
    content: Option<[f32; 4]>,
    reach: f32,
    effect: UiLayerEffect,
}

impl UiLayerNode {
    fn root() -> Self {
        Self {
            parent: UiLayerId::ROOT,
            canvas: None,
            boundary_clip: crate::ClipId::ROOT,
            batch_start: 0,
            batch_count: 0,
            content: None,
            reach: 0.0,
            effect: UiLayerEffect::None,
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
            canvas: self.nodes[parent.index()].canvas,
            boundary_clip: crate::ClipId::ROOT,
            batch_start,
            batch_count: 0,
            content: None,
            reach: reach.max(0.0),
            effect: UiLayerEffect::None,
        });
        id
    }

    /// Say what composites `layer`.
    ///
    /// Kept apart from opening the layer because the two answer to different
    /// things: how far the effect reads is what the surface has to cover, and
    /// is known as soon as the subtree is isolated, while the effect itself is
    /// read off the style that asked for the isolation.
    pub fn set_effect(&mut self, layer: UiLayerId, effect: UiLayerEffect) {
        if let Some(node) = self.nodes.get_mut(layer.index()) {
            node.effect = effect;
        }
    }

    pub fn set_canvas(&mut self, layer: UiLayerId, canvas: crate::UiDrawEntryId) {
        if let Some(node) = self.nodes.get_mut(layer.index()) {
            node.canvas = Some(canvas);
        }
    }

    pub fn canvas(&self, layer: UiLayerId) -> Option<crate::UiDrawEntryId> {
        self.nodes.get(layer.index()).and_then(|node| node.canvas)
    }

    pub fn set_boundary_clip(&mut self, layer: UiLayerId, clip: crate::ClipId) {
        if let Some(node) = self.nodes.get_mut(layer.index()) {
            node.boundary_clip = clip;
        }
    }

    pub fn boundary_clip(&self, layer: UiLayerId) -> crate::ClipId {
        self.nodes
            .get(layer.index())
            .map_or(crate::ClipId::ROOT, |node| node.boundary_clip)
    }

    /// Close `layer` at `batch_end`: everything from where it opened up to
    /// here is what it draws, its own batches and its children's alike.
    ///
    /// What a closed layer hands its parent is its bounds rather than its
    /// content, so the parent grows by what the effect spread and not only by
    /// the boxes underneath it. A blurred subtree inside a masked one is the
    /// case that needs it: the mask reads the blur's result, so a surface
    /// sized to the boxes alone would cut the halo off.
    pub fn close(&mut self, layer: UiLayerId, batch_end: usize) {
        let Some(node) = self.nodes.get_mut(layer.index()) else {
            return;
        };
        node.batch_count = batch_end.saturating_sub(node.batch_start);
        let parent = node.parent;
        if let (Some(bounds), true) = (self.bounds(layer), layer != UiLayerId::ROOT) {
            self.grow(parent, bounds);
        }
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

    /// What composites `layer` into the one above it.
    pub fn effect(&self, layer: UiLayerId) -> &UiLayerEffect {
        self.nodes
            .get(layer.index())
            .map_or(&UiLayerEffect::None, |node| &node.effect)
    }

    /// Every layer that carries an effect, with the effect, in opening order.
    ///
    /// The root is never here: nothing composites it.
    pub fn effects(&self) -> impl Iterator<Item = (UiLayerId, &UiLayerEffect)> + '_ {
        self.nodes
            .iter()
            .enumerate()
            .skip(1)
            .filter(|(_, node)| node.effect != UiLayerEffect::None)
            .map(|(index, node)| (UiLayerId(index as u32), &node.effect))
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
        let reach = f64::from(reach);
        Some(
            [
                f64::from(x) - reach,
                f64::from(y) - reach,
                f64::from(width) + reach * 2.0,
                f64::from(height) + reach * 2.0,
            ]
            .map(|value| value.clamp(f64::from(f32::MIN), f64::from(f32::MAX)) as f32),
        )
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
            .filter(|(range, child)| {
                (range.start < range.end || self.bounds(*child).is_some())
                    && range.start >= span.start
                    && range.end <= span.end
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
