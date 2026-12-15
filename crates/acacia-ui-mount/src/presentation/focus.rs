//! Where keyboard focus is, and moving it.
//!
//! Focus is one seat per mounted document. Asking for it here is the same
//! change a click or a screen reader makes: the same reducer seats it, the same
//! blur/focus pair is published, and the same elements can hold it. There is no
//! way in here to focus something a person could not focus.
//!
//! What may hold focus is what the focus model says may hold it: an element
//! that named its place in the tab order, and every enabled native control.
//! Moving focus walks the same two orders the keys walk
//! -- the authored one and the laid-out one -- so a command and a key never
//! disagree about a document.

use acacia_core::Entity;
use acacia_ui_api::{UIActionModifiers, UICommandError, UIElementId, UIFocusDirection};

use super::{element_of, element_owner};
use crate::action_events::{UIActionSink, UIActionSource};
use crate::systems::UIFocusModality;
use crate::systems::focus::order::focus_step;
use crate::systems::focus::{focus_target, push_focus_change, seat_focus};
use crate::{MountedUIInstance, UIDocumentStore};

/// Whether `element` contains UI focus, including canvases mounted inside it.
pub fn presentation_focus_within(store: &UIDocumentStore, element: UIElementId) -> Result<bool, UICommandError> {
    element_owner(store, element)?;
    Ok(focus_paths(store).iter().any(|path| path.contains(element)))
}

pub struct FocusPath {
    pub focused: UIElementId,
    ancestors: Vec<(Entity, UIElementId)>,
}

impl FocusPath {
    pub fn contains(&self, element: UIElementId) -> bool {
        self.ancestors.iter().any(|(_, ancestor)| *ancestor == element)
    }

    pub fn contains_canvas(&self, canvas: Entity) -> bool {
        self.ancestors.iter().any(|(owner, _)| *owner == canvas)
    }
}

/// The composed ancestry of each focused control. A mounted canvas continues
/// at the element that hosts it, so an undeclared child control still belongs
/// to its host's focus scope.
pub fn focus_paths(store: &UIDocumentStore) -> Vec<FocusPath> {
    store
        .iter()
        .filter_map(|(&canvas, state)| {
            let mut node = state.focused_node?;
            let focused = state.identify(node);
            let mut canvas = canvas;
            let mut ancestors = Vec::new();
            let mut visited = Vec::new();
            loop {
                if visited.contains(&canvas) {
                    break;
                }
                visited.push(canvas);
                let state = store.get(canvas)?;
                loop {
                    ancestors.push((canvas, state.identify(node)));
                    let Some(parent) = state.view().parent(node) else {
                        break;
                    };
                    node = parent;
                }
                let Some(mount) = state.mount.filter(|mount| mount.placement.is_some()) else {
                    break;
                };
                let Some(host) = store.get(mount.target.host) else {
                    break;
                };
                let Ok(host_node) = host.resolve(mount.target.element) else {
                    break;
                };
                canvas = mount.target.host;
                node = host_node;
            }
            Some(FocusPath { focused, ancestors })
        })
        .collect()
}

/// Seat keyboard focus on the control `element` names, or on the control that
/// holds it when `element` names one of its parts.
///
/// Returns whether focus moved: asking for the focus an element already holds
/// changes nothing and publishes nothing. An element that cannot hold focus --
/// a plain element, a disabled control, one inside a hidden subtree -- refuses
/// the write, and focus stays where it was.
pub fn try_presentation_focus(
    state: &mut MountedUIInstance,
    stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    element: UIElementId,
) -> Result<bool, UICommandError> {
    let node = element_of(state, element)?;
    crate::systems::style::settle_pending_styles(state);
    // The nearest element that can hold focus at or above the one named, which
    // is the same one a press there would focus, and nothing where there is
    // none: a plain element, a disabled control, one inside a hidden subtree.
    let target = focus_target(state.view(), node).ok_or(UICommandError::PropertyNotWritable)?;
    Ok(seat(state, stream, canvas, Some(target)))
}

/// Take keyboard focus off whatever holds it.
///
/// Returns whether focus moved; a document that had none is already clear.
pub fn clear_presentation_focus(
    state: &mut MountedUIInstance,
    stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
) -> bool {
    seat(state, stream, canvas, None)
}

/// Move focus one step in `direction`, reporting where it landed.
///
/// This is the move a key makes, asked for by name. `Next` and `Previous` walk
/// the authored order, with `tabindex` naming a place ahead of it and a
/// negative index out of it; the four directions walk the laid-out one, or
/// whatever `nav-left` and its three siblings name instead. A modal
/// scope owns both, so a move never leaves an open dialog. Where the walk comes
/// back to the element that already holds focus -- a scope with one focusable
/// element in it -- that is no move, and nothing is published.
///
/// What a key would refuse and this does not is the key itself: an arrow
/// belongs to a focused text field before it belongs to focus navigation, and a
/// command naming a direction is nobody else's. Where focus may go is the
/// document's answer, and it is the same one either way.
pub fn move_presentation_focus(
    state: &mut MountedUIInstance,
    stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    direction: UIFocusDirection,
) -> Option<UIElementId> {
    crate::systems::style::settle_pending_styles(state);
    let previous = state.focused_node.map(|node| UIActionSource::new(state, node));
    let target = crate::systems::focus::order::collection_focus_step(state, direction)
        .unwrap_or_else(|| focus_step(state, direction))?;
    seat_focus(state, Some(target), UIFocusModality::Programmatic);
    let next = UIActionSource::new(state, target);
    let element = next.element;
    if previous.as_ref().map(|source| source.element) == Some(element) {
        return None;
    }
    let mut stream = stream;
    crate::systems::focus::flush_field_commit(
        state,
        stream.as_deref_mut(),
        canvas,
        state.target_window,
        UIActionModifiers::EMPTY,
    );
    push_focus_change(
        state,
        stream,
        canvas,
        state.target_window,
        UIActionModifiers::EMPTY,
        previous,
        Some(next),
    );
    Some(element)
}

/// Seat focus and publish the blur/focus pair the move produced.
fn seat(
    state: &mut MountedUIInstance,
    mut stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    target: Option<u32>,
) -> bool {
    let Some(previous) = seat_focus(state, target, UIFocusModality::Programmatic) else {
        return false;
    };
    let window = state.target_window;
    crate::systems::focus::flush_field_commit(state, stream.as_deref_mut(), canvas, window, UIActionModifiers::EMPTY);
    push_focus_change(
        state,
        stream,
        canvas,
        window,
        UIActionModifiers::EMPTY,
        previous.map(|node| UIActionSource::new(state, node)),
        target.map(|node| UIActionSource::new(state, node)),
    );
    true
}
