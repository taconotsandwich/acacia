//! `anchor()` in the insets of an out-of-flow box (CSS Anchor Positioning 1
//! § 3.2).
//!
//! An `anchor()` is the inset that puts the box's edge on an edge of another
//! box's border box, so it reads a layout the same pass produces: a pass lays
//! the document out, each `anchor()` measures where that pass put its anchor,
//! and the document is laid out again until no measure changes, the way
//! container queries settle. The anchor is the element `position-anchor` and
//! `anchor-name` already name for popups ([`authored::named_anchors`],
//! [`authored::anchor`]), among the elements laid out strictly before the box.
//! A popup the layer places by `position-area` is shown where the layer puts
//! it, so its own insets measure nothing.
//!
//! The measure is taken where layout left every box, scroll offsets included,
//! and kept until the next layout: a scroll that moves the anchor and lays out
//! nothing leaves the box where it was, as the spec's remembered scroll offset
//! does.

use acacia_ui_layout::{AnchoredSizes, LayoutTree};
use acacia_ui_style::calc::{AnchorSide, AnchorSize};
use acacia_ui_style::{Direction, Display, LengthPercentageAuto, Position, Transform};

use crate::mounted::{MountedDom, MountedUIInstance};
use crate::popup::UIPopupAnchor;
use crate::popup::authored;
use crate::systems::coordinates::{absolute_node_coordinates, positioning_parent};
use crate::systems::geometry::stacking::{establishes_abs_containing_block, establishes_fixed_containing_block};

/// What each anchored box's insets, sizes, and margins measured in one pass.
pub(super) type Measures = Vec<(
    taffy::NodeId,
    taffy::Rect<Option<taffy::LengthPercentageAuto>>,
    AnchoredSizes,
)>;

/// Measure every out-of-flow box's `anchor()` and `anchor-size()` expressions
/// against the layout just produced and hand the measures to layout. Returns
/// whether any changed, so the document needs another pass.
///
/// A measure this frame already took and left again is a document circling:
/// an anchor that moves with the box anchored to it. The last measure stands
/// and the author is told, as for container queries.
pub(super) fn settle(state: &mut MountedUIInstance, history: &mut Vec<Measures>) -> bool {
    let anchored: Vec<(u32, taffy::NodeId)> = state
        .live_nodes()
        .filter_map(|node| {
            let style = node.style();
            let inset = &style.inset;
            let margin = &style.margin;
            let anchored = [
                inset.top,
                inset.right,
                inset.bottom,
                inset.left,
                style.width,
                style.height,
                style.min_width,
                style.min_height,
                style.max_width,
                style.max_height,
                margin.top,
                margin.right,
                margin.bottom,
                margin.left,
            ]
            .into_iter()
            .any(reads_anchor);
            (matches!(style.position, Position::Absolute | Position::Fixed) && anchored)
                .then_some(node.state().taffy_node)
                .flatten()
                .map(|taffy| (node.index(), taffy))
        })
        .collect();
    if anchored.is_empty() {
        return false;
    }
    // A box inside a popup measures from where the popup is shown, which the
    // layer decides from this same layout.
    if !state.popups.is_empty() {
        state.place_open_popups();
    }
    let measures: Measures = {
        let anchoring = Anchoring::new(state);
        anchored
            .iter()
            .filter(|&&(node, _)| state.popups.origin(node).is_none())
            .map(|&(node, taffy)| {
                let (insets, sizes) = anchoring.measure(node, taffy);
                (taffy, insets, sizes)
            })
            .collect()
    };
    if history.last() != Some(&measures) && history.contains(&measures) {
        tracing::warn!(
            target: "acacia_ui::layout",
            boxes = measures.len(),
            passes = history.len(),
            "anchor() insets do not settle: an anchor moves with the box anchored to it"
        );
        return false;
    }
    let mut changed = false;
    for &(taffy, insets, sizes) in &measures {
        changed |= state.layout_tree.set_anchored_insets(taffy, insets);
        changed |= state.layout_tree.set_anchored_sizes(taffy, sizes);
    }
    if changed {
        history.push(measures);
    }
    changed
}

