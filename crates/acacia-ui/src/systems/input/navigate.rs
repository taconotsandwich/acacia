//! Moving focus without a pointer.
//!
//! Two orders answer where focus goes next. Tab walks the authored one: the
//! order elements were written in, with `tab-index` naming a place ahead of it
//! and a negative index taking an element out of the walk without taking away
//! its ability to hold focus at all. The arrow keys walk the laid-out one: the
//! nearest element that way, preferring the one most in line with where focus
//! already is.
//!
//! An author replaces the second with `navigation-left`, `navigation-right`,
//! `navigation-up` and `navigation-down`, each naming where that direction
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

use acacia_core::Entity;
use acacia_ui_api::{UiActionModifiers, UiFocusDirection};
use acacia_ui_layout::LayoutResult;

use super::publish::push_focus_change;
use super::*;

/// How far out of line across the direction counts against a candidate,
/// relative to how far away along it. Being off to one side costs more than
/// being further away, so a column of elements walks straight down instead of
/// wandering into whatever happens to sit nearest.
const ACROSS_WEIGHT: f32 = 2.0;

/// The attribute naming where each direction goes.
const NAVIGATION_ATTRIBUTES: [(UiFocusDirection, &str); 4] = [
    (UiFocusDirection::Left, "navigation-left"),
    (UiFocusDirection::Right, "navigation-right"),
    (UiFocusDirection::Up, "navigation-up"),
    (UiFocusDirection::Down, "navigation-down"),
];

/// Whether `step` walks the authored order rather than the geometry, which is
/// the whole difference between the two halves of the direction vocabulary:
/// `Next` is wherever the author wrote next, `Right` is whatever was laid out
/// to the right.
fn is_sequential(step: UiFocusDirection) -> bool {
    matches!(step, UiFocusDirection::Next | UiFocusDirection::Previous)
}

/// Whether the element focus is on answers the arrow keys itself, which makes a
/// direction an edit or a step there rather than a move.
///
/// Tab walks native controls unless the element explicitly claims it.
pub(super) fn answers_directions(view: MountedDom<'_>, focused: Option<u32>) -> bool {
    focused.is_some_and(|node| {
        matches!(
            control_kind(view, node),
            Some(
                ControlKind::TextInput
                    | ControlKind::Slider
                    | ControlKind::SplitView
                    | ControlKind::Select
                    | ControlKind::Option
            )
        )
    })
}

/// One move of a window's focus, decided before any of its canvases is routed.
#[derive(Clone, Copy)]
pub(super) struct Navigation {
    /// The canvas whose focus moves.
    pub(super) canvas: Entity,
    pub(super) step: UiFocusDirection,
    /// Where on `canvas` Tab lands, read from the window's whole order. An
    /// arrow is answered from the canvas's own layout and names nothing here.
    pub(super) to: Option<u32>,
}

/// The move `step` makes of the focus of the window holding `canvases`, if
/// it makes one.
///
/// Tab walks the window's order, so it can leave the canvas focus is on for
/// one mounted in it or the one it is mounted in. An arrow stays on the canvas
/// focus is on.
pub(super) fn plan(
    store: &UiDocumentStore,
    canvases: &[Entity],
    step: Option<UiFocusDirection>,
) -> Option<Navigation> {
    let step = step?;
    let canvas = answering_canvas(store, canvases)?;
    if !is_sequential(step) {
        return Some(Navigation {
            canvas,
            step,
            to: None,
        });
    }
    let (canvas, to) = window_step(store, canvas, step)?;
    Some(Navigation {
        canvas,
        step,
        to: Some(to),
    })
}

/// The one canvas on a window that answers for its focus navigation: the one
/// holding focus, and where none does, the one nearest the front -- which is
/// what lets a first Tab reach a window nobody has touched yet. A canvas a
/// host's modal scope covers answers for nothing.
pub(super) fn answering_canvas(store: &UiDocumentStore, canvases: &[Entity]) -> Option<Entity> {
    let mut open = canvases
        .iter()
        .copied()
        .filter(|&entity| !focus::covered(store, entity));
    open.clone()
        .find(|&entity| {
            store
                .get(entity)
                .is_some_and(|state| state.focused_node.is_some() || state.logical_focus.is_some())
        })
        .or_else(|| open.next())
}

