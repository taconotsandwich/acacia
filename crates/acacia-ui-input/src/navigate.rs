//! Moving focus from the keys.
//!
//! Where a direction leads is the focus order's answer. What is left here is
//! reading the keys that ask for one: an arrow belongs to a focused field
//! before it belongs to focus, a radio group walks its own members, and Tab
//! lands on a text field with its text selected.

use acacia_core::Entity;
use acacia_ui_api::{UIActionModifiers, UIFocusDirection};

use acacia_ui_mount::systems::focus::order::{
    collection_focus_step, focus_step, is_sequential, radio_step, window_step,
};

use super::*;

/// Whether the element focus is on answers the arrow keys itself, which makes a
/// direction an edit or a step there rather than a move.
///
/// Tab walks native controls unless the element explicitly claims it.
pub(super) fn answers_directions(view: UITreeView<'_, '_>, focused: Option<Entity>) -> bool {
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
        ) || super::picker::claims_arrows(view, node)
    })
}

/// One move of a window's focus, decided before any of its canvases is routed.
#[derive(Clone, Copy)]
pub(super) struct Navigation {
    /// The canvas whose focus moves.
    pub(super) canvas: Entity,
    pub(super) step: UIFocusDirection,
    /// Where on `canvas` Tab lands, read from the window's whole order. An
    /// arrow is answered from the canvas's own layout and names nothing here.
    pub(super) to: Option<Entity>,
}

pub(super) fn canvas_covered(
    world: &World,
    store: &UIDocumentStore,
    osk: Option<&super::osk::UIOnScreenKeyboard>,
    canvas: Entity,
) -> bool {
    if focus::settle::covered(world, store, canvas) {
        return true;
    }
    let Some(osk) = osk else {
        return false;
    };
    store
        .get(canvas)
        .is_some_and(|state| osk.is_canvas_covered(state.target_window, canvas))
}

/// The move `step` makes of the focus of the window holding `canvases`, if
/// it makes one.
///
/// Tab walks the window's order, so it can leave the canvas focus is on for
/// one mounted in it or the one it is mounted in. An arrow stays on the canvas
/// focus is on.
pub(super) fn plan(
    world: &World,
    store: &UIDocumentStore,
    osk: Option<&super::osk::UIOnScreenKeyboard>,
    canvases: &[Entity],
    step: Option<UIFocusDirection>,
) -> Option<Navigation> {
    let step = step?;
    let canvas = answering_canvas(world, store, osk, canvases)?;
    if !is_sequential(step) {
        return Some(Navigation { canvas, step, to: None });
    }
    let (canvas, to) = window_step(world, store, canvas, step)?;
    Some(Navigation {
        canvas,
        step,
        to: Some(to),
    })
}

/// The one canvas on a window that answers for its focus navigation: the one
/// holding focus, and where none does, the one nearest the front -- which is
/// what lets a first Tab reach a window nobody has touched yet. A canvas a
/// host's modal scope or active modal OSK covers answers for nothing.
pub(super) fn answering_canvas(
    world: &World,
    store: &UIDocumentStore,
    osk: Option<&super::osk::UIOnScreenKeyboard>,
    canvases: &[Entity],
) -> Option<Entity> {
    let mut open = canvases
        .iter()
        .copied()
        .filter(|&entity| !canvas_covered(world, store, osk, entity));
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
    world: &mut World,
    state: &mut MountedUIInstance,
    mut stream: Option<&mut UIActionSink<'_>>,
    window: WindowId,
    modifiers: UIActionModifiers,
    navigation: Navigation,
) -> bool {
    let Navigation { canvas, step, to } = navigation;
    let (skip, tab, radio) = {
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        let disclosure_arrow = matches!(step, UIFocusDirection::Left | UIFocusDirection::Right)
            && state
                .focused_node
                .is_some_and(|node| control_kind(view, node) == Some(ControlKind::Disclosure));
        let skip = disclosure_arrow || (!is_sequential(step) && answers_directions(view, state.focused_node));
        let tab = !is_sequential(step)
            && state
                .focused_node
                .is_some_and(|node| control_kind(view, node) == Some(ControlKind::Tab));
        let radio = !is_sequential(step)
            && state
                .focused_node
                .is_some_and(|node| control_kind(view, node) == Some(ControlKind::Radio));
        (skip, tab, radio)
    };
    if skip {
        return false;
    }
    let previous_source = state.focused_node.map(|node| UIActionSource::new(world, state, node));
    let target = if let Some(to) = to {
        Some(to)
    } else if radio {
        let views = UIWorldViews::new(world);
        radio_step(views.tree(state), state.focused_node.unwrap(), step)
    } else if tab {
        let views = UIWorldViews::new(world);
        controls::panels::tab_step(views.tree(state), state.focused_node.unwrap(), step)
    } else if let Some(target) = collection_focus_step(world, state, step) {
        target
    } else if let Some(target) = super::tree::navigate(world, state, step) {
        match target {
            super::tree::Navigation::Focus(target) => target,
            super::tree::Navigation::Expanded(node, expanded) => {
                super::publish::tree_expansion(
                    world,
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
    } else {
        focus_step(world, state, step)
    };
    let Some(target) = target else {
        return false;
    };
    seat_focus(world, state, Some(target), UIFocusModality::Keyboard);
    if previous_source.as_ref().map(|source| source.element) == Some(state.identify(target)) {
        if radio && !state.is_checked(world, target) {
            super::publish::invoke(world, state, stream, canvas, window, modifiers, target, None);
            return true;
        }
        return false;
    }
    // An `<input>` Tab walks into has its whole text selected, so what is
    // typed next replaces it; a `<textarea>` keeps the caret it holds, as
    // browsers restore its selection rather than select its lines.
    let select_all = is_sequential(step) && {
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        control_kind(view, target) == Some(ControlKind::TextInput)
            && !controls::field_variant::is_multiline(view, target)
    };
    if select_all {
        field_edit::apply_op(world, state, target, TextFieldOp::SelectAll);
    }
    focus::flush_field_commit(world, state, stream.as_deref_mut(), canvas, window, modifiers);
    push_focus_change(
        world,
        state,
        stream.as_deref_mut(),
        canvas,
        window,
        modifiers,
        previous_source,
        Some(UIActionSource::new(world, state, target)),
    );
    super::collection::select(world, state, stream.as_deref_mut(), canvas, modifiers, target, true);
    if radio || tab {
        super::publish::invoke(world, state, stream, canvas, window, modifiers, target, None);
    }
    true
}
