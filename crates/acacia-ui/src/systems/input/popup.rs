//! Which popup owns a window's pointer, and what closes one.
//!
//! A popup that is up sits between a person and the document underneath it, and
//! how much of the document it takes away is the whole of what "modal" means. A
//! menu takes away nothing: press past it and the press lands where it looks
//! like it landed, and the menu goes away because it was pressed away from. A
//! modal dialog takes away everything: while it is up nothing behind it can be
//! pointed at, hovered, dragged or focused, on its own canvas or on any other
//! canvas the window holds.
//!
//! Both are one rule read in one place. The router asks this module what a
//! pointer reaches before it asks anything what the pointer means, so hover,
//! press, drag, gesture, cursor and focus all agree about what is behind a
//! modal without any of them having been told that popups exist. Focus needs no
//! rule of its own at all: an open modal popup is a focus trap, and the trap
//! machinery already keeps focus inside one and hands it back where it took it
//! from.
//!
//! The window's popups are one order, not one per canvas. A press is reported to
//! every canvas mounted on a window, so whether it landed away from the popups
//! is a question only the window can answer -- asked per canvas it would close a
//! menu with the very press that chose an item on it.

use acacia_ui_api::{
    UiActionModifiers, UiActionPayloadData, UiActionPopupClosed, UiPointerButton,
    UiPopupCloseReason,
};

use crate::popup::UiPopupBehavior;

use super::focus;
use super::frame::{KeyboardFrame, PointerFrame};
use super::*;

/// The key that closes a popup, as the device names it.
const ESCAPE: &str = "Escape";

/// One open popup on the window being routed.
#[derive(Clone, Copy)]
struct PopupFrame {
    /// The canvas it is open on.
    canvas: acacia_core::Entity,
    /// The node it projects.
    node: u32,
    /// What it owns while it is up, and what closes it.
    behavior: UiPopupBehavior,
}

/// Every popup up on one window, from the front backwards.
pub(super) struct PopupStack {
    /// The window's popups, the frontmost first.
    frames: Vec<PopupFrame>,
}

/// Read the popups one window has up, in the order a pointer meets them.
///
/// `canvases` runs from the front of the window backwards and a canvas's own
/// layer runs from the back forwards, so reading the second one backwards puts
/// the whole window into a single front-to-back order. A popup inside a subtree
/// the author has taken away is no part of it: the walks that would have drawn
/// it stop above it, so nothing can be pointing at it either.
pub(super) fn stack(store: &UiDocumentStore, canvases: &[acacia_core::Entity]) -> PopupStack {
    let mut frames = Vec::new();
    for &canvas in canvases {
        let Some(state) = store.get(canvas) else {
            continue;
        };
        let view = state.view();
        for popup in state.popups.iter().rev() {
            if !view.is_displayed(popup.node) {
                continue;
            }
            frames.push(PopupFrame {
                canvas,
                node: popup.node,
                behavior: popup.behavior,
            });
        }
    }
    PopupStack { frames }
}

impl PopupStack {
    /// What a pointer over `target` on `canvas` actually reaches.
    ///
    /// With no modal popup up a pointer reaches what it is over. With one up it
    /// reaches that popup, and everything opened over that popup, and nothing
    /// else at all -- a menu opened from inside a dialog is over the dialog in
    /// this order, and a dialog does not keep the pointer out of what it opened
    /// itself.
    pub(super) fn reached(
        &self,
        view: MountedDom<'_>,
        canvas: acacia_core::Entity,
        target: Option<u32>,
    ) -> Option<u32> {
        let Some(modal) = self.frames.iter().position(|frame| frame.behavior.modal) else {
            return target;
        };
        let node = target?;
        self.frames[..=modal]
            .iter()
            .any(|frame| frame.canvas == canvas && focus::contains(view, frame.node, node))
            .then_some(node)
    }

    /// Note what this canvas saw of the frame's presses.
    pub(super) fn note_press(
        &self,
        witness: &mut PressWitness,
        view: MountedDom<'_>,
        canvas: acacia_core::Entity,
        pointers: &[PointerFrame],
        targets: &[Option<u32>],
    ) {
        for (pointer, &target) in pointers.iter().zip(targets) {
            if !pointer
                .down
                .is_some_and(|button| button != UiPointerButton::None)
            {
                continue;
            }
            witness.pressed = true;
            witness.on_popup |= target.is_some_and(|node| {
                self.frames
                    .iter()
                    .any(|frame| frame.canvas == canvas && focus::contains(view, frame.node, node))
            });
        }
    }
}

/// What this frame's presses did to the popups on one window.
#[derive(Default)]
pub(super) struct PressWitness {
    /// Whether any canvas saw a button go down this frame.
    pressed: bool,
    /// Whether any canvas saw it go down inside an open popup.
    on_popup: bool,
}

impl PressWitness {
    /// Whether the frame's press landed away from every popup the window has.
    fn away(&self) -> bool {
        self.pressed && !self.on_popup
    }
}

/// Close the popups this frame's press and keys dismissed.
///
/// The window is closed from the front: the popup a person sees on top is the
/// one the press or the key reaches, and a popup that does not dismiss is a lid
/// rather than a hole -- what is under it stays open, because the act never got
/// past it. That is what makes a stack of menus collapse on one press away from
/// them while a dialog with a menu open inside it loses only the menu.
pub(super) fn dismiss(
    store: &mut UiDocumentStore,
    stream: &mut Option<&mut UiActionStream>,
    stack: &PopupStack,
    presses: &PressWitness,
    keyboard: &KeyboardFrame,
    window: WindowId,
    takes_keys: bool,
) {
    let escaped = takes_keys
        && keyboard
            .chords
            .iter()
            .any(|key| key.eq_ignore_ascii_case(ESCAPE));
    let away = presses.away();
    if !escaped && !away {
        return;
    }
    for frame in &stack.frames {
        let by_escape = escaped && frame.behavior.dismiss_on_escape;
        let by_press = away && frame.behavior.dismiss_on_click_away;
        if !by_escape && !by_press {
            break;
        }
        let reason = if by_escape {
            UiPopupCloseReason::Escape
        } else {
            UiPopupCloseReason::ClickAway
        };
        close(store, stream, *frame, window, keyboard.modifiers, reason);
        if escaped {
            // One press of Escape closes one popup, however many are stacked.
            break;
        }
    }
}

/// Close one popup, say why it closed, and settle the focus it was holding.
fn close(
    store: &mut UiDocumentStore,
    stream: &mut Option<&mut UiActionStream>,
    frame: PopupFrame,
    window: WindowId,
    modifiers: UiActionModifiers,
    reason: UiPopupCloseReason,
) {
    let Some(state) = store.get_mut(frame.canvas) else {
        return;
    };
    let source = UiActionSource::new(state, frame.node);
    if !state.close_popup(frame.node) {
        return;
    }
    push_ui_action(
        stream.as_mut().map(|stream| &mut **stream),
        frame.canvas,
        source,
        window,
        UiActionKind::PopupClosed,
        modifiers,
        UiActionPayloadData::PopupClosed(UiActionPopupClosed {
            popup: source.element,
            reason,
        }),
    );
    // A modal popup owned the keys, and the scope frame recording where it took
    // them from is popped by the same pass that pushed it. Settling here rather
    // than leaving it to next frame's pass means the popup and the focus it
    // borrowed go away together, so nothing is ever focused inside a popup that
    // has closed.
    focus::settle_state(
        state,
        stream.as_mut().map(|stream| &mut **stream),
        frame.canvas,
        modifiers,
    );
}
