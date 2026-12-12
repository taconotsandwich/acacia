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
    UiActionModifiers, UiActionPayloadData, UiActionPopup, UiEventId, UiEventPhase, UiPopupPlacement, UiPopupReason,
};

use crate::action_events::UiActionSink;
use crate::mounted::{MountedUiInstance, UiDocumentStore};
use crate::popup::{UiPopupAnchor, UiPopupBehavior, authored};

use super::{UiActionSource, push_ui_event};

/// Open and close the popups the document says are open or closed.
///
/// It runs before the frame's style resolves, so a popup that opened is laid
/// out and drawn on the frame that opened it rather than a frame later, and one
/// that closed leaves the flow at once.
pub fn ui_popup_state_system(world: &mut World) {
    let resources = world.resources();
    let mut stream_queue = resources.borrow_mut::<acacia_events::EngineEventQueue>();
    let mut stream = stream_queue.as_deref_mut().map(crate::action_events::UiActionSink::new);
    let Some(mut store) = resources.borrow_mut::<UiDocumentStore>() else {
        return;
    };
    for (&canvas, state) in store.iter_mut() {
        reconcile(state, stream.as_mut(), canvas);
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
    super::focus::settle::settle_focus_after_layout(world);
}

/// Bring one canvas's layer into line with what its popup elements say, and
/// show each of them exactly while it is up.
fn reconcile(state: &mut MountedUiInstance, mut stream: Option<&mut UiActionSink<'_>>, canvas: Entity) {
    let mut cursor = 0u32;
    while let Some(node) = state.next_live_index(cursor) {
        cursor = node + 1;
        if authored::tag(state.view(), node).is_none() {
            continue;
        }
        let up = state.popups.is_open(node);
        match (authored::is_open(state.view(), node), up) {
            (true, false) => {
                open(state, stream.as_deref_mut(), canvas, node, UiActionModifiers::default());
            }
            (false, true) => {
                close(
                    state,
                    stream.as_deref_mut(),
                    canvas,
                    node,
                    UiPopupReason::Programmatic,
                    UiActionModifiers::default(),
                );
            }
            _ => {}
        }
    }
    crate::systems::controls::panels::flush_toggle_events(state, stream, canvas, UiActionModifiers::default());
}

/// What one open asks for: where the popup goes, what it belongs to, why it is
/// opening, and what it owns while it is up.
///
/// It is one record because the five answers are decided together and used
/// together. `within` is the node the popup was raised from -- the anchor it
/// opens against, or the box a gesture pressed -- and is what decides which
/// popup, if any, owns this one.
#[derive(Clone, Copy)]
pub struct PopupOpening {
    /// What the popup is placed against.
    pub anchor: UiPopupAnchor,
    /// The node it was raised from, whose innermost popup owns it.
    pub within: Option<u32>,
    /// Why it is opening.
    pub reason: UiPopupReason,
    /// Where it opens relative to its anchor.
    pub placement: UiPopupPlacement,
    /// What it owns while it is up, and what closes it.
    pub behavior: UiPopupBehavior,
}

impl PopupOpening {
    /// What the document says about opening `node`.
    ///
    /// A popup that names nothing to open against opens against the canvas
    /// itself, which is the only box a popup with no anchor can be placed by.
    /// Collision handling then settles it, so it lands somewhere on screen
    /// rather than nowhere.
    pub fn authored(state: &MountedUiInstance, node: u32, reason: UiPopupReason) -> Self {
        Self::with_behavior(state, node, reason, authored::behavior(state.view(), node))
    }

    /// What the document says about opening `node` as a modal popup (`open_modal`,
    /// `TryOpenModal`, `command="show-modal"`).
    pub fn authored_modal(state: &MountedUiInstance, node: u32, reason: UiPopupReason) -> Self {
        Self::with_behavior(state, node, reason, authored::modal_behavior(state.view(), node))
    }

    fn with_behavior(state: &MountedUiInstance, node: u32, reason: UiPopupReason, behavior: UiPopupBehavior) -> Self {
        let anchor = authored::anchor(state, node).unwrap_or(UiPopupAnchor::Element(state.root()));
        Self {
            anchor,
            within: match anchor {
                UiPopupAnchor::Element(anchor) => Some(anchor),
                UiPopupAnchor::Point(_) => None,
            },
            reason,
            placement: authored::placement(state.view(), node),
            behavior,
        }
    }
}

/// Open one popup the way it is written, and say that it opened.
pub fn open(
    state: &mut MountedUiInstance,
    stream: Option<&mut UiActionSink<'_>>,
    canvas: Entity,
    node: u32,
    modifiers: UiActionModifiers,
) -> bool {
    let opening = PopupOpening::authored(state, node, UiPopupReason::Programmatic);
    open_as(state, stream, canvas, node, opening, modifiers)
}

/// Open one popup as `opening` asks, and say that it opened. Answers whether
/// anything changed.
pub fn open_as(
    state: &mut MountedUiInstance,
    mut stream: Option<&mut UiActionSink<'_>>,
    canvas: Entity,
    node: u32,
    opening: PopupOpening,
    modifiers: UiActionModifiers,
) -> bool {
    // A menu or a dialog raised over a hint is what the person is reading
    // now: the hint goes, and stays gone until the pointer rests on something
    // else.
    if let Some(hover) = state.tooltip_hover.as_mut().filter(|hover| hover.tooltip != node) {
        hover.dismissed = true;
        let tooltip = hover.tooltip;
        if state.popups.is_open(tooltip) {
            close(
                state,
                stream.as_deref_mut(),
                canvas,
                tooltip,
                UiPopupReason::Replaced,
                modifiers,
            );
        }
    }
    // A popup raised where a pointer was belongs to whatever the pointer was
    // in, so an anchor of no element still finds the popup it hangs off.
    let owner = opening.within.and_then(|node| state.innermost_popup(node));
    if !state.popups.is_open(node) && authored::is_auto_popover(state.view(), node) {
        hide_other_auto_popovers(state, stream.as_deref_mut(), canvas, node, owner, modifiers);
    }
    if !state.open_popup_owned(node, opening.anchor, opening.placement, opening.behavior, owner) {
        return false;
    }
    // A `title` hint is the runtime's own, like a browser's: it raises no
    // `toggle` an author could listen for.
    if state.tooltip_owner(node).is_some() || state.view().is_picker_node(node) {
        return true;
    }
    let reported = crate::systems::controls::select::popup_owner(state.view(), node).unwrap_or(node);
    let source = UiActionSource::new(state, reported);
    let element = source.element;
    push_ui_event(
        state,
        stream,
        canvas,
        source,
        state.target_window,
        UiEventId::Popup.at(UiEventPhase::Start),
        modifiers,
        UiActionPayloadData::Popup(UiActionPopup {
            popup: element,
            reason: opening.reason,
        }),
    );
    true
}

/// Close every open auto popover that is not an ancestor of `node`, which is
/// what showing an auto popover does first (HTML §6.12.2, "hide all popovers
/// until" its topmost popover ancestor). Its ancestors are the popups it is
/// written inside and the one it is opened from, `owner`, with each of their
/// owners in turn. Manual and hint popovers, dialogs and menus stay.
fn hide_other_auto_popovers(
    state: &mut MountedUiInstance,
    mut stream: Option<&mut UiActionSink<'_>>,
    canvas: Entity,
    node: u32,
    owner: Option<u32>,
    modifiers: UiActionModifiers,
) {
    let written_in = state
        .view()
        .parent(node)
        .and_then(|parent| state.innermost_popup(parent));
    let mut ancestors = Vec::new();
    for start in [owner, written_in] {
        let mut current = start;
        while let Some(popup) = current.filter(|popup| !ancestors.contains(popup)) {
            ancestors.push(popup);
            current = state.popups.entry(popup).and_then(|open| open.owner);
        }
    }
    let others: Vec<u32> = state
        .popups
        .iter()
        .map(|open| open.node)
        .filter(|&open| !ancestors.contains(&open) && authored::is_auto_popover(state.view(), open))
        .collect();
    for other in others {
        if state.popups.is_open(other) {
            close(
                state,
                stream.as_deref_mut(),
                canvas,
                other,
                UiPopupReason::Replaced,
                modifiers,
            );
        }
    }
}

/// Close one popup and everything it opened, saying why each went.
///
/// The popup that was asked for closes for the stated reason and the ones it
/// opened close because it did: a submenu is not escaped or pressed away from,
/// it goes because the menu it hangs off went.
pub fn close(
    state: &mut MountedUiInstance,
    mut stream: Option<&mut UiActionSink<'_>>,
    canvas: Entity,
    node: u32,
    reason: UiPopupReason,
    modifiers: UiActionModifiers,
) -> bool {
    let window = state.target_window;
    let sources: Vec<(u32, UiActionSource)> = state
        .popups
        .owned_by(node)
        .into_iter()
        .chain(std::iter::once(node))
        .map(|node| {
            let reported = crate::systems::controls::select::popup_owner(state.view(), node).unwrap_or(node);
            (node, UiActionSource::new(state, reported))
        })
        .collect();
    let closed = state.close_popup_tree(node);
    for (popup, source) in sources.iter().filter(|(popup, _)| {
        closed.contains(popup) && state.tooltip_owner(*popup).is_none() && !state.view().is_picker_node(*popup)
    }) {
        let reason = if *popup == node {
            reason
        } else {
            UiPopupReason::OwnerUnmounted
        };
        push_ui_event(
            state,
            stream.as_deref_mut(),
            canvas,
            source.clone(),
            window,
            UiEventId::Popup.at(UiEventPhase::End),
            modifiers,
            UiActionPayloadData::Popup(UiActionPopup {
                popup: source.element,
                reason,
            }),
        );
    }
    crate::systems::controls::picker::closed(state, stream.as_deref_mut(), canvas, node, &closed, reason, modifiers);
    super::focus::settle::settle_state(state, stream, canvas, modifiers);
    !closed.is_empty()
}
