//! The one place a scroll offset comes from.
//!
//! A box that scrolls holds a viewport, a content extent and an offset within
//! the two. Nothing derives those three anywhere else: a wheel, a pan, a
//! scrollbar and a scroll into view all state a movement and read the answer
//! back from here, so a control has no scroll policy of its own to disagree
//! with.
//!
//! The viewport is the rectangle the box confines its descendants to, which is
//! its border box -- the same rectangle overflow clips to, so what can be
//! scrolled to is exactly what can be seen. The content extent is how far the
//! descendants reach inside it, measured in the unscrolled coordinate space
//! layout put them in, and gathered through every descendant that does not cut
//! its own overflow off. The offset never leaves `0..=content - viewport`.
//!
//! A movement is stated as the logical pixels the content travels: a wheel
//! arrives in them already, and a pan reports the pixels the contact dragged
//! the content. Either way the offset moves against the travel. A pan is routed
//! to the nearest box holding the pointer that scrolls the axis and still has
//! room along it, and [`wheel`] decides which box a wheel moves and how.
//! `overscroll-behavior` decides whether a box the movement has exhausted lets
//! it carry on to the box above.

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_controls::StepOp;
use acacia_ui_layout::{DirtyFlags, LayoutTree};
use acacia_ui_style::{Overflow, OverflowAxes, Overscroll};

use crate::canvas_state::InlineLayoutState;
use crate::components::{UIComputedStyle, UILayoutState};
use crate::ecs_dom::{UITreeView, UIWorldViews, collect_pre_order};
use crate::mounted::MountedUIInstance;

pub mod anchor;
pub mod bar;
pub(crate) mod into_view;
pub(crate) mod snap;
pub mod wheel;

pub use bar::ScrollbarGrab;
pub(crate) use into_view::into_view;

/// One line of content: how much of what was on screen a page keeps.
pub const LINE: f32 = 20.0;

/// The two axes, in the order every `[f32; 2]` here is written in.
pub(crate) const AXES: [usize; 2] = [0, 1];

/// Everything an answer about scrolling is read out of: the tree, where layout
/// put it, and what the mounted nodes hold.
///
/// The three are borrowed together because the paint pass has them apart --
/// the geometry cache it writes is borrowed out of the same instance -- and a
/// scrollbar has to be derived from exactly what a wheel is routed against. A
/// second derivation is what this refuses to allow.
#[derive(Clone, Copy)]
pub struct ScrollView<'a, 'w> {
    pub dom: UITreeView<'a, 'w>,
    pub layout_tree: &'a LayoutTree,
    pub inline_layout: &'a InlineLayoutState,
}

impl MountedUIInstance {
    /// This instance, in the shape every answer about scrolling is read from.
    pub fn scroll_view<'a, 'w>(&'a self, views: &'a UIWorldViews<'w>) -> ScrollView<'a, 'w> {
        ScrollView {
            dom: views.tree(self),
            layout_tree: &self.layout_tree,
            inline_layout: &self.inline_layout,
        }
    }
}

pub(crate) fn invalidate_extents(world: &mut World, state: &MountedUIInstance) {
    let nodes = collect_pre_order(world, state.root());
    let mut layouts = world.component_view_mut::<UILayoutState>();
    for node in nodes {
        if let Some(mut layout) = layouts.get_mut(node) {
            layout.scroll_extent.take();
        }
    }
}

pub(super) fn is_html_root(world: &World, state: &MountedUIInstance) -> bool {
    let views = UIWorldViews::new(world);
    views.tree(state).tag(state.root()) == "html"
}

pub(super) fn html_body_child(world: &World, state: &MountedUIInstance, root: Entity) -> Option<Entity> {
    let views = UIWorldViews::new(world);
    let view = views.tree(state);
    view.element_children(root).find(|&child| view.tag(child) == "body")
}

fn viewport_overflow_axis(value: Overflow) -> Overflow {
    match value {
        Overflow::Clip => Overflow::Hidden,
        other => other,
    }
}

