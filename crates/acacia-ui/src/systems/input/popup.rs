//! Which popup owns a window's pointer, and what closes one.
//!
//! A popup that is up sits between a person and the document underneath it, and
//! how much of the document it takes away is the whole of what "modal" means. A
//! menu takes away the press that closes it: press past it and the menu goes
//! away because it was pressed away from, and the press reaches nothing else.
//! What the menu was opened from keeps answering -- a menu bar's title, a
//! select, the area a context menu belongs to -- the way Slint hands a press
//! past its menus to the item they were opened from. Hover is never taken. A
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
    UiActionCommand, UiActionId, UiActionModifiers, UiActionPayloadData, UiOptionValue,
    UiPointerButton, UiPopupReason,
};

use acacia_ui_style::Visibility;

use acacia_ui_mount::popup::{TooltipHover, UiPopupAnchor, UiPopupBehavior, UiPopupTag, authored};
use acacia_ui_mount::systems::popup::{self as manager, PopupOpening};

use super::focus;
use super::frame::{KeyboardFrame, PointerFrame};
use super::*;

/// The key that closes a popup, as the device names it.
const ESCAPE: &str = "Escape";

/// What a control inside a popup is written as when invoking it ends the popup.
const SUBMISSION_TYPE: &str = "type";

/// One open popup on the window being routed.
#[derive(Clone, Copy)]
struct PopupFrame {
    /// The canvas it is open on.
    canvas: acacia_core::Entity,
    /// The node it projects.
    node: u32,
    /// What it owns while it is up, and what closes it.
    behavior: UiPopupBehavior,
    /// The element it was opened against. A press there is the popup's own,
    /// the way pressing a menu's title or a select's box is.
    anchor: Option<u32>,
    /// The element it is the context menu of. A press there reaches what it
    /// landed on and still closes the menu, unless it raised the menu again.
    area: Option<u32>,
    /// Whether it takes the presses that land away from every popup. A
    /// tooltip explains what is under the pointer rather than standing in
    /// front of it, so it takes none.
    takes_presses: bool,
    /// Whether it is a tooltip, which lies over the document without covering
    /// it: a press or a key that leaves it up still reaches what is under it.
    tooltip: bool,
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
            let area = authored::context_target(state, popup.node);
            let anchor = match popup.anchor {
                UiPopupAnchor::Element(node) if Some(node) != area => Some(node),
                _ => None,
            };
            let tooltip = authored::tag(view, popup.node) == Some(UiPopupTag::Tooltip);
            frames.push(PopupFrame {
                canvas,
                node: popup.node,
                behavior: popup.behavior,
                anchor,
                area,
                takes_presses: popup.behavior.dismiss_on_click_away && !tooltip,
                tooltip,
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

    /// Take the presses a light-dismiss popup takes from what they landed on.
    ///
    /// A press away from an open menu closes it and goes nowhere else: nothing
    /// under it is pressed, focused, dragged or given a context menu of its
    /// own. A press on a popup, on what one was opened against or in the area
    /// one is the context menu of keeps its target. Hover is read before this,
    /// so the pointer stays over what it is over.
    pub(super) fn take_presses(
        &self,
        view: MountedDom<'_>,
        canvas: acacia_core::Entity,
        pointers: &[PointerFrame],
        targets: &mut [Option<u32>],
    ) {
        if !self.frames.iter().any(|frame| frame.takes_presses) {
            return;
        }
        for (pointer, target) in pointers.iter().zip(targets.iter_mut()) {
            if pointer
                .down
                .is_none_or(|button| button == UiPointerButton::None)
            {
                continue;
            }
            let kept = target.is_some_and(|node| {
                self.on_popup(view, canvas, node) || self.in_area(view, canvas, node)
            });
            if !kept {
                *target = None;
            }
        }
    }

    /// Whether `node` on `canvas` sits on an open popup, on the select one
    /// belongs to, or on the element a light-dismiss one was opened against: a
    /// press there is the popup's own, not a press away from it.
    fn on_popup(&self, view: MountedDom<'_>, canvas: acacia_core::Entity, node: u32) -> bool {
        self.frames.iter().any(|frame| {
            frame.canvas == canvas
                && (focus::contains(view, frame.node, node)
                    || (frame.takes_presses
                        && frame
                            .anchor
                            .is_some_and(|anchor| focus::contains(view, anchor, node)))
                    || controls::select::popup_owner(view, frame.node)
                        .is_some_and(|select| focus::contains(view, select, node)))
        })
    }

    /// Whether `node` on `canvas` sits in the area an open context menu is the
    /// menu of.
    fn in_area(&self, view: MountedDom<'_>, canvas: acacia_core::Entity, node: u32) -> bool {
        self.frames.iter().any(|frame| {
            frame.canvas == canvas
                && frame
                    .area
                    .is_some_and(|area| focus::contains(view, area, node))
        })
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
            if pointer
                .down
                .is_none_or(|button| button == UiPointerButton::None)
            {
                continue;
            }
            witness.pressed = true;
            witness.on_popup |= target.is_some_and(|node| self.on_popup(view, canvas, node));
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
    /// Whether the press raised a popup of its own. A secondary press that
    /// opened a context menu is not a press away from the popups: it is what
    /// put one of them there.
    raised: bool,
}

impl PressWitness {
    /// Whether the frame's press landed away from every popup the window has.
    fn away(&self) -> bool {
        self.pressed && !self.on_popup && !self.raised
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
    takes_keys: bool,
) {
    let escaped = takes_keys
        && keyboard
            .chords
            .iter()
            .any(|key| key.key.eq_ignore_ascii_case(ESCAPE));
    let away = presses.away();
    if !escaped && !away {
        return;
    }
    for frame in &stack.frames {
        let by_escape = escaped && frame.behavior.dismiss_on_escape;
        let by_press = away && frame.behavior.dismiss_on_click_away;
        if !by_escape && !by_press {
            if frame.tooltip {
                continue;
            }
            break;
        }
        let reason = if by_escape {
            UiPopupReason::Escape
        } else {
            UiPopupReason::ClickAway
        };
        close(store, stream, *frame, keyboard.modifiers, reason);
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
    modifiers: UiActionModifiers,
    reason: UiPopupReason,
) {
    let Some(state) = store.get_mut(frame.canvas) else {
        return;
    };
    manager::close(
        state,
        stream.as_mut().map(|stream| &mut **stream),
        frame.canvas,
        frame.node,
        reason,
        modifiers,
    );
}

/// What the primary pointer is doing on one canvas, in the terms a popup
/// trigger reads: what it is over, where it is, and what it pressed.
#[derive(Clone, Copy)]
pub(super) struct Pointing {
    /// The node the pointer is over, after the modal gate had its say.
    pub(super) hovered: Option<u32>,
    /// The node the pointer belongs to: the one a held button pressed,
    /// wherever the pointer has travelled since, or else the one it is over.
    pub(super) bound: Option<u32>,
    /// Where it is, in canvas coordinates.
    pub(super) position: Option<[f32; 2]>,
    /// The button it pressed this frame, if it pressed one.
    pub(super) down: Option<UiPointerButton>,
}

/// Open the popups this frame's pointer asked for on one canvas.
///
/// Two gestures raise a popup without anything being told to: resting on what a
/// tooltip explains, and pressing the secondary button on what a context menu
/// belongs to. Both are read here, where the pointer is, and both open through
/// the one manager -- so a tooltip and a context menu own, place and dismiss by
/// the same rules as a popup a command opened.
pub(super) fn triggers(
    state: &mut MountedUiInstance,
    mut stream: Option<&mut UiActionStream>,
    witness: &mut PressWitness,
    canvas: acacia_core::Entity,
    pointing: Pointing,
    modifiers: UiActionModifiers,
    now: f64,
) {
    tooltips(
        state,
        stream.as_deref_mut(),
        canvas,
        pointing,
        modifiers,
        now,
    );
    context_menu(state, stream, witness, canvas, pointing, modifiers);
}

/// Show the tooltip the pointer has been resting on long enough, and take away
/// the one it has left.
///
/// The wait is what makes a tooltip a tooltip: a hint that appears the instant
/// the pointer crosses it is noise, and one that stays after the pointer has
/// gone is a lie. Both ends are the same fact -- where the pointer has been
/// resting since -- so both are decided from it. A pointer holding what it
/// pressed is still resting there, wherever it travels, so the hint of a
/// control being pressed stays and nothing it is dragged over raises its own.
fn tooltips(
    state: &mut MountedUiInstance,
    mut stream: Option<&mut UiActionStream>,
    canvas: acacia_core::Entity,
    pointing: Pointing,
    modifiers: UiActionModifiers,
    now: f64,
) {
    let wanted = pointing.bound.and_then(|node| tooltip_for(state, node));
    if let Some(hover) = state
        .tooltip_hover
        .filter(|hover| wanted != Some(hover.tooltip))
    {
        // The pointer has left. A tooltip that was up goes with it, and one
        // that was still waiting never arrives.
        manager::close(
            state,
            stream.as_deref_mut(),
            canvas,
            hover.tooltip,
            UiPopupReason::Cancel,
            modifiers,
        );
        state.tooltip_hover = None;
    }
    let Some(tooltip) = wanted else {
        state.tooltip_hover = None;
        return;
    };
    let hover = *state.tooltip_hover.get_or_insert(TooltipHover {
        tooltip,
        since: now,
        dismissed: false,
    });
    if hover.dismissed
        || state.popups.is_open(tooltip)
        || now - hover.since < authored::tooltip_delay(state.view(), tooltip)
    {
        return;
    }
    let opening = PopupOpening::authored(state, tooltip, UiPopupReason::Hover);
    manager::open_as(state, stream, canvas, tooltip, opening, modifiers);
}

/// How long the tooltip the pointer rests on still waits before it opens, in
/// seconds, when one is waiting. Nothing but time opens it, so the frame it
/// opens on has to be asked for ahead.
pub(super) fn tooltip_wait(state: &MountedUiInstance, now: f64) -> Option<f64> {
    let hover = state.tooltip_hover?;
    if hover.dismissed || state.popups.is_open(hover.tooltip) {
        return None;
    }
    let wait = hover.since + authored::tooltip_delay(state.view(), hover.tooltip) - now;
    (wait > 0.0).then_some(wait)
}

/// The tooltip the pointer is inside the anchor of, innermost first.
///
/// An anchor nested inside another anchor explains something more particular,
/// so the tooltip of the box the pointer is actually in wins over the tooltip
/// of the panel around it. A tooltip its author has hidden, by the runtime
/// gate or by `visibility`, or whose words are all empty, has nothing to say
/// and does not stand in the way of the one around it.
fn tooltip_for(state: &MountedUiInstance, hovered: u32) -> Option<u32> {
    let view = state.view();
    let mut nearest: Option<(usize, u32)> = None;
    for node in 0..view.len() as u32 {
        if authored::tag(view, node) != Some(UiPopupTag::Tooltip)
            || !view.is_visible(node)
            || view.style(node).visibility == Visibility::Hidden
        {
            continue;
        }
        let Some(UiPopupAnchor::Element(anchor)) = authored::anchor(state, node) else {
            continue;
        };
        let Some(steps) = steps_up(view, anchor, hovered) else {
            continue;
        };
        if nearest.is_none_or(|(nearest, _)| steps < nearest) && says_something(view, node) {
            nearest = Some((steps, node));
        }
    }
    nearest.map(|(_, node)| node)
}

/// Whether `node` or anything inside it has words to show. A hint bound to
/// words that are empty for now, such as a row with nothing to report, has
/// nothing to say until they are filled in.
fn says_something(view: MountedDom<'_>, node: u32) -> bool {
    view.text(node).is_some_and(|text| !text.trim().is_empty())
        || view
            .children(node)
            .iter()
            .any(|&child| says_something(view, child))
}

/// How far `node` sits below `ancestor`, or `None` where it does not sit under
/// it at all.
fn steps_up(view: MountedDom<'_>, ancestor: u32, node: u32) -> Option<usize> {
    let mut steps = 0;
    let mut current = Some(node);
    while let Some(idx) = current {
        if idx == ancestor {
            return Some(steps);
        }
        steps += 1;
        current = view.parent(idx);
    }
    None
}

/// Raise the context menu of what the secondary button was pressed on, where it
/// was pressed.
///
/// The menu opens at the pointer rather than against the element, because what
/// a person asked about is the place they pressed. Only one context menu is up
/// at a time: pressing again somewhere else replaces the one before it, which
/// is the same menu answering about somewhere else rather than two menus
/// disagreeing about what was asked.
fn context_menu(
    state: &mut MountedUiInstance,
    mut stream: Option<&mut UiActionStream>,
    witness: &mut PressWitness,
    canvas: acacia_core::Entity,
    pointing: Pointing,
    modifiers: UiActionModifiers,
) {
    let (Some(UiPointerButton::Secondary), Some(target), Some(position)) =
        (pointing.down, pointing.hovered, pointing.position)
    else {
        return;
    };
    let Some(menu) = context_menu_for(state, target) else {
        return;
    };
    let replaced: Vec<u32> = state
        .popups
        .iter()
        .map(|popup| popup.node)
        .filter(|&node| {
            node != menu && authored::tag(state.view(), node) == Some(UiPopupTag::ContextMenu)
        })
        .collect();
    for node in replaced {
        manager::close(
            state,
            stream.as_deref_mut(),
            canvas,
            node,
            UiPopupReason::Replaced,
            modifiers,
        );
    }
    let mut opening = PopupOpening::authored(state, menu, UiPopupReason::ContextPointer);
    opening.anchor = UiPopupAnchor::Point(position);
    opening.within = Some(target);
    manager::open_as(state, stream, canvas, menu, opening, modifiers);
    witness.raised = true;
}

/// The context menu `target` belongs to, innermost first.
///
/// An element that keeps a secondary press for itself stands between a press
/// inside it and every menu of the elements around it, so only a menu of that
/// element's own insides can open from there.
fn context_menu_for(state: &MountedUiInstance, target: u32) -> Option<u32> {
    let view = state.view();
    let kept = std::iter::successors(Some(target), |&node| view.parent(node))
        .position(|node| authored::keeps_secondary_press(view, node));
    let mut nearest: Option<(usize, u32)> = None;
    for node in 0..view.len() as u32 {
        if authored::tag(view, node) != Some(UiPopupTag::ContextMenu) {
            continue;
        }
        let Some(owner) = authored::context_target(state, node) else {
            continue;
        };
        let Some(steps) = steps_up(view, owner, target) else {
            continue;
        };
        if kept.is_some_and(|kept| kept <= steps) {
            continue;
        }
        if nearest.is_none_or(|(nearest, _)| steps < nearest) {
            nearest = Some((steps, node));
        }
    }
    nearest.map(|(_, node)| node)
}

/// Close the popup `target` sits in because a button inside it said so, and
/// publish the submission or the cancellation.
///
/// A popup is submitted or cancelled by something inside it being invoked, and
/// what makes a button one of those two is the `type` it is written with. Both
/// are the same act with different meanings, so both go through here: the popup
/// says what happened, and then it goes.
pub(super) fn submit_or_cancel(
    state: &mut MountedUiInstance,
    mut stream: Option<&mut UiActionStream>,
    canvas: acacia_core::Entity,
    modifiers: UiActionModifiers,
    target: u32,
) -> bool {
    let Some(popup) = state.innermost_popup(target) else {
        return false;
    };
    let Some((key, reason)) = submission(state, popup, target) else {
        return false;
    };
    let source = UiActionSource::new(state, popup);
    push_ui_event(
        stream.as_deref_mut(),
        canvas,
        source,
        state.target_window,
        key,
        modifiers,
        UiActionPayloadData::Command(UiActionCommand {
            // The button may also stand for a named command, which is what a
            // consumer branches on when a dialog has more than one way out.
            action: acacia_ui_mount::action_id_for_node(state.dom(), target)
                .unwrap_or(UiActionId::ZERO),
            argument: UiOptionValue::none(),
        }),
    );
    manager::close(state, stream, canvas, popup, reason, modifiers)
}

/// What invoking `target` means to the popup it sits in, when it means
/// anything: the `type` written on it or on something it sits inside, up to the
/// popup itself.
fn submission(
    state: &MountedUiInstance,
    popup: u32,
    target: u32,
) -> Option<(UiEventKey, UiPopupReason)> {
    let view = state.view();
    let mut current = Some(target);
    while let Some(node) = current {
        match view.value(node, SUBMISSION_TYPE).map(str::trim) {
            Some("submit") => {
                return Some((
                    UiEventId::Submit.at(UiEventPhase::End),
                    UiPopupReason::Submit,
                ));
            }
            Some("cancel") => {
                return Some((
                    UiEventId::Submit.at(UiEventPhase::Cancel),
                    UiPopupReason::Cancel,
                ));
            }
            _ => {}
        }
        if node == popup {
            return None;
        }
        current = view.parent(node);
    }
    None
}