/// Move `state`'s focus one `step` and publish it, reporting whether focus
/// moved.
///
/// Declared key claims are checked before planning this move. Native fields
/// and sliders additionally keep arrows for editing and stepping.
pub(super) fn apply(
    state: &mut MountedUiInstance,
    mut stream: Option<&mut UiActionStream>,
    window: WindowId,
    modifiers: UiActionModifiers,
    navigation: Navigation,
) -> bool {
    let Navigation { canvas, step, to } = navigation;
    if matches!(step, UiFocusDirection::Left | UiFocusDirection::Right)
        && state.focused_node.is_some_and(|node| {
            control_kind(state.view(), node) == Some(ControlKind::FoldoutHeader)
        })
    {
        return false;
    }
    if !is_sequential(step) && answers_directions(state.view(), state.focused_node) {
        return false;
    }
    let tab = !is_sequential(step)
        && state
            .focused_node
            .is_some_and(|node| control_kind(state.view(), node) == Some(ControlKind::Tab));
    let radio = !is_sequential(step)
        && state
            .focused_node
            .is_some_and(|node| control_kind(state.view(), node) == Some(ControlKind::Radio));
    let previous_source = state
        .focused_node
        .map(|node| UiActionSource::new(state, node));
    let target = if let Some(to) = to {
        Some(to)
    } else if let Some(target) = super::collection::direction(state, step) {
        target
    } else if let Some(target) = super::tree::navigate(state, step) {
        match target {
            super::tree::Navigation::Focus(target) => target,
            super::tree::Navigation::Expanded(node, expanded) => {
                super::publish::tree_expansion(
                    state,
                    stream.as_deref_mut(),
                    canvas,
                    window,
                    modifiers,
                    node,
                    expanded,
                );
                Some(node)
            }
        }
    } else if tab {
        controls::panels::tab_step(state.view(), state.focused_node.unwrap(), step)
    } else if radio {
        radio_step(state.view(), state.focused_node.unwrap(), step)
    } else {
        focus_step(state, step)
    };
    let Some(target) = target else {
        return false;
    };
    reduce::seat_focus(state, Some(target), UiFocusModality::Keyboard);
    if previous_source.as_ref().map(|source| source.element) == Some(state.identify(target)) {
        return false;
    }
    // A field Tab walks into has its whole text selected, so what is typed
    // next replaces it rather than landing beside it.
    if is_sequential(step) && control_kind(state.view(), target) == Some(ControlKind::TextInput) {
        super::text_edit::apply_op(state, target, TextFieldOp::SelectAll);
    }
    push_focus_change(
        stream.as_deref_mut(),
        canvas,
        window,
        modifiers,
        previous_source,
        Some(UiActionSource::new(state, target)),
    );
    super::collection::select(
        state,
        stream.as_deref_mut(),
        canvas,
        modifiers,
        target,
        true,
    );
    if radio || tab {
        super::publish::invoke(state, stream, canvas, window, modifiers, target);
    }
    true
}

/// Where `step` moves focus from where it is now, or `None` where it moves
/// nowhere.
///
/// Both the arrow keys and the presentation surface ask this, so a script that
/// names a direction and a person who presses one are answered from the one
/// order. What the two do not share is the key: an arrow belongs to a focused
/// field before it belongs to focus navigation, and a command naming a
/// direction is nobody else's. That is [`apply`]'s to refuse, not this.
///
/// Tab from the keys walks the window's order instead, which is this canvas's
/// own wherever no canvas is mounted in it or around it.
pub(crate) fn focus_step(state: &MountedUiInstance, step: UiFocusDirection) -> Option<u32> {
    let view = state.view();
    let scope = focus::active_trap(view).unwrap_or(view.root());
    let from = state
        .focused_node
        .filter(|&node| focus::contains(view, scope, node));
    if is_sequential(step) {
        return sequential(view, scope, from, step);
    }
    let from = from?;
    match override_selector(view, from, step) {
        Some(selector) => {
            let named = state.find_local_selector(from, selector)?;
            in_scope(view, scope, named)
        }
        None => spatial(state, scope, from, step),
    }
}