/// Raw `overflow` candidate propagated to the viewport alongside the `<body>`
/// node whose effective overflow must be reset or restored, when the document
/// has an `<html>` root.
pub(crate) fn viewport_raw_overflow(
    world: &World,
    state: &MountedUIInstance,
) -> Option<(OverflowAxes, Option<(Entity, OverflowAxes)>)> {
    if !is_html_root(world, state) {
        return None;
    }
    let root = state.root();
    let views = UIWorldViews::new(world);
    let view = views.tree(state);
    let html_raw = view.style_component(root)?.cascaded_overflow;
    let body = html_body_child(world, state, root);
    if html_raw.x == Overflow::Visible && html_raw.y == Overflow::Visible {
        if let Some(body_idx) = body {
            let body_raw = view.style_component(body_idx)?.cascaded_overflow;
            Some((
                body_raw,
                Some((
                    body_idx,
                    OverflowAxes {
                        x: Overflow::Visible,
                        y: Overflow::Visible,
                    },
                )),
            ))
        } else {
            Some((html_raw, None))
        }
    } else {
        let body_effective = body.and_then(|body_idx| {
            let raw = view.style_component(body_idx)?.cascaded_overflow;
            Some(OverflowAxes::used(raw.x, raw.y))
        });
        Some((html_raw, body.zip(body_effective)))
    }
}

fn apply_effective_overflow(
    world: &mut World,
    state: &mut MountedUIInstance,
    node: Entity,
    target: OverflowAxes,
    sync_taffy: bool,
    clipping_changed: &mut bool,
) {
    let changed = {
        let Some(mut style) = world.get_component_mut::<UIComputedStyle>(node) else {
            return;
        };
        if style.computed.overflow() == target {
            false
        } else {
            style.computed.overflow_x = target.x;
            style.computed.overflow_y = target.y;
            true
        }
    };
    if !changed {
        return;
    }
    if let Some(mut layout) = world.get_component_mut::<UILayoutState>(node) {
        if !target.x.scrolls() {
            layout.scroll_offset[0] = 0.0;
        }
        if !target.y.scrolls() {
            layout.scroll_offset[1] = 0.0;
        }
        layout.mark(DirtyFlags::PAINT_DIRTY);
        if sync_taffy {
            layout.mark(DirtyFlags::LAYOUT_DIRTY);
        }
    }
    if sync_taffy {
        crate::systems::layout::replaced::sync_node_taffy_style(&UIWorldViews::new(world), state, node);
    }
    *clipping_changed = true;
}

/// Apply CSS Overflow 3 §3.3 propagation from `<html>` (or `<body>` when `<html>`
/// has `overflow: visible` on both axes) to the viewport (`root`), resetting
/// `<body>`'s effective `overflow` to `visible` when it propagated.
pub(crate) fn propagate_viewport_overflow(
    world: &mut World,
    state: &mut MountedUIInstance,
    prev_viewport_raw: Option<OverflowAxes>,
    prev_root_overflow: Option<OverflowAxes>,
    clipping_changed: &mut bool,
) {
    let Some((viewport_raw, body_target)) = viewport_raw_overflow(world, state) else {
        return;
    };
    if let Some((body_idx, body_effective)) = body_target {
        apply_effective_overflow(world, state, body_idx, body_effective, true, clipping_changed);
    }
    let root = state.root();
    let target = if viewport_raw.x != Overflow::Visible || viewport_raw.y != Overflow::Visible {
        OverflowAxes::used(
            viewport_overflow_axis(viewport_raw.x),
            viewport_overflow_axis(viewport_raw.y),
        )
    } else if prev_viewport_raw
        == Some(OverflowAxes {
            x: Overflow::Visible,
            y: Overflow::Visible,
        })
        && state.layout_tree.viewport_size().is_some()
    {
        prev_root_overflow.unwrap_or(OverflowAxes {
            x: Overflow::Visible,
            y: Overflow::Visible,
        })
    } else {
        OverflowAxes {
            x: Overflow::Visible,
            y: Overflow::Visible,
        }
    };
    apply_effective_overflow(world, state, root, target, false, clipping_changed);
}