/// Whether `value` holds an `anchor()` or `anchor-size()`.
fn reads_anchor(value: LengthPercentageAuto) -> bool {
    matches!(value, LengthPercentageAuto::Calc(calc) if calc.reads_anchor())
}

/// One inset property.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Inset {
    Top,
    Right,
    Bottom,
    Left,
}

impl Inset {
    /// Whether this inset runs along the horizontal axis.
    fn is_horizontal(self) -> bool {
        matches!(self, Self::Left | Self::Right)
    }

    /// Whether this inset measures from the physical start of its axis
    /// (`left`, `top`) rather than its end.
    fn is_start(self) -> bool {
        matches!(self, Self::Left | Self::Top)
    }

    /// How far along its axis, from the left or top, the edge `side` names
    /// lies on an anchor's box, or `None` for a physical side of the other
    /// axis. `start`, `end` and percentages follow the containing block's
    /// direction, `self-start` and `self-end` the box's own.
    fn fraction(self, side: AnchorSide, block_rtl: bool, self_rtl: bool) -> Option<f32> {
        let horizontal = self.is_horizontal();
        let along = |fraction: f32, rtl: bool| if horizontal && rtl { 1.0 - fraction } else { fraction };
        Some(match side {
            AnchorSide::Left | AnchorSide::Right if !horizontal => return None,
            AnchorSide::Top | AnchorSide::Bottom if horizontal => return None,
            AnchorSide::Left | AnchorSide::Top => 0.0,
            AnchorSide::Right | AnchorSide::Bottom => 1.0,
            AnchorSide::Inside => along_start(self.is_start()),
            AnchorSide::Outside => along_start(!self.is_start()),
            AnchorSide::Start => along(0.0, block_rtl),
            AnchorSide::End => along(1.0, block_rtl),
            AnchorSide::SelfStart => along(0.0, self_rtl),
            AnchorSide::SelfEnd => along(1.0, self_rtl),
            AnchorSide::Center => 0.5,
            AnchorSide::Percent(pct) => along(pct / 100.0, block_rtl),
        })
    }
}

/// The fraction of the start edge, or of the end edge.
fn along_start(start: bool) -> f32 {
    if start { 0.0 } else { 1.0 }
}

/// What an out-of-flow box's insets are measured from.
struct InsetArea {
    /// The containing block's padding box less its scrollbar, or the
    /// viewport for the initial containing block, as x, y, width and height
    /// in the space the box is placed in: the rectangle layout resolves the
    /// box's insets in.
    rect: [f32; 4],
    /// What maps canvas space into that space.
    from_canvas: Transform,
    /// Whether the containing block runs right to left.
    rtl: bool,
}

/// A containing block, as the acceptable-anchor test compares them.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Block {
    /// The box an element generates.
    Element(u32),
    /// The initial containing block, and the viewport a fixed box no element
    /// contains is placed in. The two are one block here: the spec's own
    /// examples anchor a `position: fixed` tooltip to an element of the
    /// document, whose containing blocks end at the initial one.
    Initial,
}

/// The layout one settling pass measures anchors in.
struct Anchoring<'a> {
    state: &'a MountedUIInstance,
    view: MountedDom<'a>,
    /// Each node's place in tree order, by node index.
    order: Vec<usize>,
}

impl<'a> Anchoring<'a> {
    fn new(state: &'a MountedUIInstance) -> Self {
        let view = state.view();
        let mut order = vec![usize::MAX; state.node_count()];
        for (place, node) in crate::systems::controls::form::tree_order(view).enumerate() {
            if let Some(slot) = order.get_mut(node as usize) {
                *slot = place;
            }
        }
        Self { state, view, order }
    }

