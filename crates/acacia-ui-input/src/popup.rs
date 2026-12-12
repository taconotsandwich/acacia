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
//! Both are one rule read in one place, `acacia-ui-mount`'s
//! `systems::window_hit`, whose modal reach this module holds for the window.
//! The router asks it what a pointer reaches before it asks anything what the
//! pointer means, so hover, press, drag, gesture, cursor and focus all agree
//! about what is behind a modal without any of them having been told that
//! popups exist. Focus needs no rule of its own at all: an open modal popup is
//! a focus trap, and the trap machinery already keeps focus inside one and
//! hands it back where it took it from.
//!
//! The window's popups are one order, not one per canvas. A press is reported to
//! every canvas mounted on a window, so whether it landed away from the popups
//! is a question only the window can answer -- asked per canvas it would close a
//! menu with the very press that chose an item on it.

use acacia_ui_api::{
    UiActionCommand, UiActionId, UiActionModifiers, UiActionPayloadData, UiOptionValue, UiPointerButton, UiPopupReason,
};

use acacia_ui_style::Visibility;

use acacia_ui_mount::mounted::interaction::DefaultAction;
use acacia_ui_mount::popup::{TooltipHover, UiPopupAnchor, UiPopupBehavior, UiPopupTag, authored};
use acacia_ui_mount::systems::popup::{self as manager, PopupOpening};
use acacia_ui_mount::systems::window_hit::{UiModalReach, window_popups};

use super::focus;
use super::*;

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
    /// What they leave a pointer able to reach.
    modal: UiModalReach,
}

/// Read the popups one window has up, in the order a pointer meets them.
pub(super) fn stack(store: &UiDocumentStore, canvases: &[acacia_core::Entity]) -> PopupStack {
    let frames = window_popups(store, canvases)
        .map(|(canvas, state, popup)| {
            let view = state.view();
            let area = authored::context_target(state, popup.node);
            let anchor = match popup.anchor {
                UiPopupAnchor::Element(node) if Some(node) != area && node != state.root() => Some(node),
                _ => None,
            };
            let tooltip = authored::tag(view, popup.node) == Some(UiPopupTag::Tooltip);
            PopupFrame {
                canvas,
                node: popup.node,
                behavior: popup.behavior,
                anchor,
                area,
                takes_presses: popup.behavior.dismiss_on_click_away && !tooltip,
                tooltip,
            }
        })
        .collect();
    PopupStack {
        frames,
        modal: UiModalReach::read(store, canvases),
    }
}

impl PopupStack {
    pub(super) fn has_modal(&self) -> bool {
        self.frames.iter().any(|frame| frame.behavior.modal)
    }

    /// Whether Escape will dismiss a popup on this stack.
    pub(super) fn dismisses_on_escape(&self) -> bool {
        for frame in &self.frames {
            if frame.behavior.dismiss_on_escape {
                return true;
            }
            if frame.tooltip {
                continue;
            }
            return false;
        }
        false
    }

    /// What a pointer can reach while these popups are up.
    pub(super) fn modal(&self) -> &UiModalReach {
        &self.modal
    }

    /// Take the presses a light-dismiss popup takes from what they landed on.
    ///
    /// Swallow presses targeting behind a modal light-dismiss popup overlay.
    ///
    /// Non-modal light-dismiss popups (such as menus or HTML `popover="auto"`)
    /// close on outside press while letting the press continue to whatever it
    /// landed on underneath.
    pub(super) fn take_presses(
        &self,
        state: &MountedUiInstance,
        canvas: acacia_core::Entity,
        pointers: &[UiInputPointerFrame],
        positions: &[Option<[f32; 2]>],
        targets: &mut [Option<u32>],
    ) {
        if !self
            .frames
            .iter()
            .any(|frame| frame.takes_presses && frame.behavior.modal)
        {
            return;
        }
        let view = state.view();
        for ((pointer, position), target) in pointers.iter().zip(positions).zip(targets.iter_mut()) {
            if pointer.down.is_none_or(|button| button == UiPointerButton::None) {
                continue;
            }
            let kept = target.is_some_and(|node| {
                self.on_popup(state, canvas, node, *position)
                    || self.on_modal_backdrop(view, canvas, node)
                    || self.in_area(view, canvas, node)
            });
            if !kept {
                *target = None;
            }
        }
    }

    /// Whether `node` on `canvas` is a modal `<dialog>` hit through its
    /// `::backdrop`.
    fn on_modal_backdrop(&self, view: MountedDom<'_>, canvas: acacia_core::Entity, node: u32) -> bool {
        self.frames
            .iter()
            .any(|frame| frame.canvas == canvas && frame.node == node && authored::has_modal_backdrop(view, frame.node))
    }