/// Update root viewport `overflow: visible -> auto` after layout measures whether
/// content overflows the canvas viewport `[canvas_w, canvas_h]`.
pub(crate) fn sync_root_viewport_overflow(
    world: &mut World,
    state: &mut MountedUIInstance,
    canvas_w: f32,
    canvas_h: f32,
) {
    // Embedded sub-canvases live inside a host element rather than a browser
    // viewport: unless authored with `overflow`, they must let unconsumed wheel
    // input chain up to the host box holding their element.
    if state.mount.is_some() {
        return;
    }
    let Some((viewport_raw, _)) = viewport_raw_overflow(world, state) else {
        return;
    };
    if viewport_raw.x != Overflow::Visible || viewport_raw.y != Overflow::Visible {
        return;
    }
    let root = state.root();
    let target = if canvas_w > 0.0 && canvas_h > 0.0 {
        let views = UIWorldViews::new(world);
        let extent = content_extent(state.scroll_view(&views), root, [canvas_w, canvas_h]);
        let x = if extent[0] > canvas_w {
            Overflow::Auto
        } else {
            Overflow::Visible
        };
        let y = if extent[1] > canvas_h {
            Overflow::Auto
        } else {
            Overflow::Visible
        };
        OverflowAxes::used(x, y)
    } else {
        OverflowAxes {
            x: Overflow::Visible,
            y: Overflow::Visible,
        }
    };
    let mut changed = false;
    apply_effective_overflow(world, state, root, target, false, &mut changed);
    if changed {
        invalidate_extents(world, state);
    }
}

/// The space one box scrolls through, in the coordinates layout gave its
/// children.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrollArea {
    /// The rectangle the box shows its content through.
    pub viewport: [f32; 2],
    /// How far the content reaches from the viewport's own origin.
    pub content: [f32; 2],
    /// Where the content sits under the viewport now.
    pub offset: [f32; 2],
    /// What the box does with what overflows it, which is what decides whether
    /// an axis has any room at all.
    pub(crate) axes: OverflowAxes,
}

impl ScrollArea {
    /// The furthest offset each axis may take. An axis that does not scroll
    /// has no room whatever its content reaches.
    pub fn limit(&self) -> [f32; 2] {
        let scrolls = [self.axes.x.scrolls(), self.axes.y.scrolls()];
        AXES.map(|axis| {
            if scrolls[axis] {
                (self.content[axis] - self.viewport[axis]).max(0.0)
            } else {
                0.0
            }
        })
    }

    /// The offset `wanted` becomes once the box's own room is applied.
    pub fn clamped(&self, wanted: [f32; 2]) -> [f32; 2] {
        let limit = self.limit();
        AXES.map(|axis| wanted[axis].clamp(0.0, limit[axis]))
    }

    /// How far one page carries along `axis`: the viewport less one line, so a
    /// page keeps a line of what was on screen instead of jumping past it.
    pub fn page(&self, axis: usize) -> f32 {
        (self.viewport[axis] - LINE).max(LINE)
    }

    /// Whether the box can still move along `axis` in the direction `delta`
    /// asks for.
    fn room(&self, axis: usize, delta: f32) -> bool {
        let limit = self.limit()[axis];
        (delta > 0.0 && self.offset[axis] < limit) || (delta < 0.0 && self.offset[axis] > 0.0)
    }
}

/// What one box says about the space it scrolls through, or `None` when it has
/// no layout to say it with.
pub fn area(view: ScrollView<'_, '_>, node: Entity) -> Option<ScrollArea> {
    let layout_state = view.dom.layout_component(node)?;
    let layout = box_of(view, node)?;
    let viewport = if node == view.dom.root() {
        view.layout_tree.viewport_size().unwrap_or([layout[2], layout[3]])
    } else {
        [layout[2], layout[3]]
    };
    Some(ScrollArea {
        viewport,
        content: *layout_state
            .scroll_extent
            .get_or_init(|| content_extent(view, node, viewport)),
        offset: layout_state.scroll_offset,
        axes: view.dom.style(node).overflow(),
    })
}

/// Put `node` at `offset`, within the room it has, and report the pixels it
/// moved by -- `None` where it did not move at all.
///
/// What is reported is the movement that happened rather than the one that was
/// asked for, so a box with five pixels left in it reports five however far
/// the wheel was turned.
pub fn scroll_to(world: &mut World, state: &mut MountedUIInstance, node: Entity, offset: [f32; 2]) -> Option<[f32; 2]> {
    let (wanted, moved) = {
        let views = UIWorldViews::new(world);
        let area = area(state.scroll_view(&views), node)?;
        let wanted = area.clamped(offset);
        if wanted == area.offset {
            return None;
        }
        (wanted, AXES.map(|axis| wanted[axis] - area.offset[axis]))
    };
    {
        let mut layout = world.get_component_mut::<UILayoutState>(node)?;
        layout.scroll_offset = wanted;
        if layout.virtual_extent.is_some() {
            layout.mark(DirtyFlags::LAYOUT_DIRTY);
        }
    }
    state.placements.invalidate(node);
    // Cached geometry is stored in canvas coordinates. Scrolling moves the
    // descendants without changing layout, so repaint exactly this subtree.
    // The boxes a reader is told about move with it, so the semantics pass
    // hears of this the way it hears of any other damage.
    let subtree = collect_pre_order(world, node);
    {
        let mut layouts = world.component_view_mut::<UILayoutState>();
        for idx in subtree {
            if let Some(mut layout) = layouts.get_mut(idx) {
                layout.mark(DirtyFlags::PAINT_DIRTY);
            }
        }
    }
    super::layout::geometry::settle(world, state);
    Some(moved)
}

