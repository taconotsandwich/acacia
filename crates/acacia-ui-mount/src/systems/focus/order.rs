//! Moving focus without a pointer.
//!
//! Two orders answer where focus goes next. Tab walks the authored one: the
//! order elements were written in, with `tabindex` naming a place ahead of it
//! and a negative index taking an element out of the walk without taking away
//! its ability to hold focus at all. The arrow keys walk the laid-out one: the
//! nearest element that way, preferring the one most in line with where focus
//! already is.
//!
//! An author replaces the second with CSS `nav-left`, `nav-right`, `nav-up`
//! and `nav-down`, each naming where that direction goes. An override is an
//! goes. An override is an instruction rather than a hint, so where it names
//! nothing that can hold focus the move goes nowhere -- falling back to the
//! geometry it was written to replace would make it unreliable exactly where it
//! was needed.
//!
//! Both walks are bounded by whatever bounds focus. A modal scope that is up
//! owns them, so tabbing off the end of a dialog comes back to its start rather
//! than leaving it, and a direction never points out of it.
//!
//! Tab walks the window rather than one canvas. A canvas mounted at an element
//! of another is walked where that element is, after what the element holds,
//! which is where it is drawn: Tab goes from the host into the mounted canvas
//! and on out to whatever the host wrote next. The walk is bounded by the
//! nearest modal scope that is up from the canvas focus is on outward. The
//! arrows walk the layout of the canvas focus is on.

use std::collections::BTreeMap;

use acacia_core::{Entity, Rect};
use acacia_ecs::World;
use acacia_ui_api::UIFocusDirection;
use acacia_ui_style::NavTarget;

use crate::ecs_dom::{UITreeView, UIWorldViews};
use crate::mounted::{MountedUIInstance, UIDocumentStore};
use crate::systems::controls::{self, ControlKind, control_kind};

use super::{active_trap, contains, focus_target, is_focusable, tab_index};

/// How far out of line across the direction counts against a candidate,
/// relative to how far away along it. Being off to one side costs more than
/// being further away, so a column of elements walks straight down instead of
/// wandering into whatever happens to sit nearest.
const ACROSS_WEIGHT: f32 = 2.0;

/// Whether `step` walks the authored order rather than the geometry, which is
/// the whole difference between the two halves of the direction vocabulary:
/// `Next` is wherever the author wrote next, `Right` is whatever was laid out
/// to the right.
pub fn is_sequential(step: UIFocusDirection) -> bool {
    matches!(step, UIFocusDirection::Next | UIFocusDirection::Previous)
}

/// Where `step` moves focus from where it is now, or `None` where it moves
/// nowhere.
///
/// Both the arrow keys and the presentation surface ask this, so a script that
/// names a direction and a person who presses one are answered from the one
/// order. What the two do not share is the key: an arrow belongs to a focused
/// field before it belongs to focus navigation, and a command naming a
/// direction is nobody else's. That is input navigation's to refuse, not this.
///
/// Tab from the keys walks the window's order instead, which is this canvas's
/// own wherever no canvas is mounted in it or around it.
pub fn focus_step(world: &World, state: &MountedUIInstance, step: UIFocusDirection) -> Option<Entity> {
    let views = UIWorldViews::new(world);
    let view = views.tree(state);
    let scope = active_trap(view).unwrap_or(view.root());
    let from = state.focused_node.filter(|&node| contains(view, scope, node));
    if is_sequential(step) {
        return sequential(view, scope, from, step);
    }
    let from = from?;
    match override_selector(view, from, step) {
        Some(selector) => {
            let named = state.find_local_selector(world, from, selector)?;
            in_scope(view, scope, named)
        }
        None => spatial(world, view, state, scope, from, step),
    }
}