/// The element the author named for this direction, when one is named.
fn override_selector(view: MountedDom<'_>, from: u32, step: UiFocusDirection) -> Option<&str> {
    NAVIGATION_ATTRIBUTES
        .iter()
        .find(|(direction, _)| *direction == step)
        .and_then(|(_, name)| view.value(from, name))
}

/// `node` where it may hold focus inside `scope`, and nothing otherwise.
fn in_scope(view: MountedDom<'_>, scope: u32, node: u32) -> Option<u32> {
    (focus::is_focusable(view, node) && focus::contains(view, scope, node)).then_some(node)
}

/// The next or previous element in the authored order, wrapping at the ends of
/// `scope`. Where focus is outside the order entirely, `Next` starts at its
/// beginning and `Previous` at its end.
fn sequential(
    view: MountedDom<'_>,
    scope: u32,
    from: Option<u32>,
    step: UiFocusDirection,
) -> Option<u32> {
    step_through(&tab_order(view, scope), from, step)
}

/// The stop after or before `from` in `order`, wrapping at its ends. Where
/// `from` is not in it, `Next` starts at its beginning and `Previous` at its
/// end.
fn step_through<T: Copy + PartialEq>(
    order: &[T],
    from: Option<T>,
    step: UiFocusDirection,
) -> Option<T> {
    let at = from.and_then(|from| order.iter().position(|&stop| stop == from));
    let next = match (step, at) {
        (UiFocusDirection::Next, Some(at)) => (at + 1) % order.len(),
        (UiFocusDirection::Next, None) => 0,
        (UiFocusDirection::Previous, Some(at)) => (at + order.len() - 1) % order.len(),
        (UiFocusDirection::Previous, None) => order.len().checked_sub(1)?,
        _ => return None,
    };
    order.get(next).copied()
}

/// The authored order within `scope`.
fn tab_order(view: MountedDom<'_>, scope: u32) -> Vec<u32> {
    authored_order(view, scope, |node| node, |_| Vec::new())
}

/// Where Tab moves the window's focus from `canvas`, the canvas answering for
/// it: the canvas it lands on and the element there.
fn window_step(
    store: &UiDocumentStore,
    canvas: Entity,
    step: UiFocusDirection,
) -> Option<(Entity, u32)> {
    let mounted = mounted_at(store);
    let order = canvas_order(store, &mounted, walk_root(store, canvas), &mut Vec::new());
    let from = store.get(canvas)?.focused_node.map(|node| (canvas, node));
    step_through(&order, from, step)
}