/// How [`navigate_scroll`] carried out a navigation/programmatic scroll.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum ScrollAdvance {
    Moved([f32; 2]),
    StartedSmooth,
}

/// Apply `scroll-snap` and `scroll-behavior` to a navigation or programmatic
/// scroll target on `node`, starting a smooth glide when `scroll-behavior: smooth`
/// is set or jumping immediately otherwise.
pub(crate) fn navigate_scroll(
    world: &mut World,
    state: &mut MountedUIInstance,
    node: Entity,
    offset: [f32; 2],
    intent: snap::SnapIntent,
) -> Option<ScrollAdvance> {
    let (area, snapped, smooth) = {
        let views = UIWorldViews::new(world);
        let view = state.scroll_view(&views);
        let area = area(view, node)?;
        let snapped = snap::snap_offset(view, node, &area, offset, intent);
        let smooth = view.dom.style(node).scroll_behavior == acacia_ui_style::ScrollBehavior::Smooth;
        (area, snapped, smooth)
    };
    if snapped == area.offset {
        return None;
    }
    if smooth {
        wheel::start_smooth(state, node, area.offset, snapped);
        Some(ScrollAdvance::StartedSmooth)
    } else {
        scroll_to(world, state, node, snapped).map(ScrollAdvance::Moved)
    }
}

/// Navigate `node` to `offset` with `scroll-snap` and `scroll-behavior` applied,
/// returning only synchronous movement deltas (smooth scrolls advance via frame ticks).
pub(crate) fn navigate_to(
    world: &mut World,
    state: &mut MountedUIInstance,
    node: Entity,
    offset: [f32; 2],
    intent: snap::SnapIntent,
) -> Option<[f32; 2]> {
    match navigate_scroll(world, state, node, offset, intent)? {
        ScrollAdvance::Moved(delta) => Some(delta),
        ScrollAdvance::StartedSmooth => None,
    }
}

/// Move the box holding `from` that a movement of the content reaches, and
/// report what moved by how much.
///
/// `travel` is how far the content is carried, in logical pixels: the pixels a
/// contact dragged it.
/// Carrying the content down brings what is above it into view, so the offset
/// moves against the travel.
pub fn travel(
    world: &mut World,
    state: &mut MountedUIInstance,
    from: Entity,
    travel: [f32; 2],
) -> Vec<(Entity, [f32; 2])> {
    carry(world, state, from, [-travel[0], -travel[1]])
}

/// Move the box holding `from` the way a stepping key asks, and report whether
/// it moved.
///
/// The keys a scroll container takes are the ones nothing else claims: page
/// and home/end, and only when they reach a box that scrolls down. The arrows
/// stay with focus navigation, which is what moves through a list the engine
/// draws; keeping focus on screen is a scroll into view rather than a scroll
/// of its own.
pub fn step(world: &mut World, state: &mut MountedUIInstance, from: Entity, op: StepOp) -> Option<(Entity, [f32; 2])> {
    let towards = match op {
        StepOp::PageIncrement | StepOp::Home => -1.0,
        StepOp::PageDecrement | StepOp::End => 1.0,
        StepOp::Increment | StepOp::Decrement => return None,
    };
    let (node, area) = {
        let views = UIWorldViews::new(world);
        let view = state.scroll_view(&views);
        let node = eligible(view, from, 1, towards)?;
        let area = area(view, node)?;
        (node, area)
    };
    // A page key scrolls in a direction; home and end scroll to a position.
    let (wanted, intent) = match op {
        StepOp::PageIncrement | StepOp::PageDecrement => (
            area.offset[1] + towards * area.page(1),
            snap::SnapIntent::Directional { origin: area.offset },
        ),
        StepOp::Home => (0.0, snap::SnapIntent::ReSnap),
        StepOp::End => (area.limit()[1], snap::SnapIntent::ReSnap),
        StepOp::Increment | StepOp::Decrement => return None,
    };
    Some((node, navigate_to(world, state, node, [area.offset[0], wanted], intent)?))
}

