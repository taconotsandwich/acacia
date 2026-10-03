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
/// Tab is nobody else's key, so it walks whatever is focused.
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

/// The one canvas on a window that answers for its focus navigation: the one
/// holding focus, and where none does, the one nearest the front -- which is
/// what lets a first Tab reach a window nobody has touched yet.
pub(super) fn answering_canvas(
    store: &UiDocumentStore,
    canvases: &[acacia_core::Entity],
) -> Option<acacia_core::Entity> {
    canvases
        .iter()
        .copied()
        .find(|&entity| {
            store
                .get(entity)
                .is_some_and(|state| state.focused_node.is_some() || state.logical_focus.is_some())
        })
        .or_else(|| canvases.first().copied())
}

/// Move `state`'s focus one `step` and publish it, reporting whether focus
/// moved.
///
/// Tab is nobody else's key, so it always walks. The arrows are shared with
/// text editing and slider stepping, so a focused field and a focused slider
/// keep them and focus stays where it is.
pub(super) fn apply(
    state: &mut MountedUiInstance,
    mut stream: Option<&mut UiActionStream>,
    canvas: acacia_core::Entity,
    window: WindowId,
    modifiers: UiActionModifiers,
    step: UiFocusDirection,
) -> bool {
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
    let target = if let Some(target) = super::collection::direction(state, step) {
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
/// Both the keys and the presentation surface ask this, so a script that names
/// a direction and a person who presses one are answered from the one order.
/// What the two do not share is the key: an arrow belongs to a focused field
/// before it belongs to focus navigation, and a command naming a direction is
/// nobody else's. That is [`apply`]'s to refuse, not this.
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
    let order = tab_order(view, scope);
    let at = from.and_then(|node| order.iter().position(|&idx| idx == node));
    let next = match (step, at) {
        (UiFocusDirection::Next, Some(at)) => (at + 1) % order.len(),
        (UiFocusDirection::Next, None) => 0,
        (UiFocusDirection::Previous, Some(at)) => (at + order.len() - 1) % order.len(),
        (UiFocusDirection::Previous, None) => order.len().checked_sub(1)?,
        _ => return None,
    };
    order.get(next).copied()
}

/// The authored order within `scope`: everything that can hold focus and was
/// not written out of the walk, with a place named by `tab-index` coming ahead
/// of everything that named none.
fn tab_order(view: MountedDom<'_>, scope: u32) -> Vec<u32> {
    let mut order: Vec<((u8, i32, usize), u32)> = Vec::new();
    let mut written = 0usize;
    let mut stack = vec![scope];
    while let Some(node) = stack.pop() {
        stack.extend(view.children(node).iter().rev().copied());
        let index = focus::tab_index(view, node).unwrap_or(0);
        if index < 0
            || !focus::is_focusable(view, node)
            || (!radio_tab_stop(view, node) || !controls::panels::tab_stop(view, node))
        {
            continue;
        }
        let ranked = if index > 0 { (0, index) } else { (1, 0) };
        order.push(((ranked.0, ranked.1, written), node));
        written += 1;
    }
    order.sort_by_key(|&(ranked, _)| ranked);
    order.into_iter().map(|(_, node)| node).collect()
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