/// The element the author named for this direction via CSS `nav-*`, when one is named.
fn override_selector<'a>(view: UITreeView<'a, '_>, from: Entity, step: UIFocusDirection) -> Option<&'a str> {
    let target = match step {
        UIFocusDirection::Left => &view.style(from).nav_left,
        UIFocusDirection::Right => &view.style(from).nav_right,
        UIFocusDirection::Up => &view.style(from).nav_up,
        UIFocusDirection::Down => &view.style(from).nav_down,
        UIFocusDirection::Next | UIFocusDirection::Previous => return None,
    };
    match target {
        NavTarget::Auto => None,
        NavTarget::Id(id) => Some(id.as_str()),
    }
}

/// `node` where it may hold focus inside `scope`, and nothing otherwise.
fn in_scope(view: UITreeView<'_, '_>, scope: Entity, node: Entity) -> Option<Entity> {
    (is_focusable(view, node) && contains(view, scope, node)).then_some(node)
}

/// The next or previous element in the authored order, wrapping at the ends of
/// `scope`. Where focus is outside the order entirely, `Next` starts at its
/// beginning and `Previous` at its end.
fn sequential(view: UITreeView<'_, '_>, scope: Entity, from: Option<Entity>, step: UIFocusDirection) -> Option<Entity> {
    step_through(&tab_order(view, scope, from, step), from, step)
}

/// The stop after or before `from` in `order`, wrapping at its ends. Where
/// `from` is not in it, `Next` starts at its beginning and `Previous` at its
/// end.
fn step_through<T: Copy + PartialEq>(order: &[T], from: Option<T>, step: UIFocusDirection) -> Option<T> {
    let at = from.and_then(|from| order.iter().position(|&stop| stop == from));
    let next = match (step, at) {
        (UIFocusDirection::Next, Some(at)) => (at + 1) % order.len(),
        (UIFocusDirection::Next, None) => 0,
        (UIFocusDirection::Previous, Some(at)) => (at + order.len() - 1) % order.len(),
        (UIFocusDirection::Previous, None) => order.len().checked_sub(1)?,
        _ => return None,
    };
    order.get(next).copied()
}

/// The authored order within `scope`.
fn tab_order(view: UITreeView<'_, '_>, scope: Entity, focused: Option<Entity>, step: UIFocusDirection) -> Vec<Entity> {
    authored_order(view, scope, focused, step, |node| node, |_| Vec::new())
}

/// Where Tab moves the window's focus from `canvas`, the canvas answering for
/// it: the canvas it lands on and the element there.
pub fn window_step(
    world: &World,
    store: &UIDocumentStore,
    canvas: Entity,
    step: UIFocusDirection,
) -> Option<(Entity, Entity)> {
    let views = UIWorldViews::new(world);
    let mounted = mounted_at(store);
    let from = store.get(canvas)?.focused_node.map(|node| (canvas, node));
    let order = canvas_order(
        &views,
        store,
        &mounted,
        walk_root(&views, store, canvas),
        from,
        step,
        &mut Vec::new(),
    );
    step_through(&order, from, step)
}

/// The placed canvases mounted in each canvas, each with the node of the
/// element it is at, in the order they are drawn there.
fn mounted_at(store: &UIDocumentStore) -> BTreeMap<Entity, Vec<(Entity, Entity)>> {
    let mut mounted: BTreeMap<Entity, Vec<(Entity, Entity)>> = BTreeMap::new();
    for (&entity, state) in store.iter() {
        let Some(mount) = state.mount else {
            continue;
        };
        if let Some(placement) = mount.placement {
            mounted
                .entry(mount.target.host)
                .or_default()
                .push((placement.node, entity));
        }
    }
    mounted
}

/// The canvas the window's order is walked in for focus on `canvas`: the
/// nearest from it outward that has a modal scope up, since focus may not
/// leave that, and failing that the one the window holds at the root of its
/// chain of hosts.
pub(super) fn walk_root(views: &UIWorldViews<'_>, store: &UIDocumentStore, canvas: Entity) -> Entity {
    let mut current = canvas;
    let mut seen = vec![canvas];
    while let Some(state) = store.get(current) {
        if active_trap(views.tree(state)).is_some() {
            break;
        }
        match state.mount.filter(|mount| mount.placement.is_some()) {
            Some(mount) if !seen.contains(&mount.target.host) => {
                current = mount.target.host;
                seen.push(current);
            }
            _ => break,
        }
    }
    current
}

