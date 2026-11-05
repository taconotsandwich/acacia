//! The passes that keep the popup layer saying what the document says, and put
//! every open popup where it belongs.
//!
//! A popup is up or it is not, and that is one fact rather than two. The
//! document states it as `open` on the popup element and the layer projects
//! whatever is open, so this pass reconciles the two: a document mounted with a
//! dialog written open opens it, a script that writes `open` opens or closes
//! one by saying so, and a popup the router closed says so in the same place a
//! reader looks for it. Nothing keeps a second answer about what is up.
//!
//! It is also what makes the three popup tags mean anything. A `tooltip`, a
//! `context-menu` and a `dialog` are written among the boxes they stand over,
//! and an author who wrote one did not write a box to be laid out in the flow:
//! a popup element is shown exactly while it is up, through the runtime's own
//! visibility gate, so a closed one takes no space and is drawn nowhere.

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_api::{
    UiActionModifiers, UiActionPayloadData, UiActionPopupClosed, UiActionPopupOpened,
    UiPopupCloseReason, UiPopupOpenReason, UiPopupPlacement,
};

use crate::action_stream::UiActionStream;
use crate::mounted::{MountedUiInstance, UiDocumentStore};
use crate::popup::{UiPopupAnchor, UiPopupBehavior, authored};

use super::{UiActionKind, UiActionSource, push_ui_action};

/// Open and close the popups the document says are open or closed.
///
/// It runs before the frame's style resolves, so a popup that opened is laid
/// out and drawn on the frame that opened it rather than a frame later, and one
/// that closed leaves the flow at once.
pub fn ui_popup_state_system(world: &mut World) {
    let resources = world.resources();
    let mut stream = resources.borrow_mut::<UiActionStream>();
    let Some(mut store) = resources.borrow_mut::<UiDocumentStore>() else {
        return;
    };
    for (&canvas, state) in store.iter_mut() {
        reconcile(state, stream.as_deref_mut(), canvas);
    }
}

/// Place the open popups of every canvas.
pub fn ui_popup_placement_system(world: &mut World) {
    let Some(mut store) = world.resources().borrow_mut::<UiDocumentStore>() else {
        return;
    };
    for (_entity, state) in store.iter_mut() {
        state.place_open_popups();
    }
    drop(store);
    super::input::settle_focus_after_layout(world);
}

/// Bring one canvas's layer into line with what its popup elements say, and
/// show each of them exactly while it is up.
fn reconcile(
    state: &mut MountedUiInstance,
    mut stream: Option<&mut UiActionStream>,
    canvas: Entity,
) {
    let elements: Vec<u32> = (0..state.view().len() as u32)
        .filter(|&node| authored::tag(state.view(), node).is_some())
        .collect();
    for &node in &elements {
        let up = state.popups.is_open(node);
        match (authored::is_open(state.view(), node), up) {
            (true, false) => {
                open(
                    state,
                    stream.as_deref_mut(),
                    canvas,
                    node,
                    UiActionModifiers::default(),
                );
            }
            (false, true) => {
                close(
                    state,
                    stream.as_deref_mut(),
                    canvas,
                    node,
                    UiPopupCloseReason::Programmatic,
                    UiActionModifiers::default(),
                );
            }
            _ => {}
        }
    }
}

/// What one open asks for: where the popup goes, what it belongs to, why it is
/// opening, and what it owns while it is up.
///
/// It is one record because the five answers are decided together and used
/// together. `within` is the node the popup was raised from -- the anchor it
/// opens against, or the box a gesture pressed -- and is what decides which
/// popup, if any, owns this one.
#[derive(Clone, Copy)]
pub(crate) struct PopupOpening {
    /// What the popup is placed against.
    pub(crate) anchor: UiPopupAnchor,
    /// The node it was raised from, whose innermost popup owns it.
    pub(crate) within: Option<u32>,
    /// Why it is opening.
    pub(crate) reason: UiPopupOpenReason,
    /// Where it opens relative to its anchor.
    pub(crate) placement: UiPopupPlacement,
    /// What it owns while it is up, and what closes it.
    pub(crate) behavior: UiPopupBehavior,
}