    /// Whether `node` on `canvas` sits on an open popup's own box, on the
    /// select one belongs to, or on the element a light-dismiss one was opened
    /// against: a press there is the popup's own, not a press away from it.
    ///
    /// A press on a modal `<dialog>`'s `::backdrop` targets the dialog element
    /// but falls outside its border box, so it counts as a press away from the
    /// dialog for `closedby="any"` light dismiss.
    fn on_popup(
        &self,
        state: &MountedUiInstance,
        canvas: acacia_core::Entity,
        node: u32,
        position: Option<[f32; 2]>,
    ) -> bool {
        let view = state.view();
        self.frames.iter().any(|frame| {
            if frame.canvas != canvas {
                return false;
            }
            if focus::contains(view, frame.node, node) {
                if node == frame.node && authored::has_modal_backdrop(view, frame.node) {
                    return position.is_some_and(|point| {
                        acacia_ui_mount::systems::hit_test::on_popup_box(state, frame.node, point)
                    });
                }
                return true;
            }
            ((frame.takes_presses || view.is_picker_node(frame.node))
                && frame.anchor.is_some_and(|anchor| focus::contains(view, anchor, node)))
                || controls::select::popup_owner(view, frame.node)
                    .is_some_and(|select| focus::contains(view, select, node))
        })
    }

    /// Whether `node` on `canvas` sits in the area an open context menu is the
    /// menu of.
    fn in_area(&self, view: MountedDom<'_>, canvas: acacia_core::Entity, node: u32) -> bool {
        self.frames
            .iter()
            .any(|frame| frame.canvas == canvas && frame.area.is_some_and(|area| focus::contains(view, area, node)))
    }