/// The authored order of `canvas` within whatever bounds its focus, with the
/// order of every canvas mounted at an element of it coming where that element
/// is, after what the element holds -- where the mounted canvas is drawn.
fn canvas_order(
    views: &UIWorldViews<'_>,
    store: &UIDocumentStore,
    mounted: &BTreeMap<Entity, Vec<(Entity, Entity)>>,
    canvas: Entity,
    focused: Option<(Entity, Entity)>,
    step: UIFocusDirection,
    seen: &mut Vec<Entity>,
) -> Vec<(Entity, Entity)> {
    let Some(state) = store.get(canvas).filter(|_| !seen.contains(&canvas)) else {
        return Vec::new();
    };
    seen.push(canvas);
    let view = views.tree(state);
    let scope = active_trap(view).unwrap_or(view.root());
    let inner = mounted.get(&canvas).map_or(&[][..], Vec::as_slice);
    let canvas_focused = focused.filter(|&(entity, _)| entity == canvas).map(|(_, node)| node);
    authored_order(
        view,
        scope,
        canvas_focused,
        step,
        |node| (canvas, node),
        |node| {
            let mut stops = Vec::new();
            for &(_, entity) in inner.iter().filter(|&&(at, _)| at == node) {
                stops.extend(canvas_order(views, store, mounted, entity, focused, step, seen));
            }
            stops
        },
    )
}

/// The authored order within `scope`: everything that can hold focus and was
/// not written out of the walk, with a place named by `tabindex` coming ahead
/// of everything that named none. The stops `after` gives for an element come
/// where that element is, once what it holds is walked, as if written there
/// naming no place.
fn authored_order<T>(
    view: UITreeView<'_, '_>,
    scope: Entity,
    focused: Option<Entity>,
    step: UIFocusDirection,
    stop: impl Fn(Entity) -> T,
    mut after: impl FnMut(Entity) -> Vec<T>,
) -> Vec<T> {
    let mut order: Vec<((u8, i32, usize), T)> = Vec::new();
    let mut written = 0usize;
    // Each element is met as the walk enters it, and again as it leaves it.
    let mut stack = vec![(scope, false)];
    while let Some((node, leaving)) = stack.pop() {
        if leaving {
            for item in after(node) {
                order.push(((1, 0, written), item));
                written += 1;
            }
            continue;
        }
        stack.push((node, true));
        stack.extend(view.children(node).iter().rev().map(|&child| (child, false)));
        let index = tab_index(view, node).unwrap_or(0);
        if index < 0
            || !is_focusable(view, node)
            || (!radio_tab_stop(view, node, focused, step) || !controls::panels::tab_stop(view, node))
        {
            continue;
        }
        let ranked = if index > 0 { (0, index) } else { (1, 0) };
        order.push(((ranked.0, ranked.1, written), stop(node)));
        written += 1;
    }
    order.sort_by_key(|&(ranked, _)| ranked);
    order.into_iter().map(|(_, item)| item).collect()
}

fn eligible_radios(view: UITreeView<'_, '_>, radio: Entity) -> Vec<Entity> {
    let scope = active_trap(view).unwrap_or(view.root());
    controls::radio::members(view, radio)
        .into_iter()
        .filter(|&node| in_scope(view, scope, node).is_some())
        .collect()
}

fn radio_tab_stop(view: UITreeView<'_, '_>, node: Entity, focused: Option<Entity>, step: UIFocusDirection) -> bool {
    if control_kind(view, node) != Some(ControlKind::Radio) {
        return true;
    }
    let members = eligible_radios(view, node);
    let target = focused
        .filter(|candidate| members.contains(candidate))
        .or_else(|| members.iter().copied().find(|&member| view.is_checked(member)))
        .or_else(|| {
            if step == UIFocusDirection::Previous {
                members.last().copied()
            } else {
                members.first().copied()
            }
        });
    target == Some(node)
}

