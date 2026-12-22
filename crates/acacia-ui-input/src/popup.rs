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
    UIActionCommand, UIActionId, UIActionModifiers, UIActionPayloadData, UIPointerButton, UIPopupReason,
};

use acacia_ui_style::Visibility;

use acacia_ui_mount::mounted::interaction::DefaultAction;
use acacia_ui_mount::popup::{TooltipHover, UIPopupAnchor, UIPopupBehavior, UIPopupTag, authored};
use acacia_ui_mount::systems::popup::{self as manager, PopupOpening};
use acacia_ui_mount::systems::window_hit::{UIModalReach, window_popups};

use super::focus;
use super::*;

/// What a control inside a popup is written as when invoking it ends the popup.
const SUBMISSION_TYPE: &str = "type";

/// One open popup on the window being routed.
#[derive(Clone, Copy)]
struct PopupFrame {
    /// The canvas it is open on.
    canvas: Entity,
    /// The node it projects.
    node: Entity,
    /// What it owns while it is up, and what closes it.
    behavior: UIPopupBehavior,
    /// The element it was opened against. A press there is the popup's own,
    /// the way pressing a menu's title or a select's box is.
    anchor: Option<Entity>,
    /// The element it is the context menu of. A press there reaches what it
    /// landed on and still closes the menu, unless it raised the menu again.
    area: Option<Entity>,
    /// Whether it takes the presses that land away from every popup. A
    /// tooltip explains what is under the pointer rather than standing in
    /// front of it, so it takes none.
    takes_presses: bool,
    /// Whether it is a tooltip, which lies over the document without covering
    /// it: a press or a key that leaves it up still reaches what is under it.
    tooltip: bool,
    /// Whether it is a `<dialog>`, which hears `cancel` before a press or a
    /// key closes it and may refuse.
    dialog: bool,
}

/// Every popup up on one window, from the front backwards.
pub(super) struct PopupStack {
    /// The window's popups, the frontmost first.
    frames: Vec<PopupFrame>,
    /// What they leave a pointer able to reach.
    modal: UIModalReach,
}

