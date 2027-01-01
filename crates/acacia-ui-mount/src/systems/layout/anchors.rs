//! `anchor()` in the insets of an out-of-flow box (CSS Anchor Positioning 1 § 3.2).

use std::collections::HashMap;

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_text::Direction;
use acacia_ui_layout::{AnchoredSizes, LayoutTree};
use acacia_ui_style::calc::{AnchorSide, AnchorSize};
use acacia_ui_style::{Display, LengthPercentageAuto, Position, Transform};

use crate::ecs_dom::{UITreeView, UIWorldViews};
use crate::mounted::MountedUIInstance;
use crate::popup::{UIPopupAnchor, authored};
use crate::systems::coordinates::{absolute_node_coordinates, positioning_parent};
use crate::systems::geometry::stacking::{establishes_abs_containing_block, establishes_fixed_containing_block};

pub(super) type Measures = Vec<(
    taffy::NodeId,
    taffy::Rect<Option<taffy::LengthPercentageAuto>>,
    AnchoredSizes,
)>;

pub(super) fn settle(world: &mut World, state: &mut MountedUIInstance, history: &mut Vec<Measures>) -> bool {
    let anchored: Vec<(Entity, taffy::NodeId)> = {
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        view.pre_order()
            .filter_map(|node| {
                let style = view.try_style(node)?;
                let inset = &style.inset;
                let margin = &style.margin;
                let reads = [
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
                (matches!(style.position, Position::Absolute | Position::Fixed) && reads)
                    .then(|| view.taffy_node(node))
                    .flatten()
                    .map(|taffy| (node, taffy))
            })
            .collect()
    };
    if anchored.is_empty() {
        return false;
    }
    if !state.popups.is_empty() {
        state.place_open_popups(world);
    }
    let measures: Measures = {
        let views = UIWorldViews::new(world);
        let anchoring = Anchoring::new(world, state, views.tree(state));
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

fn reads_anchor(value: LengthPercentageAuto) -> bool {
    matches!(value, LengthPercentageAuto::Calc(calc) if calc.reads_anchor())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Inset {
    Top,
    Right,
    Bottom,
    Left,
}

impl Inset {
    fn is_horizontal(self) -> bool {
        matches!(self, Self::Left | Self::Right)
    }

    fn is_start(self) -> bool {
        matches!(self, Self::Left | Self::Top)
    }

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

fn along_start(start: bool) -> f32 {
    if start { 0.0 } else { 1.0 }
}

struct InsetArea {
    rect: [f32; 4],
    from_canvas: Transform,
    rtl: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Block {
    Element(Entity),
    Initial,
}

struct Anchoring<'a, 'w> {
    world: &'w World,
    state: &'a MountedUIInstance,
    view: UITreeView<'a, 'w>,
    order: HashMap<Entity, usize>,
}

impl<'a, 'w> Anchoring<'a, 'w> {
    fn new(world: &'w World, state: &'a MountedUIInstance, view: UITreeView<'a, 'w>) -> Self {
        let mut order = HashMap::new();
        for (place, node) in crate::systems::controls::form::tree_order(view).enumerate() {
            order.insert(node, place);
        }
        Self {
            world,
            state,
            view,
            order,
        }
    }

    fn layout_tree(&self) -> &'a LayoutTree {
        &self.state.layout_tree
    }

    fn measure(
        &self,
        node: Entity,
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
            let length = calc.evaluate_anchored_with(basis, &mut |_, _| None, &mut |name, dim| {
                self.anchor_size(node, area, horizontal, name, dim)
            });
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
            let length = calc.evaluate_anchored_with(basis, &mut |_, _| None, &mut |name, dim| {
                self.anchor_size(node, area, horizontal, name, dim)
            });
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
        node: Entity,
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

    fn anchor_inset(
        &self,
        node: Entity,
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

    fn inset_area(&self, node: Entity, taffy: taffy::NodeId) -> Option<InsetArea> {
        let tree = self.layout_tree();
        let block = tree.containing_block(taffy)?;
        let block_node = tree.node_data(block).entity;
        let block_coordinates = absolute_node_coordinates(self.view, tree, &self.state.inline_layout, block_node)?;
        let from_canvas = block_coordinates.transform.inverse()?;
        let fixed = self.view.style(node).position == Position::Fixed;
        let origin = if fixed {
            [block_coordinates.border_box.x(), block_coordinates.border_box.y()]
        } else {
            block_coordinates.child_origin
        };
        let (border, _, scrollbar) = tree.final_edges(block);
        let rtl = self.view.style(block_node).direction == Direction::Rtl;
        let rect = if Some(block) == tree.root() && !self.root_contains(node) {
            let root = tree.layout(block);
            let [width, height] = tree.viewport_size().unwrap_or([
                block_coordinates.border_box.width(),
                block_coordinates.border_box.height(),
            ]);
            [
                origin[0] - root.x(),
                origin[1] - root.y(),
                (width - scrollbar.width).max(0.0),
                (height - scrollbar.height).max(0.0),
            ]
        } else {
            let gutter = if rtl { scrollbar.width } else { 0.0 };
            [
                origin[0] + border.left + gutter,
                origin[1] + border.top,
                block_coordinates.border_box.width() - border.left - border.right - scrollbar.width,
                block_coordinates.border_box.height() - border.top - border.bottom - scrollbar.height,
            ]
        };
        Some(InsetArea { rect, from_canvas, rtl })
    }

    fn root_contains(&self, node: Entity) -> bool {
        if self.view.is_open_popup(node) {
            return false;
        }
        let root = self.view.style(self.view.root());
        match self.view.style(node).position {
            Position::Fixed => establishes_fixed_containing_block(root),
            _ => establishes_abs_containing_block(root),
        }
    }

    fn target(&self, node: Entity, name: Option<&str>) -> Option<Entity> {
        let accept = |anchor: Entity| self.has_box(anchor) && self.laid_out_before(anchor, node);
        let name = match name {
            Some(name) => name,
            None => match &self.view.style(node).position_anchor {
                acacia_ui_style::PositionAnchor::None => return None,
                acacia_ui_style::PositionAnchor::Name(name) => name.as_str(),
                acacia_ui_style::PositionAnchor::Auto => {
                    return match authored::anchor(self.world, self.state, node)? {
                        UIPopupAnchor::Element(anchor) => accept(anchor).then_some(anchor),
                        UIPopupAnchor::Point(_) => None,
                    };
                }
            },
        };
        authored::pick_named_anchor(self.view, self.state, node, name, &accept)
    }

    fn has_box(&self, node: Entity) -> bool {
        let mut current = Some(node);
        while let Some(element) = current {
            if self.view.style(element).display == Display::None {
                return false;
            }
            current = self.view.parent(element);
        }
        true
    }

    fn laid_out_before(&self, anchor: Entity, node: Entity) -> bool {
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

    fn precedes_in_layer(&self, element: Entity, node: Entity) -> bool {
        let (layer, node_layer) = (self.top_layer(element), self.top_layer(node));
        layer < node_layer
            || (layer == node_layer && (!self.is_out_of_flow(element) || self.place(element) < self.place(node)))
    }

    fn containing(&self, node: Entity) -> Option<Block> {
        if self.is_out_of_flow(node) {
            let tree = self.layout_tree();
            let taffy = self.view.taffy_node(node)?;
            let block = tree.containing_block(taffy)?;
            if Some(block) == tree.root() && !self.root_contains(node) {
                return Some(Block::Initial);
            }
            return Some(Block::Element(tree.node_data(block).entity));
        }
        Some(positioning_parent(self.view, self.layout_tree(), node).map_or(Block::Initial, Block::Element))
    }

    fn is_out_of_flow(&self, node: Entity) -> bool {
        matches!(self.view.style(node).position, Position::Absolute | Position::Fixed)
    }

    fn top_layer(&self, node: Entity) -> usize {
        self.state.innermost_popup(self.world, node).map_or(0, |popup| {
            self.state
                .popups
                .iter()
                .position(|open| open.node == popup)
                .map_or(0, |place| place + 1)
        })
    }

    fn place(&self, node: Entity) -> usize {
        self.order.get(&node).copied().unwrap_or(usize::MAX)
    }
}