impl PopupOpening {
    /// What the document says about opening `node`.
    ///
    /// A popup that names nothing to open against opens against the canvas
    /// itself, which is the only box a popup with no anchor can be placed by.
    /// Collision handling then settles it, so it lands somewhere on screen
    /// rather than nowhere.
    pub(crate) fn authored(
        state: &MountedUiInstance,
        node: u32,
        reason: UiPopupOpenReason,
    ) -> Self {
        let anchor = authored::anchor(state, node).unwrap_or(UiPopupAnchor::Element(state.root()));
        Self {
            anchor,
            within: match anchor {
                UiPopupAnchor::Element(anchor) => Some(anchor),
                UiPopupAnchor::Point(_) => None,
            },
            reason,
            placement: authored::placement(state.view(), node),
            behavior: authored::behavior(state.view(), node),
        }
    }
}

/// Open one popup the way it is written, and say that it opened.
pub(crate) fn open(
    state: &mut MountedUiInstance,
    stream: Option<&mut UiActionStream>,
    canvas: Entity,
    node: u32,
    modifiers: UiActionModifiers,
) -> bool {
    let opening = PopupOpening::authored(state, node, UiPopupOpenReason::Programmatic);
    open_as(state, stream, canvas, node, opening, modifiers)
}

/// Open one popup as `opening` asks, and say that it opened. Answers whether
/// anything changed.
pub(crate) fn open_as(
    state: &mut MountedUiInstance,
    mut stream: Option<&mut UiActionStream>,
    canvas: Entity,
    node: u32,
    opening: PopupOpening,
    modifiers: UiActionModifiers,
) -> bool {
    // A menu or a dialog raised over a hint is what the person is reading
    // now: the hint goes, and stays gone until the pointer rests on something
    // else.
    if let Some(hover) = state
        .tooltip_hover
        .as_mut()
        .filter(|hover| hover.tooltip != node)
    {
        hover.dismissed = true;
        let tooltip = hover.tooltip;
        if state.popups.is_open(tooltip) {
            close(
                state,
                stream.as_deref_mut(),
                canvas,
                tooltip,
                UiPopupCloseReason::Replaced,
                modifiers,
            );
        }
    }
    // A popup raised where a pointer was belongs to whatever the pointer was
    // in, so an anchor of no element still finds the popup it hangs off.
    let owner = opening.within.and_then(|node| state.innermost_popup(node));
    if !state.open_popup_owned(
        node,
        opening.anchor,
        opening.placement,
        opening.behavior,
        owner,
    ) {
        return false;
    }
    let source = UiActionSource::new(state, node);
    let element = source.element;
    push_ui_action(
        stream,
        canvas,
        source,
        state.target_window,
        UiActionKind::PopupOpened,
        modifiers,
        UiActionPayloadData::PopupOpened(UiActionPopupOpened {
            popup: element,
            reason: opening.reason,
        }),
    );
    true
}

/// Close one popup and everything it opened, saying why each went.
///
/// The popup that was asked for closes for the stated reason and the ones it
/// opened close because it did: a submenu is not escaped or pressed away from,
/// it goes because the menu it hangs off went.
pub(crate) fn close(
    state: &mut MountedUiInstance,
    mut stream: Option<&mut UiActionStream>,
    canvas: Entity,
    node: u32,
    reason: UiPopupCloseReason,
    modifiers: UiActionModifiers,
) -> bool {
    let window = state.target_window;
    let sources: Vec<(u32, UiActionSource)> = state
        .popups
        .owned_by(node)
        .into_iter()
        .chain(std::iter::once(node))
        .map(|node| (node, UiActionSource::new(state, node)))
        .collect();
    let closed = state.close_popup_tree(node);
    for (popup, source) in sources.iter().filter(|(popup, _)| closed.contains(popup)) {
        let reason = if *popup == node {
            reason
        } else {
            UiPopupCloseReason::OwnerUnmounted
        };
        push_ui_action(
            stream.as_deref_mut(),
            canvas,
            source.clone(),
            window,
            UiActionKind::PopupClosed,
            modifiers,
            UiActionPayloadData::PopupClosed(UiActionPopupClosed {
                popup: source.element,
                reason,
            }),
        );
    }
    super::input::settle_popup_focus(state, stream, canvas, modifiers);
    !closed.is_empty()
}