/// Read the popups one window has up, in the order a pointer meets them.
pub(super) fn stack(world: &World, store: &UIDocumentStore, canvases: &[Entity]) -> PopupStack {
    let views = UIWorldViews::new(world);
    let frames = window_popups(world, store, canvases)
        .into_iter()
        .map(|(canvas, state, popup)| {
            let view = views.tree(state);
            let area = authored::context_target(world, state, popup.node);
            let anchor = match popup.anchor {
                UIPopupAnchor::Element(node) if Some(node) != area && node != state.root() => Some(node),
                _ => None,
            };
            let tag = authored::tag(view, popup.node);
            let tooltip = tag == Some(UIPopupTag::Tooltip);
            let behavior = authored::closed_by(view, popup.node, popup.behavior);
            PopupFrame {
                canvas,
                node: popup.node,
                behavior,
                anchor,
                area,
                takes_presses: behavior.dismiss_on_click_away && !tooltip,
                tooltip,
                dialog: tag == Some(UIPopupTag::Dialog),
            }
        })
        .collect();
    PopupStack {
        frames,
        modal: UIModalReach::read(world, store, canvases),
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
    pub(super) fn modal(&self) -> &UIModalReach {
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
        world: &World,
        state: &MountedUIInstance,
        canvas: Entity,
        pointers: &[UIInputPointerFrame],
        positions: &[Option<[f32; 2]>],
        targets: &mut [Option<Entity>],
    ) {
        if !self
            .frames
            .iter()
            .any(|frame| frame.takes_presses && frame.behavior.modal)
        {
            return;
        }
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        for ((pointer, position), target) in pointers.iter().zip(positions).zip(targets.iter_mut()) {
            if pointer.down.is_none_or(|button| button == UIPointerButton::None) {
                continue;
            }
            let kept = target.is_some_and(|node| {
                self.on_popup(world, state, canvas, node, *position)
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
    fn on_modal_backdrop(&self, view: UITreeView<'_, '_>, canvas: Entity, node: Entity) -> bool {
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
        world: &World,
        state: &MountedUIInstance,
        canvas: Entity,
        node: Entity,
        position: Option<[f32; 2]>,
    ) -> bool {
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        self.frames.iter().any(|frame| {
            if frame.canvas != canvas {
                return false;
            }
            if focus::contains(view, frame.node, node) {
                if node == frame.node && authored::has_modal_backdrop(view, frame.node) {
                    return position.is_some_and(|point| {
                        acacia_ui_mount::systems::hit_test::on_popup_box(world, state, frame.node, point)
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
    fn in_area(&self, view: UITreeView<'_, '_>, canvas: Entity, node: Entity) -> bool {
        self.frames
            .iter()
            .any(|frame| frame.canvas == canvas && frame.area.is_some_and(|area| focus::contains(view, area, node)))
    }

    /// Note what this canvas saw of the frame's presses.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn note_press(
        &self,
        world: &World,
        witness: &mut PressWitness,
        state: &MountedUIInstance,
        canvas: Entity,
        pointers: &[UIInputPointerFrame],
        positions: &[Option<[f32; 2]>],
        targets: &[Option<Entity>],
    ) {
        for ((pointer, position), &target) in pointers.iter().zip(positions).zip(targets) {
            if pointer.down.is_none_or(|button| button == UIPointerButton::None) {
                continue;
            }
            witness.pressed = true;
            witness.on_popup |= target.is_some_and(|node| self.on_popup(world, state, canvas, node, *position));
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
    raised: Option<(Entity, Entity)>,
}

impl PressWitness {
    /// Whether the frame's press landed away from open popups.
    fn away(&self) -> bool {
        self.pressed && !self.on_popup
    }
}

/// Ask the popups this frame's press and keys dismiss to close.
///
/// The window is closed from the front: the popup a person sees on top is the
/// one the press or the key reaches, and a popup that does not dismiss is a lid
/// rather than a hole -- what is under it stays open, because the act never got
/// past it. That is what makes a stack of menus collapse on one press away from
/// them while a dialog with a menu open inside it loses only the menu. A
/// `<dialog>` that dismisses is a lid too, since it may refuse: one press asks
/// one dialog, as in HTML §4.11.4. Answers whether Escape asked a popup.
pub(super) fn dismiss(
    world: &mut World,
    stream: &mut Option<&mut UIActionSink<'_>>,
    stack: &PopupStack,
    presses: &PressWitness,
    keyboard: &UIInputKeyStep,
    takes_keys: bool,
) -> bool {
    let escaped = takes_keys && keyboard.cancel;
    let away = presses.away();
    if !escaped && !away {
        return false;
    }
    let mut asked_by_escape = false;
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
            asked_by_escape = true;
            UIPopupReason::Escape
        } else {
            UIPopupReason::ClickAway
        };
        UIDocumentStore::with_instance_mut(world, frame.canvas, |world, state| {
            let stream = stream.as_mut().map(|stream| &mut **stream);
            let (canvas, popup, modifiers) = (frame.canvas, frame.node, keyboard.modifiers);
            if frame.dialog {
                request_close(world, state, stream, canvas, popup, reason, UIActionId::NONE, modifiers);
            } else {
                manager::close(world, state, stream, canvas, popup, reason, modifiers);
            }
        });
        // One press of Escape asks one popup, however many are stacked.
        if escaped || frame.dialog {
            break;
        }
    }
    asked_by_escape
}

/// Ask `popup` to close for `reason`: it hears `cancel`, naming the command
/// `action`, and closes unless a listener cancels that (HTML §4.11.4, request
/// to close). Escape and a press away from a `<dialog>`, a cancel button and
/// the `request-close` command all ask here.
#[allow(clippy::too_many_arguments)]
fn request_close(
    world: &mut World,
    state: &mut MountedUIInstance,
    stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    popup: Entity,
    reason: UIPopupReason,
    action: UIActionId,
    modifiers: UIActionModifiers,
) {
    let key = UIEventId::Submit.at(UIEventPhase::Cancel);
    close_after(world, state, stream, canvas, popup, key, reason, action, modifiers);
}

/// Report `key` at `popup`, naming the command `action`, and close it for
/// `reason` once no listener canceled that.
#[allow(clippy::too_many_arguments)]
fn close_after(
    world: &mut World,
    state: &mut MountedUIInstance,
    mut stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    popup: Entity,
    key: UIEventKey,
    reason: UIPopupReason,
    action: UIActionId,
    modifiers: UIActionModifiers,
) {
    push_ui_event(
        world,
        state,
        stream.as_deref_mut(),
        canvas,
        UIActionSource::new(world, state, popup),
        state.target_window,
        key,
        modifiers,
        UIActionPayloadData::Command(UIActionCommand { action, argument: None }),
    );
    if let Some(event) = stream.as_deref().and_then(UIActionSink::pending_default) {
        let action = DefaultAction::ClosePopup { popup, reason };
        super::default_action::hold(state, event, modifiers, action);
    } else {
        manager::close(world, state, stream, canvas, popup, reason, modifiers);
    }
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
    world: &mut World,
    state: &mut MountedUIInstance,
    mut stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    bound: Option<Entity>,
    modifiers: UIActionModifiers,
    now: f64,
) {
    let wanted = bound
        .and_then(|node| tooltip_for(world, state, node))
        .or_else(|| focused_interest(world, state));
    if let Some(hover) = state.tooltip_hover {
        if wanted == Some((hover.invoker, hover.tooltip)) {
            if let Some(active) = &mut state.tooltip_hover {
                active.left_since = None;
            }
        } else {
            let linger = if wanted.is_none() && state.popups.is_open(hover.tooltip) {
                let delay = {
                    let views = UIWorldViews::new(world);
                    authored::tooltip_end_delay(views.tree(state), hover.invoker)
                };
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
                world,
                state,
                stream.as_deref_mut(),
                canvas,
                hover.tooltip,
                UIPopupReason::Cancel,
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
    let delay = {
        let views = UIWorldViews::new(world);
        authored::tooltip_delay(views.tree(state), invoker)
    };
    if hover.dismissed || state.popups.is_open(tooltip) || now - hover.since < delay {
        return;
    }
    let mut opening = PopupOpening::authored(world, state, tooltip, UIPopupReason::Hover);
    let auto_anchor = {
        let views = UIWorldViews::new(world);
        matches!(
            views.tree(state).style(tooltip).position_anchor,
            acacia_ui_style::PositionAnchor::Auto
        )
    };
    if auto_anchor {
        opening.anchor = UIPopupAnchor::Element(invoker);
        opening.within = Some(invoker);
    }
    manager::open_as(world, state, stream, canvas, tooltip, opening, modifiers);
}

/// How long the tooltip the pointer rests on still waits before it opens or
/// closes, in seconds, when one is waiting. Nothing but time drives it, so the
/// frame it changes on has to be asked for ahead.
pub(super) fn tooltip_wait(world: &World, state: &MountedUIInstance, now: f64) -> Option<f64> {
    let hover = state.tooltip_hover?;
    let views = UIWorldViews::new(world);
    let view = views.tree(state);
    if let Some(left_since) = hover.left_since
        && state.popups.is_open(hover.tooltip)
    {
        let wait = left_since + authored::tooltip_end_delay(view, hover.invoker) - now;
        return (wait > 0.0).then_some(wait);
    }
    if hover.dismissed || state.popups.is_open(hover.tooltip) {
        return None;
    }
    let wait = hover.since + authored::tooltip_delay(view, hover.invoker) - now;
    (wait > 0.0).then_some(wait)
}

/// The `(invoker, tooltip)` pair the pointer is inside the invoker of,
/// innermost first. An invoker's `interestfor` hint wins over the hint its own
/// `title` shows.
fn tooltip_for(world: &World, state: &MountedUIInstance, hovered: Entity) -> Option<(Entity, Entity)> {
    let views = UIWorldViews::new(world);
    let view = views.tree(state);
    let mut current = Some(hovered);
    while let Some(invoker) = current {
        if let Some(tooltip) = authored::invoker_target(world, state, invoker, authored::INTEREST_FOR)
            .or_else(|| view.tooltip_node(invoker))
            && authored::tag(view, tooltip) == Some(UIPopupTag::Tooltip)
            && !view.is_hidden(tooltip)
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
fn focused_interest(world: &World, state: &MountedUIInstance) -> Option<(Entity, Entity)> {
    let invoker = state.focused_node.filter(|_| state.focus_visible)?;
    let views = UIWorldViews::new(world);
    let view = views.tree(state);
    let tooltip = authored::invoker_target(world, state, invoker, authored::INTEREST_FOR)?;
    (authored::tag(view, tooltip) == Some(UIPopupTag::Tooltip)
        && !view.is_hidden(tooltip)
        && view.style(tooltip).visibility == Visibility::Visible
        && says_something(view, tooltip))
    .then_some((invoker, tooltip))
}

/// Whether `node` or anything inside it has words to show. A hint bound to
/// words that are empty for now, such as a row with nothing to report, has
/// nothing to say until they are filled in.
fn says_something(view: UITreeView<'_, '_>, node: Entity) -> bool {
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
#[allow(clippy::too_many_arguments)]
pub(super) fn context_menu(
    world: &mut World,
    state: &mut MountedUIInstance,
    mut stream: Option<&mut UIActionSink<'_>>,
    witness: &mut PressWitness,
    canvas: Entity,
    target: Entity,
    at: Option<[f32; 2]>,
    modifiers: UIActionModifiers,
) {
    let Some(menu) = authored::context_menu_target(world, state, target) else {
        return;
    };
    let replaced: Vec<Entity> = {
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        state
            .popups
            .iter()
            .map(|popup| popup.node)
            .filter(|&node| node != menu && authored::tag(view, node) == Some(UIPopupTag::Popover))
            .collect()
    };
    for node in replaced {
        manager::close(
            world,
            state,
            stream.as_deref_mut(),
            canvas,
            node,
            UIPopupReason::Replaced,
            modifiers,
        );
    }
    let (anchor, reason) = match at {
        Some(point) => (UIPopupAnchor::Point(point), UIPopupReason::ContextPointer),
        None => (UIPopupAnchor::Element(target), UIPopupReason::Invoke),
    };
    let mut opening = PopupOpening::authored(world, state, menu, reason);
    opening.anchor = anchor;
    opening.within = Some(target);
    manager::open_as(world, state, stream, canvas, menu, opening, modifiers);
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
    world: &mut World,
    state: &mut MountedUIInstance,
    mut stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    modifiers: UIActionModifiers,
    target: Entity,
) -> bool {
    let Some((invoker, popup, command)) = ({
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        let Some(invoker) = controls::nearest_activatable_ancestor(view, target) else {
            return false;
        };
        if is_within_disabled_control(view, invoker) {
            return false;
        }
        let Some(command) = view.value(invoker, "command").map(|value| value.trim().to_owned()) else {
            return false;
        };
        if command.starts_with("--") || !BUILT_IN_COMMANDS.contains(&command.as_str()) {
            return false;
        }
        let Some(popup) = authored::invoker_target(world, state, invoker, authored::COMMAND_FOR) else {
            return false;
        };
        Some((invoker, popup, command))
    }) else {
        return false;
    };
    // The target hears `command` before the built-in runs, and a listener
    // that cancels it stops the built-in (HTML §4.10.6, the `command`
    // attribute's activation behaviour).
    let key = UIEventId::Command.at(UIEventPhase::End);
    push_ui_event(
        world,
        state,
        stream.as_deref_mut(),
        canvas,
        UIActionSource::new(world, state, popup),
        state.target_window,
        key,
        modifiers,
        UIActionPayloadData::Command(UIActionCommand {
            action: UIActionId::from_name(&command),
            argument: None,
        }),
    );
    if let Some(event) = stream.as_deref().and_then(UIActionSink::pending_default) {
        let action = DefaultAction::RunCommand {
            invoker,
            target: popup,
            command,
        };
        super::default_action::hold(state, event, modifiers, action);
        return true;
    }
    run_command(world, state, stream, canvas, modifiers, invoker, popup, &command)
}

/// Run the built-in `command` that `invoker` names at `popup`, answering
/// whether it is one.
#[allow(clippy::too_many_arguments)]
pub(super) fn run_command(
    world: &mut World,
    state: &mut MountedUIInstance,
    stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    modifiers: UIActionModifiers,
    invoker: Entity,
    popup: Entity,
    command: &str,
) -> bool {
    match command {
        "show-modal" => {
            open_invoked(world, state, stream, canvas, invoker, popup, true, modifiers);
            true
        }
        "close" => {
            manager::close(world, state, stream, canvas, popup, UIPopupReason::Cancel, modifiers);
            true
        }
        "request-close" => {
            if state.popups.is_open(popup) {
                let reason = UIPopupReason::Cancel;
                request_close(world, state, stream, canvas, popup, reason, UIActionId::NONE, modifiers);
            }
            true
        }
        "show-popover" => {
            open_invoked(world, state, stream, canvas, invoker, popup, false, modifiers);
            true
        }
        "hide-popover" => {
            manager::close(world, state, stream, canvas, popup, UIPopupReason::Cancel, modifiers);
            true
        }
        "toggle-popover" => {
            if state.popups.is_open(popup) {
                manager::close(world, state, stream, canvas, popup, UIPopupReason::Cancel, modifiers);
            } else {
                open_invoked(world, state, stream, canvas, invoker, popup, false, modifiers);
            }
            true
        }
        _ => false,
    }
}

#[allow(clippy::too_many_arguments)]
fn open_invoked(
    world: &mut World,
    state: &mut MountedUIInstance,
    stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    invoker: Entity,
    popup: Entity,
    modal: bool,
    modifiers: UIActionModifiers,
) {
    let mut opening = if modal {
        PopupOpening::authored_modal(world, state, popup, UIPopupReason::Programmatic)
    } else {
        PopupOpening::authored(world, state, popup, UIPopupReason::Programmatic)
    };
    let anchor_to_invoker = {
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        matches!(view.style(popup).position_anchor, acacia_ui_style::PositionAnchor::Auto)
            && (authored::tag(view, popup) != Some(UIPopupTag::Dialog)
                || view.style(popup).position_area != acacia_ui_style::PositionArea::None)
    };
    if anchor_to_invoker {
        opening.anchor = UIPopupAnchor::Element(invoker);
    }
    opening.within = Some(invoker);
    manager::open_as(world, state, stream, canvas, popup, opening, modifiers);
}

/// Submit the popup `target` sits in, or ask it to close, because a button
/// inside it said so.
///
/// What makes a button one of those two is the `type` it is written with. The
/// event the popup hears names the command the button also stands for, which is
/// what a consumer branches on when a dialog has more than one way out.
pub(super) fn submit_or_cancel(
    world: &mut World,
    state: &mut MountedUIInstance,
    stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    modifiers: UIActionModifiers,
    target: Entity,
) -> bool {
    let Some(popup) = state.innermost_popup(world, target) else {
        return false;
    };
    let (submission, action) = {
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        let owner = controls::nearest_activatable_ancestor(view, target).unwrap_or(target);
        // A button in a form answers to the form, as HTML's do; only one outside
        // any form submits or cancels the popup it sits in.
        if controls::form::owner(view, owner).is_some() {
            return false;
        }
        let Some(submission) = submission(view, popup, owner) else {
            return false;
        };
        let action = super::publish::command_action_at(view, owner).unwrap_or(UIActionId::NONE);
        (submission, action)
    };
    match submission {
        Submission::Submit => {
            let key = UIEventId::Submit.at(UIEventPhase::End);
            let reason = UIPopupReason::Submit;
            close_after(world, state, stream, canvas, popup, key, reason, action, modifiers);
        }
        Submission::Cancel => {
            let reason = UIPopupReason::Cancel;
            request_close(world, state, stream, canvas, popup, reason, action, modifiers);
        }
    }
    true
}

/// What a button does to the popup it sits in.
enum Submission {
    Submit,
    Cancel,
}

/// What invoking `target` means to the popup it sits in, when it means
/// anything: the `type` written on it or on something it sits inside, up to the
/// popup itself.
fn submission(view: UITreeView<'_, '_>, popup: Entity, target: Entity) -> Option<Submission> {
    let mut current = Some(target);
    while let Some(node) = current {
        match view.value(node, SUBMISSION_TYPE).map(str::trim) {
            Some("submit") => return Some(Submission::Submit),
            Some("cancel") => return Some(Submission::Cancel),
            _ => {}
        }
        if node == popup {
            return None;
        }
        current = view.parent(node);
    }
    None
}