/// The placed canvases mounted in each canvas, each with the node of the
/// element it is at, in the order they are drawn there.
fn mounted_at(store: &UiDocumentStore) -> BTreeMap<Entity, Vec<(u32, Entity)>> {
    let mut mounted: BTreeMap<Entity, Vec<(u32, Entity)>> = BTreeMap::new();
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
fn walk_root(store: &UiDocumentStore, canvas: Entity) -> Entity {
    let mut current = canvas;
    let mut seen = vec![canvas];
    while let Some(state) = store.get(current) {
        if focus::active_trap(state.view()).is_some() {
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
    store: &UiDocumentStore,
    mounted: &BTreeMap<Entity, Vec<(u32, Entity)>>,
    canvas: Entity,
    seen: &mut Vec<Entity>,
) -> Vec<(Entity, u32)> {
    let Some(state) = store.get(canvas).filter(|_| !seen.contains(&canvas)) else {
        return Vec::new();
    };
    seen.push(canvas);
    let view = state.view();
    let scope = focus::active_trap(view).unwrap_or(view.root());
    let inner = mounted.get(&canvas).map_or(&[][..], Vec::as_slice);
    authored_order(
        view,
        scope,
        |node| (canvas, node),
        |node| {
            let mut stops = Vec::new();
            for &(_, entity) in inner.iter().filter(|&&(at, _)| at == node) {
                stops.extend(canvas_order(store, mounted, entity, seen));
            }
            stops
        },
    )
}

/// The authored order within `scope`: everything that can hold focus and was
/// not written out of the walk, with a place named by `tab-index` coming ahead
/// of everything that named none. The stops `after` gives for an element come
/// where that element is, once what it holds is walked, as if written there
/// naming no place.
fn authored_order<T>(
    view: MountedDom<'_>,
    scope: u32,
    stop: impl Fn(u32) -> T,
    mut after: impl FnMut(u32) -> Vec<T>,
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
        stack.extend(
            view.children(node)
                .iter()
                .rev()
                .map(|&child| (child, false)),
        );
        let index = focus::tab_index(view, node).unwrap_or(0);
        if index < 0
            || !focus::is_focusable(view, node)
            || (!radio_tab_stop(view, node) || !controls::panels::tab_stop(view, node))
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

fn eligible_radios(view: MountedDom<'_>, radio: u32) -> Vec<u32> {
    let scope = focus::active_trap(view).unwrap_or(view.root());
    controls::radio::members(view, radio)
        .into_iter()
        .filter(|&node| in_scope(view, scope, node).is_some())
        .collect()
}

fn radio_tab_stop(view: MountedDom<'_>, node: u32) -> bool {
    if control_kind(view, node) != Some(ControlKind::Radio) {
        return true;
    }
    let members = eligible_radios(view, node);
    members
        .iter()
        .copied()
        .find(|&member| view.is_checked(member))
        .or_else(|| members.first().copied())
        == Some(node)
}

fn radio_step(view: MountedDom<'_>, radio: u32, step: UiFocusDirection) -> Option<u32> {
    let members = eligible_radios(view, radio);
    let current = members.iter().position(|&node| node == radio)?;
    let next = match step {
        UiFocusDirection::Right | UiFocusDirection::Down => (current + 1) % members.len(),
        UiFocusDirection::Left | UiFocusDirection::Up => {
            (current + members.len() - 1) % members.len()
        }
        _ => return None,
    };
    members.get(next).copied()
}

/// The nearest element `step`'s way by geometry, preferring the one most in
/// line with where focus is now. An element that was never laid out is nowhere,
/// so it is nowhere to go.
fn spatial(
    state: &MountedUiInstance,
    scope: u32,
    from: u32,
    step: UiFocusDirection,
) -> Option<u32> {
    let view = state.view();
    let here = state.layout_rect(from)?;
    let mut best: Option<(f32, u32)> = None;
    let mut stack = vec![scope];
    while let Some(node) = stack.pop() {
        stack.extend(view.children(node).iter().rev().copied());
        if node == from || !focus::is_focusable(view, node) {
            continue;
        }
        let Some(there) = state.layout_rect(node) else {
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
fn score(step: UiFocusDirection, here: &LayoutResult, there: &LayoutResult) -> Option<f32> {
    let here_middle = [here.x + here.width / 2.0, here.y + here.height / 2.0];
    let there_middle = [there.x + there.width / 2.0, there.y + there.height / 2.0];
    let sideways = (there_middle[0] - here_middle[0]).abs();
    let upright = (there_middle[1] - here_middle[1]).abs();
    let (along, across) = match step {
        UiFocusDirection::Left => (here.x - (there.x + there.width), upright),
        UiFocusDirection::Right => (there.x - (here.x + here.width), upright),
        UiFocusDirection::Up => (here.y - (there.y + there.height), sideways),
        UiFocusDirection::Down => (there.y - (here.y + here.height), sideways),
        UiFocusDirection::Next | UiFocusDirection::Previous => return None,
    };
    (along >= 0.0).then_some(along + ACROSS_WEIGHT * across)
}