/// Route a pixel movement out of `from` and apply it, axis by axis.
///
/// The two axes are routed apart, because a box that scrolls one of them takes
/// only that one, so a movement can land on two boxes at once. What each box
/// took is reported once, whichever axes it took.
fn carry(world: &mut World, state: &mut MountedUIInstance, from: Entity, delta: [f32; 2]) -> Vec<(Entity, [f32; 2])> {
    let mut taken: Vec<(Entity, [f32; 2])> = Vec::new();
    {
        let views = UIWorldViews::new(world);
        let view = state.scroll_view(&views);
        for axis in AXES {
            if delta[axis] == 0.0 {
                continue;
            }
            let Some(node) = eligible(view, from, axis, delta[axis]) else {
                continue;
            };
            match taken.iter_mut().find(|(idx, _)| *idx == node) {
                Some((_, moved)) => moved[axis] = delta[axis],
                None => {
                    let mut moved = [0.0, 0.0];
                    moved[axis] = delta[axis];
                    taken.push((node, moved));
                }
            }
        }
    }
    taken.retain_mut(|(node, moved)| {
        let Some(offset) = world.get::<UILayoutState>(*node).map(|l| l.scroll_offset) else {
            return false;
        };
        match scroll_to(world, state, *node, [offset[0] + moved[0], offset[1] + moved[1]]) {
            Some(took) => {
                *moved = took;
                true
            }
            None => false,
        }
    });
    taken
}

/// The nearest box holding `from` -- `from` itself included -- that scrolls
/// `axis` and still has room along it in the direction `delta` asks for.
///
/// A box that scrolls the axis but has run out of room passes the movement on
/// only while its `overscroll-behavior` chains; `contain` and `none` end the
/// walk there, so the movement reaches nothing rather than the page behind.
fn eligible(view: ScrollView<'_, '_>, from: Entity, axis: usize, delta: f32) -> Option<Entity> {
    let mut current = Some(from);
    while let Some(node) = current {
        let overflow = view.dom.style(node).overflow();
        let scrolls = [overflow.x.scrolls(), overflow.y.scrolls()];
        if scrolls[axis] {
            if area(view, node).is_some_and(|area| area.room(axis, delta)) {
                return Some(node);
            }
            if !behavior(view, node, axis).chains() {
                return None;
            }
        }
        current = view.dom.parent(node);
    }
    None
}

/// What `node` does with a movement along `axis` it has no more room for.
fn behavior(view: ScrollView<'_, '_>, node: Entity, axis: usize) -> Overscroll {
    let style = view.dom.style(node);
    match axis {
        0 => style.overscroll_behavior_x,
        _ => style.overscroll_behavior_y,
    }
}

/// The box layout gave `node`, as `[x, y, width, height]` in its parent's
/// child coordinates.
fn box_of(view: ScrollView<'_, '_>, node: Entity) -> Option<[f32; 4]> {
    let layout = view
        .inline_layout
        .node_box(node)
        .or_else(|| view.dom.taffy_node(node).map(|taffy| view.layout_tree.layout(taffy)))?;
    Some([layout.x, layout.y, layout.width, layout.height])
}

/// Where `node` sits inside the content of `container`, as
/// `[x, y, width, height]`, or `None` where `node` is not inside it or one of
/// the two has no layout yet.
///
/// The walk sums the boxes layout gave each step, and a layout box carries no
/// scroll offset, so the answer is where the content is rather than where it
/// is being shown from. That is what makes two of these comparable across a
/// relayout, and what lets one be turned into an offset.
pub(crate) fn rect_within(view: ScrollView<'_, '_>, container: Entity, node: Entity) -> Option<[f32; 4]> {
    let mut rect = box_of(view, node)?;
    let mut current = node;
    while let Some(parent) = crate::systems::coordinates::positioning_parent(view.dom, view.layout_tree, current) {
        if parent == container {
            return Some(rect);
        }
        let parent_box = box_of(view, parent)?;
        rect[0] += parent_box[0];
        rect[1] += parent_box[1];
        current = parent;
    }
    None
}