pub fn radio_step(view: UITreeView<'_, '_>, radio: Entity, step: UIFocusDirection) -> Option<Entity> {
    let members = eligible_radios(view, radio);
    let current = members.iter().position(|&node| node == radio)?;
    let next = match step {
        UIFocusDirection::Right | UIFocusDirection::Down => (current + 1) % members.len(),
        UIFocusDirection::Left | UIFocusDirection::Up => (current + members.len() - 1) % members.len(),
        _ => return None,
    };
    members.get(next).copied()
}

/// The nearest element `step`'s way by geometry, preferring the one most in
/// line with where focus is now. An element that was never laid out is nowhere,
/// so it is nowhere to go.
fn spatial(
    world: &World,
    view: UITreeView<'_, '_>,
    state: &MountedUIInstance,
    scope: Entity,
    from: Entity,
    step: UIFocusDirection,
) -> Option<Entity> {
    let here = state.layout_rect(world, from)?;
    let mut best: Option<(f32, Entity)> = None;
    let mut stack = vec![scope];
    while let Some(node) = stack.pop() {
        stack.extend(view.children(node).iter().rev().copied());
        if node == from || !is_focusable(view, node) {
            continue;
        }
        let Some(there) = state.layout_rect(world, node) else {
            continue;
        };
        let Some(score) = score(step, &here, &there) else {
            continue;
        };
        // Walking in the authored order and only replacing on a strictly
        // better score leaves the first-written of equally placed candidates.
        if best.is_none_or(|(current, _)| score < current) {
            best = Some((score, node));
        }
    }
    best.map(|(_, node)| node)
}

/// What `there` costs to reach from `here` going `step`'s way, or `None` where
/// it is not that way at all.
fn score(step: UIFocusDirection, here: &Rect, there: &Rect) -> Option<f32> {
    let here_middle = [here.x() + here.width() / 2.0, here.y() + here.height() / 2.0];
    let there_middle = [there.x() + there.width() / 2.0, there.y() + there.height() / 2.0];
    let sideways = (there_middle[0] - here_middle[0]).abs();
    let upright = (there_middle[1] - here_middle[1]).abs();
    let (along, across) = match step {
        UIFocusDirection::Left => (here.x() - (there.x() + there.width()), upright),
        UIFocusDirection::Right => (there.x() - (here.x() + here.width()), upright),
        UIFocusDirection::Up => (here.y() - (there.y() + there.height()), sideways),
        UIFocusDirection::Down => (there.y() - (here.y() + here.height()), sideways),
        UIFocusDirection::Next | UIFocusDirection::Previous => return None,
    };
    (along >= 0.0).then_some(along + ACROSS_WEIGHT * across)
}

pub fn collection_focus_step(
    world: &mut World,
    state: &mut MountedUIInstance,
    step: UIFocusDirection,
) -> Option<Option<Entity>> {
    if !matches!(step, UIFocusDirection::Up | UIFocusDirection::Down) {
        return None;
    }
    let focus = state
        .focused_node
        .and_then(|node| state.collection_focus_at(world, node))
        .or_else(|| state.logical_focus.clone())?;
    let has_override = state.focused_node.is_some_and(|node| {
        let views = UIWorldViews::new(world);
        override_selector(views.tree(state), node, step).is_some()
    });
    if has_override {
        return None;
    }
    let keys = state.logical_keys(world, focus.view);
    let at = keys.iter().position(|key| key == &focus.key)?;
    let target = if step == UIFocusDirection::Up {
        at.checked_sub(1)
    } else {
        (at + 1 < keys.len()).then_some(at + 1)
    };
    Some(target.and_then(|index| {
        let node = state
            .materialize_collection_target(world, focus.view, &keys[index], focus.local)
            .ok()?;
        let views = UIWorldViews::new(world);
        focus_target(views.tree(state), node)
    }))
}