    fn layout_tree(&self) -> &'a LayoutTree {
        &self.state.layout_tree
    }

    /// What each of `node`'s insets, sizing properties, and margins that reads
    /// an `anchor()` or `anchor-size()` measures.
    fn measure(
        &self,
        node: u32,
        taffy: taffy::NodeId,
    ) -> (taffy::Rect<Option<taffy::LengthPercentageAuto>>, AnchoredSizes) {
        let style = self.view.style(node);
        let area = self.inset_area(node, taffy);
        let side = |inset: Inset, value: LengthPercentageAuto| {
            let LengthPercentageAuto::Calc(calc) = value else {
                return None;
            };
            if !calc.reads_anchor() {
                return None;
            }
            let area = area.as_ref()?;
            let horizontal = inset.is_horizontal();
            let basis = if horizontal { area.rect[2] } else { area.rect[3] };
            let length = calc.evaluate_anchored_with(
                basis,
                &mut |name, side| self.anchor_inset(node, area, inset, name, side),
                &mut |name, dim| self.anchor_size(node, area, horizontal, name, dim),
            );
            Some(length.map_or_else(taffy::LengthPercentageAuto::auto, taffy::LengthPercentageAuto::length))
        };
        let measure_size = |value: LengthPercentageAuto, horizontal: bool, basis: f32| {
            let LengthPercentageAuto::Calc(calc) = value else {
                return None;
            };
            if !calc.reads_anchor() {
                return None;
            }
            let area = area.as_ref()?;
            let length = calc.evaluate_anchored_with(
                basis,
                &mut |_, _| None,
                &mut |name, dim| self.anchor_size(node, area, horizontal, name, dim),
            );
            Some(length.map_or_else(taffy::LengthPercentageAuto::auto, taffy::LengthPercentageAuto::length))
        };
        let measure_dim = |value: LengthPercentageAuto, horizontal: bool| {
            let LengthPercentageAuto::Calc(calc) = value else {
                return None;
            };
            if !calc.reads_anchor() {
                return None;
            }
            let area = area.as_ref()?;
            let basis = if horizontal { area.rect[2] } else { area.rect[3] };
            let length = calc.evaluate_anchored_with(
                basis,
                &mut |_, _| None,
                &mut |name, dim| self.anchor_size(node, area, horizontal, name, dim),
            );
            Some(length.map_or_else(taffy::Dimension::auto, taffy::Dimension::length))
        };
        let width_basis = area.as_ref().map_or(0.0, |a| a.rect[2]);
        let height_basis = area.as_ref().map_or(0.0, |a| a.rect[3]);
        let insets = taffy::Rect {
            left: side(Inset::Left, style.inset.left),
            right: side(Inset::Right, style.inset.right),
            top: side(Inset::Top, style.inset.top),
            bottom: side(Inset::Bottom, style.inset.bottom),
        };
        let sizes = AnchoredSizes {
            width: measure_dim(style.width, true),
            height: measure_dim(style.height, false),
            min_width: measure_size(style.min_width, true, width_basis),
            min_height: measure_size(style.min_height, false, height_basis),
            max_width: measure_size(style.max_width, true, width_basis),
            max_height: measure_size(style.max_height, false, height_basis),
            margin: taffy::Rect {
                left: measure_size(style.margin.left, true, width_basis),
                right: measure_size(style.margin.right, true, width_basis),
                top: measure_size(style.margin.top, false, width_basis),
                bottom: measure_size(style.margin.bottom, false, width_basis),
            },
        };
        (insets, sizes)
    }

    fn anchor_size(
        &self,
        node: u32,
        area: &InsetArea,
        horizontal: bool,
        name: Option<&str>,
        dim: Option<AnchorSize>,
    ) -> Option<f32> {
        let anchor = self.target(node, name)?;
        let coordinates = absolute_node_coordinates(self.view, self.layout_tree(), &self.state.inline_layout, anchor)?;
        let [_, _, width, height] = area.from_canvas.map_rect(coordinates.canvas_border_box());
        Some(match dim {
            Some(AnchorSize::Width | AnchorSize::Inline | AnchorSize::SelfInline) => width,
            Some(AnchorSize::Height | AnchorSize::Block | AnchorSize::SelfBlock) => height,
            None if horizontal => width,
            None => height,
        })
    }

    /// The inset that puts `node`'s `inset` edge on `side` of the anchor
    /// `name` asks for, or `None` where the `anchor()` has nothing to measure.
    fn anchor_inset(
        &self,
        node: u32,
        area: &InsetArea,
        inset: Inset,
        name: Option<&str>,
        side: AnchorSide,
    ) -> Option<f32> {
        let self_rtl = self.view.style(node).direction == Direction::Rtl;
        let fraction = inset.fraction(side, area.rtl, self_rtl)?;
        let anchor = self.target(node, name)?;
        let coordinates = absolute_node_coordinates(self.view, self.layout_tree(), &self.state.inline_layout, anchor)?;
        let [x, y, width, height] = area.from_canvas.map_rect(coordinates.canvas_border_box());
        let [left, top, area_width, area_height] = area.rect;
        Some(match inset {
            Inset::Left => x + fraction * width - left,
            Inset::Right => left + area_width - (x + fraction * width),
            Inset::Top => y + fraction * height - top,
            Inset::Bottom => top + area_height - (y + fraction * height),
        })
    }

    /// The rectangle `node`'s insets are resolved in, as layout resolves them.
    fn inset_area(&self, node: u32, taffy: taffy::NodeId) -> Option<InsetArea> {
        let tree = self.layout_tree();
        let block = tree.containing_block(taffy)?;
        let block_node = tree.node_data(block).dom_index;
        let block_coordinates = absolute_node_coordinates(self.view, tree, &self.state.inline_layout, block_node)?;
        let from_canvas = block_coordinates.transform.inverse()?;
        let fixed = self.view.style(node).position == Position::Fixed;
        let origin = if fixed {
            [block_coordinates.border_box.x, block_coordinates.border_box.y]
        } else {
            block_coordinates.child_origin
        };
        let (border, _, scrollbar) = tree.final_edges(block);
        let rtl = self.view.style(block_node).direction == Direction::Rtl;
        let rect = if Some(block) == tree.root() && !self.root_contains(node) {
            // The initial containing block: the viewport, at the canvas
            // origin, less the root's scrollbars.
            let root = tree.layout(block);
            let [width, height] = tree
                .viewport_size()
                .unwrap_or([block_coordinates.border_box.width, block_coordinates.border_box.height]);
            [
                origin[0] - root.x,
                origin[1] - root.y,
                (width - scrollbar.width).max(0.0),
                (height - scrollbar.height).max(0.0),
            ]
        } else {
            let gutter = if rtl { scrollbar.width } else { 0.0 };
            [
                origin[0] + border.left + gutter,
                origin[1] + border.top,
                block_coordinates.border_box.width - border.left - border.right - scrollbar.width,
                block_coordinates.border_box.height - border.top - border.bottom - scrollbar.height,
            ]
        };
        Some(InsetArea { rect, from_canvas, rtl })
    }

    /// Whether the root element is the containing block of `node` rather
    /// than the initial containing block. A top-layer box never is.
    fn root_contains(&self, node: u32) -> bool {
        if self.view.is_open_popup(node) {
            return false;
        }
        let root = self.view.style(self.view.root());
        match self.view.style(node).position {
            Position::Fixed => establishes_fixed_containing_block(root),
            _ => establishes_abs_containing_block(root),
        }
    }

    /// The element `node`'s `anchor()` measures for `name`, or for `node`'s
    /// default anchor without one (CSS Anchor Positioning 1 § 2.3): among the
    /// acceptable elements declaring that name, the last in tree order.
    fn target(&self, node: u32, name: Option<&str>) -> Option<u32> {
        let accept = |anchor: u32| self.has_box(anchor) && self.laid_out_before(anchor, node);
        let name = match name {
            Some(name) => name,
            None => match &self.view.style(node).position_anchor {
                acacia_ui_style::PositionAnchor::None => return None,
                acacia_ui_style::PositionAnchor::Name(name) => name.as_str(),
                acacia_ui_style::PositionAnchor::Auto => {
                    return match authored::anchor(self.state, node)? {
                        UIPopupAnchor::Element(anchor) => accept(anchor).then_some(anchor),
                        UIPopupAnchor::Point(_) => None,
                    };
                }
            },
        };
        authored::pick_named_anchor(self.state, node, name, &accept)
    }

    /// Whether `node` and every element above it generate a box.
    fn has_box(&self, node: u32) -> bool {
        let mut current = Some(node);
        while let Some(element) = current {
            if self.view.style(element).display == Display::None {
                return false;
            }
            current = self.view.parent(element);
        }
        true
    }

    /// Whether `anchor` is laid out strictly before `node` (CSS Anchor
    /// Positioning 1 § 2.3): either the two "have the same original
    /// containing block" and `anchor` comes first there, or "the element
    /// generating possible anchor's containing block (if one exists) is an
    /// acceptable anchor element" for `node`. So the walk climbs the
    /// containing blocks of `anchor` alone: a box an out-of-flow box
    /// contains, such as an absolute arrow in a popover, anchors only to what
    /// that box holds, never to the element the popover is anchored to.
    fn laid_out_before(&self, anchor: u32, node: u32) -> bool {
        let Some(block) = self.containing(node) else {
            return false;
        };
        let mut element = anchor;
        loop {
            let Some(element_block) = self.containing(element) else {
                return false;
            };
            if element_block == block {
                return self.precedes_in_layer(element, node);
            }
            let Block::Element(generator) = element_block else {
                return false;
            };
            element = generator;
        }
    }

    /// Whether `element`, which shares `node`'s containing block, comes
    /// before it there (CSS Anchor Positioning 1 § 2.3): "in a lower top
    /// layer", or in the same one and "either not absolutely positioned or
    /// occurs earlier in the flat tree order".
    fn precedes_in_layer(&self, element: u32, node: u32) -> bool {
        let (layer, node_layer) = (self.top_layer(element), self.top_layer(node));
        layer < node_layer
            || (layer == node_layer && (!self.is_out_of_flow(element) || self.place(element) < self.place(node)))
    }

    /// The containing block of `node`'s box: for an out-of-flow box the one
    /// layout gave it, for the root the initial containing block, for any
    /// other box its parent's. `None` for a box layout has not placed.
    fn containing(&self, node: u32) -> Option<Block> {
        if self.is_out_of_flow(node) {
            let tree = self.layout_tree();
            let taffy = self.view.live_node(node)?.state().taffy_node?;
            let block = tree.containing_block(taffy)?;
            if Some(block) == tree.root() && !self.root_contains(node) {
                return Some(Block::Initial);
            }
            return Some(Block::Element(tree.node_data(block).dom_index));
        }
        Some(positioning_parent(self.view, self.layout_tree(), node).map_or(Block::Initial, Block::Element))
    }

    fn is_out_of_flow(&self, node: u32) -> bool {
        matches!(self.view.style(node).position, Position::Absolute | Position::Fixed)
    }

    /// Which top layer `node` is drawn in: zero for the document, else one
    /// more than the place of its top layer root, the open popup it sits in,
    /// among the popups in the order they opened, so a higher number is "in a
    /// higher top layer" (CSS Position 4 § 3).
    fn top_layer(&self, node: u32) -> usize {
        self.state.innermost_popup(node).map_or(0, |popup| {
            self.state
                .popups
                .iter()
                .position(|open| open.node == popup)
                .map_or(0, |place| place + 1)
        })
    }

    /// `node`'s place in tree order.
    fn place(&self, node: u32) -> usize {
        self.order.get(node as usize).copied().unwrap_or(usize::MAX)
    }
}