/// How far `node`'s content reaches from its own origin.
///
/// Every descendant counts along an axis until one of them cuts that axis off:
/// what a box clips is the box's own to scroll to, so the walk stops there and
/// takes only its border box. The extent never reports less than the viewport,
/// because content that fits leaves nothing to scroll to.
fn content_extent(view: ScrollView<'_, '_>, node: Entity, viewport: [f32; 2]) -> [f32; 2] {
    content_extent_for(view, node, viewport)
}

pub(crate) fn content_extent_for(view: ScrollView<'_, '_>, node: Entity, viewport: [f32; 2]) -> [f32; 2] {
    let mut extent = viewport;
    let initial_origin = if node == view.dom.root() {
        if let Some(root_box) = box_of(view, node) {
            extent[0] = extent[0].max(root_box[0].max(0.0) + root_box[2]);
            extent[1] = extent[1].max(root_box[1].max(0.0) + root_box[3]);
            [root_box[0], root_box[1]]
        } else {
            [0.0, 0.0]
        }
    } else {
        [0.0, 0.0]
    };
    let mut has_child = [false, false];
    let mut max_child = [f32::NEG_INFINITY, f32::NEG_INFINITY];
    let mut visited_oof = std::collections::HashSet::new();
    let mut stack: Vec<(Entity, [f32; 2], [bool; 2])> = vec![(node, initial_origin, [true, true])];
    while let Some((parent, origin, open)) = stack.pop() {
        #[cfg(any(test, feature = "test-support"))]
        crate::test_support::EXTENT_VISITS.with(|visits| visits.set(visits.get() + 1));
        // A virtual list reaches as far as all its rows would, and the rows it
        // has laid out are a window onto those, placed and rounded on their
        // own: its reach alone is its block extent, and it takes the block-end
        // inset a laid-out last row is given.
        let virtual_rows = view.dom.virtual_extent(parent);
        if open[1]
            && let Some(height) = virtual_rows
        {
            has_child[1] = true;
            max_child[1] = max_child[1].max(origin[1] + height);
        }
        let open = [open[0], open[1] && virtual_rows.is_none()];
        for &child in view.dom.children(parent) {
            if let Some(taffy_id) = view.dom.taffy_node(child)
                && view.layout_tree.is_out_of_flow(taffy_id)
            {
                continue;
            }
            push_extent_child(view, child, origin, open, &mut max_child, &mut has_child, &mut stack);
        }
        if let Some(parent_taffy) = view.dom.taffy_node(parent) {
            let root = view.dom.root();
            let root_viewport_fixed_skip = parent == node
                && node == root
                && !acacia_ui_layout::establishes_fixed_containing_block(view.dom.style(root));
            for &hoisted in view.layout_tree.hoisted_children(parent_taffy) {
                let child = view.layout_tree.node_data(hoisted).entity;
                if child == parent || !visited_oof.insert(child) {
                    continue;
                }
                if root_viewport_fixed_skip && view.dom.style(child).position == acacia_ui_style::Position::Fixed {
                    continue;
                }
                push_extent_child(view, child, origin, open, &mut max_child, &mut has_child, &mut stack);
            }
        }
    }
    let trailing = view.dom.taffy_node(node).map_or([0.0, 0.0], |taffy| {
        let (right, bottom) = view.layout_tree.trailing_inset(taffy);
        [right, bottom]
    });
    for axis in AXES {
        if has_child[axis] {
            extent[axis] = extent[axis].max(max_child[axis] + trailing[axis]);
        }
    }
    extent
}

fn push_extent_child(
    view: ScrollView<'_, '_>,
    child: Entity,
    origin: [f32; 2],
    open: [bool; 2],
    max_child: &mut [f32; 2],
    has_child: &mut [bool; 2],
    stack: &mut Vec<(Entity, [f32; 2], [bool; 2])>,
) {
    let Some(child_box) = box_of(view, child) else {
        return;
    };
    let corner = [origin[0] + child_box[0], origin[1] + child_box[1]];
    for axis in AXES {
        if open[axis] {
            has_child[axis] = true;
            max_child[axis] = max_child[axis].max(corner[axis] + child_box[2 + axis]);
        }
    }
    let cuts = view.dom.style(child).overflow();
    let deeper = [open[0] && !cuts.x.clips(), open[1] && !cuts.y.clips()];
    if deeper[0] || deeper[1] {
        stack.push((child, corner, deeper));
    }
}