    /// Note what this canvas saw of the frame's presses.
    pub(super) fn note_press(
        &self,
        witness: &mut PressWitness,
        state: &MountedUiInstance,
        canvas: acacia_core::Entity,
        pointers: &[UiInputPointerFrame],
        positions: &[Option<[f32; 2]>],
        targets: &[Option<u32>],
    ) {
        for ((pointer, position), &target) in pointers.iter().zip(positions).zip(targets) {
            if pointer.down.is_none_or(|button| button == UiPointerButton::None) {
                continue;
            }
            witness.pressed = true;
            witness.on_popup |= target.is_some_and(|node| self.on_popup(state, canvas, node, *position));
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
    /// Popup opened or repositioned by this frame's context-menu press, so
    /// re-opening the same context menu keeps it up while dismissing other
    /// light-dismiss popups that were already open.
    raised: Option<(acacia_core::Entity, u32)>,
}

impl PressWitness {
    /// Whether the frame's press landed away from open popups.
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
    stream: &mut Option<&mut UiActionSink<'_>>,
    stack: &PopupStack,
    presses: &PressWitness,
    keyboard: &UiInputKeyStep,
    takes_keys: bool,
) -> bool {
    let escaped = takes_keys && keyboard.cancel;
    let away = presses.away();
    if !escaped && !away {
        return false;
    }
    let mut closed_by_escape = false;
    for frame in &stack.frames {
        let by_escape = escaped && frame.behavior.dismiss_on_escape;
        let by_press =
            away && frame.behavior.dismiss_on_click_away && presses.raised != Some((frame.canvas, frame.node));
        if !by_escape && !by_press {
            if frame.tooltip {
                continue;
            }
            break;
        }
        let reason = if by_escape {
            closed_by_escape = true;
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
    closed_by_escape
}

/// Close one popup, say why it closed, and settle the focus it was holding.
fn close(
    store: &mut UiDocumentStore,
    stream: &mut Option<&mut UiActionSink<'_>>,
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

/// Show the tooltip the pointer has been resting on long enough, and take away
/// the one it has left. `bound` is the node the pointer belongs to: the one a
/// held button pressed, wherever the pointer has travelled since, or else the
/// one it is over.
///
/// Resting on what a tooltip explains raises a popup without anything being
/// told to, and it opens through the one manager -- so a tooltip owns, places
/// and dismisses by the same rules as a popup a command opened.
///
/// The wait is what makes a tooltip a tooltip: a hint that appears the instant
/// the pointer crosses it is noise, and one that stays after the pointer has
/// gone is a lie. Both ends are the same fact -- where the pointer has been
/// resting since -- so both are decided from it. A pointer holding what it
/// pressed is still resting there, wherever it travels, so the hint of a
/// control being pressed stays and nothing it is dragged over raises its own.
pub(super) fn tooltips(
    state: &mut MountedUiInstance,
    mut stream: Option<&mut UiActionSink<'_>>,
    canvas: acacia_core::Entity,
    bound: Option<u32>,
    modifiers: UiActionModifiers,
    now: f64,
) {
    let wanted = bound
        .and_then(|node| tooltip_for(state, node))
        .or_else(|| focused_interest(state));
    if let Some(hover) = state.tooltip_hover {
        if wanted == Some((hover.invoker, hover.tooltip)) {
            if let Some(active) = &mut state.tooltip_hover {
                active.left_since = None;
            }
        } else {
            let linger = if wanted.is_none() && state.popups.is_open(hover.tooltip) {
                let delay = authored::tooltip_end_delay(state.view(), hover.invoker);
                if delay > 0.0 {
                    let left_since = match hover.left_since {
                        Some(since) => since,
                        None => {
                            if let Some(active) = &mut state.tooltip_hover {
                                active.left_since = Some(now);
                            }
                            return;
                        }
                    };
                    now - left_since < delay
                } else {
                    false
                }
            } else {
                false
            };
            if linger {
                return;
            }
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
    }
    let Some((invoker, tooltip)) = wanted else {
        return;
    };
    let hover = *state.tooltip_hover.get_or_insert(TooltipHover {
        tooltip,
        invoker,
        since: now,
        left_since: None,
        dismissed: false,
    });
    if hover.dismissed
        || state.popups.is_open(tooltip)
        || now - hover.since < authored::tooltip_delay(state.view(), invoker)
    {
        return;
    }
    let mut opening = PopupOpening::authored(state, tooltip, UiPopupReason::Hover);
    if matches!(
        state.view().style(tooltip).position_anchor,
        acacia_ui_style::PositionAnchor::Auto
    ) {
        opening.anchor = UiPopupAnchor::Element(invoker);
        opening.within = Some(invoker);
    }
    manager::open_as(state, stream, canvas, tooltip, opening, modifiers);
}

/// How long the tooltip the pointer rests on still waits before it opens or
/// closes, in seconds, when one is waiting. Nothing but time drives it, so the
/// frame it changes on has to be asked for ahead.
pub(super) fn tooltip_wait(state: &MountedUiInstance, now: f64) -> Option<f64> {
    let hover = state.tooltip_hover?;
    if let Some(left_since) = hover.left_since
        && state.popups.is_open(hover.tooltip)
    {
        let wait = left_since + authored::tooltip_end_delay(state.view(), hover.invoker) - now;
        return (wait > 0.0).then_some(wait);
    }
    if hover.dismissed || state.popups.is_open(hover.tooltip) {
        return None;
    }
    let wait = hover.since + authored::tooltip_delay(state.view(), hover.invoker) - now;
    (wait > 0.0).then_some(wait)
}

/// The `(invoker, tooltip)` pair the pointer is inside the invoker of,
/// innermost first. An invoker's `interestfor` hint wins over the hint its own
/// `title` shows.
fn tooltip_for(state: &MountedUiInstance, hovered: u32) -> Option<(u32, u32)> {
    let view = state.view();
    let mut current = Some(hovered);
    while let Some(invoker) = current {
        if let Some(tooltip) =
            authored::invoker_target(state, invoker, authored::INTEREST_FOR).or_else(|| state.tooltip_node(invoker))
            && authored::tag(view, tooltip) == Some(UiPopupTag::Tooltip)
            && view.is_visible(tooltip)
            && view.style(tooltip).visibility == Visibility::Visible
            && says_something(view, tooltip)
        {
            return Some((invoker, tooltip));
        }
        current = view.parent(invoker);
    }
    None
}

/// The `(invoker, tooltip)` pair of the element focus was moved onto by the
/// keyboard, when its `interestfor` names a hint: focus shows interest as
/// hovering does. A `title` is the pointer's alone, as in browsers.
fn focused_interest(state: &MountedUiInstance) -> Option<(u32, u32)> {
    let invoker = state.focused_node.filter(|_| state.focus_visible)?;
    let view = state.view();
    let tooltip = authored::invoker_target(state, invoker, authored::INTEREST_FOR)?;
    (authored::tag(view, tooltip) == Some(UiPopupTag::Tooltip)
        && view.is_visible(tooltip)
        && view.style(tooltip).visibility == Visibility::Visible
        && says_something(view, tooltip))
    .then_some((invoker, tooltip))
}

/// Whether `node` or anything inside it has words to show. A hint bound to
/// words that are empty for now, such as a row with nothing to report, has
/// nothing to say until they are filled in.
fn says_something(view: MountedDom<'_>, node: u32) -> bool {
    view.text(node).is_some_and(|text| !text.trim().is_empty())
        || view.children(node).iter().any(|&child| says_something(view, child))
}

/// Raise the context menu the author gave `target`, after `contextmenu` was
/// reported there.
///
/// A pointer raises it `at` the place it pointed, rather than against the
/// element, because what a person asked about is the place they pointed at; a
/// key raises it against the focused element it asked about. Only one context
/// menu is up at a time: asking again somewhere else replaces the one before
/// it, which is the same menu answering about somewhere else rather than two
/// menus disagreeing about what was asked.
pub(super) fn context_menu(
    state: &mut MountedUiInstance,
    mut stream: Option<&mut UiActionSink<'_>>,
    witness: &mut PressWitness,
    canvas: acacia_core::Entity,
    target: u32,
    at: Option<[f32; 2]>,
    modifiers: UiActionModifiers,
) {
    let Some(menu) = authored::context_menu_target(state, target) else {
        return;
    };
    let replaced: Vec<u32> = state
        .popups
        .iter()
        .map(|popup| popup.node)
        .filter(|&node| node != menu && authored::tag(state.view(), node) == Some(UiPopupTag::Popover))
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
    let (anchor, reason) = match at {
        Some(point) => (UiPopupAnchor::Point(point), UiPopupReason::ContextPointer),
        None => (UiPopupAnchor::Element(target), UiPopupReason::Invoke),
    };
    let mut opening = PopupOpening::authored(state, menu, reason);
    opening.anchor = anchor;
    opening.within = Some(target);
    manager::open_as(state, stream, canvas, menu, opening, modifiers);
    witness.raised = Some((canvas, menu));
}

/// The `command` keywords HTML builds in (HTML §4.10.6).
const BUILT_IN_COMMANDS: [&str; 6] = [
    "show-modal",
    "close",
    "request-close",
    "show-popover",
    "hide-popover",
    "toggle-popover",
];

/// Executes built-in invoker commands (`show-modal`, `close`, `request-close`,
/// `show-popover`, `hide-popover`, `toggle-popover`) targeting `commandfor`
/// on the nearest activatable ancestor of `target`. The command waits while
/// a listener of the `command` it fires may cancel it. Answers whether
/// `target` invoked one.
pub(super) fn invoke_command(
    state: &mut MountedUiInstance,
    mut stream: Option<&mut UiActionSink<'_>>,
    canvas: acacia_core::Entity,
    modifiers: UiActionModifiers,
    target: u32,
) -> bool {
    let view = state.view();
    let Some(invoker) = controls::nearest_activatable_ancestor(view, target) else {
        return false;
    };
    if is_within_disabled_control(view, invoker) {
        return false;
    }
    let Some(command) = view.value(invoker, "command").map(|value| value.trim().to_owned()) else {
        return false;
    };
    if command.starts_with("--") {
        return false;
    }
    let Some(popup) = authored::invoker_target(state, invoker, authored::COMMAND_FOR) else {
        return false;
    };
    if !BUILT_IN_COMMANDS.contains(&command.as_str()) {
        return false;
    }
    // The target hears `command` before the built-in runs, and a listener
    // that cancels it stops the built-in (HTML §4.10.6, the `command`
    // attribute's activation behaviour).
    let key = UiEventId::Command.at(UiEventPhase::End);
    let from = super::default_action::cursor(stream.as_deref());
    push_ui_event(
        stream.as_deref_mut(),
        canvas,
        UiActionSource::new(state, popup),
        state.target_window,
        key,
        modifiers,
        UiActionPayloadData::Command(UiActionCommand {
            action: UiActionId::from_name(&command),
            argument: UiOptionValue::none(),
        }),
    );
    if let Some(records) = super::default_action::listened(state, stream.as_deref(), popup, key, from) {
        let action = DefaultAction::RunCommand {
            invoker: state.identify(invoker),
            target: state.identify(popup),
            command,
        };
        super::default_action::hold(state, vec![records], modifiers, action);
        return true;
    }
    run_command(state, stream, canvas, modifiers, invoker, popup, &command)
}

/// Run the built-in `command` that `invoker` names at `popup`, answering
/// whether it is one.
pub(super) fn run_command(
    state: &mut MountedUiInstance,
    stream: Option<&mut UiActionSink<'_>>,
    canvas: acacia_core::Entity,
    modifiers: UiActionModifiers,
    invoker: u32,
    popup: u32,
    command: &str,
) -> bool {
    match command {
        "show-modal" => {
            open_invoked(state, stream, canvas, invoker, popup, true, modifiers);
            true
        }
        "close" => {
            manager::close(state, stream, canvas, popup, UiPopupReason::Cancel, modifiers);
            true
        }
        "request-close" => {
            if state
                .popups
                .entry(popup)
                .is_some_and(|entry| entry.behavior.dismiss_on_escape)
            {
                manager::close(state, stream, canvas, popup, UiPopupReason::Cancel, modifiers);
            }
            true
        }
        "show-popover" => {
            open_invoked(state, stream, canvas, invoker, popup, false, modifiers);
            true
        }
        "hide-popover" => {
            manager::close(state, stream, canvas, popup, UiPopupReason::Cancel, modifiers);
            true
        }
        "toggle-popover" => {
            if state.popups.is_open(popup) {
                manager::close(state, stream, canvas, popup, UiPopupReason::Cancel, modifiers);
            } else {
                open_invoked(state, stream, canvas, invoker, popup, false, modifiers);
            }
            true
        }
        _ => false,
    }
}

fn open_invoked(
    state: &mut MountedUiInstance,
    stream: Option<&mut UiActionSink<'_>>,
    canvas: acacia_core::Entity,
    invoker: u32,
    popup: u32,
    modal: bool,
    modifiers: UiActionModifiers,
) {
    let mut opening = if modal {
        PopupOpening::authored_modal(state, popup, UiPopupReason::Programmatic)
    } else {
        PopupOpening::authored(state, popup, UiPopupReason::Programmatic)
    };
    let view = state.view();
    let anchor_to_invoker = matches!(view.style(popup).position_anchor, acacia_ui_style::PositionAnchor::Auto)
        && (authored::tag(view, popup) != Some(UiPopupTag::Dialog)
            || view.style(popup).position_area != acacia_ui_style::PositionArea::None);
    if anchor_to_invoker {
        opening.anchor = UiPopupAnchor::Element(invoker);
    }
    opening.within = Some(invoker);
    manager::open_as(state, stream, canvas, popup, opening, modifiers);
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
    mut stream: Option<&mut UiActionSink<'_>>,
    canvas: acacia_core::Entity,
    modifiers: UiActionModifiers,
    target: u32,
) -> bool {
    let Some(popup) = state.innermost_popup(target) else {
        return false;
    };
    let owner = controls::nearest_activatable_ancestor(state.view(), target).unwrap_or(target);
    // A button in a form answers to the form, as HTML's do; only one outside
    // any form submits or cancels the popup it sits in.
    if controls::form::owner(state.view(), owner).is_some() {
        return false;
    }
    let Some((key, reason)) = submission(state, popup, owner) else {
        return false;
    };
    let from = super::default_action::cursor(stream.as_deref());
    push_ui_event(
        stream.as_deref_mut(),
        canvas,
        UiActionSource::new(state, popup),
        state.target_window,
        key,
        modifiers,
        UiActionPayloadData::Command(UiActionCommand {
            // The button may also stand for a named command, which is what a
            // consumer branches on when a dialog has more than one way out.
            action: super::publish::command_action_at(state.view(), owner).unwrap_or(UiActionId::ZERO),
            argument: UiOptionValue::none(),
        }),
    );
    // A submission a listener may cancel closes the popup once it has not.
    if let Some(records) = super::default_action::listened(state, stream.as_deref(), popup, key, from) {
        let popup = state.identify(popup);
        super::default_action::hold(state, vec![records], modifiers, DefaultAction::SubmitPopup { popup });
        return true;
    }
    manager::close(state, stream, canvas, popup, reason, modifiers)
}

/// Close `popup` as a submission does, once no listener canceled it.
pub(super) fn close_submitted(
    state: &mut MountedUiInstance,
    stream: Option<&mut UiActionSink<'_>>,
    canvas: acacia_core::Entity,
    popup: u32,
    modifiers: UiActionModifiers,
) {
    manager::close(state, stream, canvas, popup, UiPopupReason::Submit, modifiers);
}

/// What invoking `target` means to the popup it sits in, when it means
/// anything: the `type` written on it or on something it sits inside, up to the
/// popup itself.
fn submission(state: &MountedUiInstance, popup: u32, target: u32) -> Option<(UiEventKey, UiPopupReason)> {
    let view = state.view();
    let mut current = Some(target);
    while let Some(node) = current {
        match view.value(node, SUBMISSION_TYPE).map(str::trim) {
            Some("submit") => {
                return Some((UiEventId::Submit.at(UiEventPhase::End), UiPopupReason::Submit));
            }
            Some("cancel") => {
                return Some((UiEventId::Submit.at(UiEventPhase::Cancel), UiPopupReason::Cancel));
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
