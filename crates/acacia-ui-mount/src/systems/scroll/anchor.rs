//! Keeping what is on screen where it is when the layout moves under it.
//!
//! A box that has scrolled shows one band of its content. When something above
//! that band changes size -- an image arrives, a line reflows, a row is
//! inserted -- everything after it moves by that difference, and the band the
//! viewer was reading slides away under an offset that never changed. An
//! anchor is one descendant measured before the layout runs and put back
//! afterwards, so the offset is whatever keeps that descendant where it was:
//! the same content on screen rather than the same number in the offset.
//!
//! The anchor is taken from the layout the pass starts with, so it names what
//! was on screen when the pass began, and it is put back against the layout the
//! pass produced. It lives no longer than that: nothing adds or removes a node
//! inside one pass, so the descendant it names is still that descendant, and
//! the next pass measures the screen again rather than trusting a number from
//! an older one.
//!
//! A box resting at its start edge anchors nothing. There is nothing above the
//! band to push it, and holding its first row still is exactly what would stop
//! a list from growing into its own top.
//!
//! `overflow-anchor: none` excludes an element and its subtree from serving as
//! an anchor (or disables anchoring entirely when authored on the scroll
//! container itself). When anchoring shifts an offset, it updates the geometry
//! and publishes `Scroll(Update)` (and settles `Scroll(End)`) like other
//! programmatic offset adjustments.

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_api::UIActionModifiers;
use acacia_ui_layout::DirtyFlags;
use acacia_ui_style::OverflowAnchor;

use crate::action_events::UIActionSink;
use crate::components::UILayoutState;
use crate::ecs_dom::{UIWorldViews, collect_pre_order};
use crate::mounted::MountedUIInstance;

use super::{AXES, ScrollArea, ScrollView, area, rect_within};

/// One box's hold on the content it is showing.
#[derive(Clone, Debug)]
pub struct ScrollAnchor {
    /// The box that is scrolling.
    container: Entity,
    /// The descendant it is holding still.
    node: Entity,
    /// Where that descendant sat in the box's content when the anchor was
    /// taken.
    position: [f32; 2],
}

/// What every box that has scrolled is holding on to, measured against the
/// layout that is about to be replaced.
pub fn capture(world: &World, state: &MountedUIInstance) -> Vec<ScrollAnchor> {
    let views = UIWorldViews::new(world);
    let view = state.scroll_view(&views);
    let mut anchors = Vec::new();
    for node in view.dom.pre_order() {
        if view.dom.virtual_extent(node).is_some() {
            continue;
        }
        let style = view.dom.style(node);
        if style.overflow_anchor == OverflowAnchor::None {
            continue;
        }
        let overflow = style.overflow();
        if !overflow.x.scrolls() && !overflow.y.scrolls() {
            continue;
        }
        let Some(area) = area(view, node) else {
            continue;
        };
        if area.offset == [0.0, 0.0] {
            continue;
        }
        anchors.extend(choose(view, node, &area));
    }
    anchors
}

/// Put each anchored box back where its anchor is now and emit `Scroll` events
/// for any offset adjustments.
pub fn restore(
    world: &mut World,
    state: &mut MountedUIInstance,
    mut stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    anchors: &[ScrollAnchor],
) {
    let mut moved: Vec<(Entity, [f32; 2], [f32; 2])> = Vec::new();
    {
        let views = UIWorldViews::new(world);
        let view = state.scroll_view(&views);
        for anchor in anchors {
            if state.resolve_entity(world, anchor.container).is_err()
                || state.resolve_entity(world, anchor.node).is_err()
            {
                continue;
            }
            if view.dom.style(anchor.container).overflow_anchor == OverflowAnchor::None {
                continue;
            }
            let (Some(rect), Some(area)) = (
                rect_within(view, anchor.container, anchor.node),
                area(view, anchor.container),
            ) else {
                continue;
            };
            let wanted = area.clamped(AXES.map(|axis| area.offset[axis] + rect[axis] - anchor.position[axis]));
            if wanted != area.offset {
                let delta = AXES.map(|axis| wanted[axis] - area.offset[axis]);
                moved.push((anchor.container, wanted, delta));
            }
        }
    }
    let window = state.target_window;
    for (node, offset, delta) in moved {
        if let Some(layout) = world.get_component_mut::<UILayoutState>(node) {
            layout.scroll_offset = offset;
        }
        state.placements.invalidate(node);
        let subtree = collect_pre_order(world, node);
        {
            let mut layouts = world.component_view_mut::<UILayoutState>();
            for idx in subtree {
                if let Some(layout) = layouts.get_mut(idx) {
                    layout.mark(DirtyFlags::PAINT_DIRTY);
                }
            }
        }
        crate::systems::push_scroll(
            world,
            stream.as_deref_mut(),
            canvas,
            state,
            node,
            window,
            UIActionModifiers::EMPTY,
            delta,
        );
    }
}

/// The descendant `container` is holding still: the first one in document
/// order that the box is actually showing.
///
/// The walk stops at a box that cuts its own overflow off or carries
/// `overflow-anchor: none`, because neither that box nor its descendants can
/// be selected as an anchor.
fn choose(view: ScrollView<'_, '_>, container: Entity, area: &ScrollArea) -> Option<ScrollAnchor> {
    let start = area.offset[1];
    let end = start + area.viewport[1];
    let mut stack: Vec<Entity> = view.dom.children(container).iter().rev().copied().collect();
    while let Some(node) = stack.pop() {
        let style = view.dom.style(node);
        if style.overflow_anchor == OverflowAnchor::None {
            continue;
        }
        let Some(rect) = rect_within(view, container, node) else {
            continue;
        };
        if rect[1] + rect[3] > start && rect[1] < end {
            return Some(ScrollAnchor {
                container,
                node,
                position: [rect[0], rect[1]],
            });
        }
        let cuts = style.overflow();
        if !cuts.x.clips() && !cuts.y.clips() {
            stack.extend(view.dom.children(node).iter().rev().copied());
        }
    }
    None
}
