//! What the primary pointer does on one canvas: the boundaries it crosses,
//! the press that focuses, what a held button drags, the release that
//! clicks, the cancel that ends a press without one, the gesture that asks
//! for a context menu, and the wheel it turns.

use acacia_ui_api::input_port::UiInputWheel;
use acacia_ui_api::{
    UiActionModifiers, UiActionPayloadData, UiActionWheel, UiPointerButton, UiPointerButtons, UiPointerFacts,
    UiPointerType, UiReserved32,
};

use acacia_ui_mount::mounted::interaction::{DefaultAction, PointerActivation};

use super::super::publish::{invoke_pointer, pointer_facts, push_number_changed, push_number_input};
use super::super::routing::RoutedFrame;
use super::super::{default_action, field_input, picker, popup, reduce, scrolling, split};
use super::*;

/// This canvas's primary pointer: the one the single-pointer route follows.
pub(super) struct Primary {
    pub(super) frame: UiInputPointerFrame,
    /// Where it is on this canvas, while it is on it.
    pub(super) position: Option<[f32; 2]>,
    /// The element it is over.
    pub(super) hovered: Option<u32>,
    /// The element it is bound to on this canvas, from the press that bound
    /// it until it lifts.
    pub(super) pressed: Option<u32>,
}

impl Primary {
    /// Where the pointer's movement is addressed: the element holding it
    /// while a button is down, wherever the pointer has travelled to, and the
    /// element it is over once it has let go.
    pub(super) fn bound(&self) -> Option<u32> {
        self.pressed.filter(|_| self.frame.any_held).or(self.hovered)
    }

    fn over_disabled(&self, view: MountedDom<'_>) -> bool {
        self.hovered
            .map(|target| is_within_disabled_control(view, target))
            .unwrap_or(false)
    }
}

fn push_pointer(
    state: &MountedUIInstance,
    stream: Option<&mut UIActionSink<'_>>,
    routed: &RoutedFrame<'_>,
    node: u32,
    key: UiEventKey,
    facts: acacia_ui_api::UiPointerFacts,
) {
    acacia_ui_mount::systems::push_node_event(
        stream,
        state,
        routed.canvas,
        node,
        routed.window,
        key,
        routed.modifiers,
        UiActionPayloadData::Pointer(facts),
    );
}

/// Report the boundaries the pointer crossed: `pointerleave` innermost-first
/// for each left ancestor below the lowest common ancestor, then `pointerenter`
/// outermost-first for each entered ancestor (Pointer Events Level 3 §5.2.6/8).
pub(super) fn cross(
    state: &mut MountedUIInstance,
    mut stream: Option<&mut UIActionSink<'_>>,
    routed: &RoutedFrame<'_>,
    pointer: &UiInputPointerFrame,
    hovering: Option<u32>,
) {
    let synced = match hovering {
        Some(node) => state
            .hovered_chain
            .last()
            .is_some_and(|&(last, id)| last == node && state.resolve(id) == Ok(node)),
        None => state.hovered_chain.is_empty(),
    };
    if state.hovered_node == hovering && synced {
        return;
    }
    let mut next_chain = Vec::new();
    if let Some(target) = hovering {
        let view = state.view();
        let mut current = Some(target);
        while let Some(node) = current {
            if !view.node(node).is_select_picker {
                next_chain.push((node, state.identify(node)));
            }
            current = view.parent(node);
        }
        next_chain.reverse();
    }
    let common = state
        .hovered_chain
        .iter()
        .zip(&next_chain)
        .take_while(|(a, b)| a == b)
        .count();
    let facts = pointer_facts(pointer, UiPointerButton::None, [0.0, 0.0]);
    let leave_key = UiEventId::Hover.at(UiEventPhase::End);
    for &(node, id) in state.hovered_chain[common..].iter().rev() {
        if state.resolve(id) == Ok(node) {
            push_pointer(state, stream.as_deref_mut(), routed, node, leave_key, facts);
        }
    }
    let enter_key = UiEventId::Hover.at(UiEventPhase::Start);
    for &(node, _) in &next_chain[common..] {
        push_pointer(state, stream.as_deref_mut(), routed, node, enter_key, facts);
    }
    state.hovered_node = hovering;
    state.hovered_chain = next_chain;
}

/// Report the motion and the press the pointer made.
///
/// Motion is addressed to the element the pointer is bound to: the boundary
/// crossings report leaving an element, this reports movement a held element
/// is entitled to hear about even once the pointer has left it.
pub(super) fn report(
    state: &MountedUIInstance,
    mut stream: Option<&mut UIActionSink<'_>>,
    routed: &RoutedFrame<'_>,
    primary: &Primary,
) {
    let pointer = &primary.frame;
    if let Some(current) = primary.bound()
        && pointer.delta != [0.0, 0.0]
    {
        let facts = pointer_facts(pointer, UiPointerButton::None, pointer.delta);
        let key = UiEventId::Hover.at(UiEventPhase::Update);
        push_pointer(state, stream.as_deref_mut(), routed, current, key, facts);
    }
    if primary.over_disabled(state.view()) {
        return;
    }
    if let (Some(button), Some(target)) = (pointer.down, primary.hovered) {
        let facts = pointer_facts(pointer, button, [0.0, 0.0]);
        let key = UiEventId::Press.at(UiEventPhase::Start);
        push_pointer(state, stream, routed, target, key, facts);
    }
}

/// Seat focus where the press landed, and clear a field whose clear button
/// it pressed. Reports whether focus moved onto this canvas.
///
/// Native control focus: a pointer press focuses what takes focus from a
/// press, and leaves focus where it was otherwise. Focus is mirrored onto
/// `PseudoState::FOCUS` in the pseudo pass so `:focus` keeps resolving, and
/// the window it is on takes it from its other canvases once the frame is
/// routed. Nothing takes focus on a canvas a modal scope up on one of its
/// hosts has `covered`.
pub(super) fn press(
    state: &mut MountedUIInstance,
    mut stream: Option<&mut UIActionSink<'_>>,
    routed: &RoutedFrame<'_>,
    primary: &Primary,
    covered: bool,
) -> bool {
    let pointer = &primary.frame;
    let mut focused = false;
    if pointer.down.is_some()
        && !primary.over_disabled(state.view())
        && let Some(hovered) = primary.hovered
    {
        match reduce::press_focus(state.view(), hovered) {
            reduce::PressFocus::Focus(target) => {
                // A modal scope keeps focus, so a press that lands outside one
                // moves focus nowhere.
                if !covered
                    && focus::may_take(state.view(), Some(target))
                    && let Some(previous) = focus::seat_focus(state, Some(target), focus::UIFocusModality::Pointer)
                {
                    focused = true;
                    focus::flush_field_commit(
                        state,
                        stream.as_deref_mut(),
                        routed.canvas,
                        routed.window,
                        routed.modifiers,
                    );
                    push_focus_change(
                        state,
                        stream.as_deref_mut(),
                        routed.canvas,
                        routed.window,
                        routed.modifiers,
                        previous.map(|node| UIActionSource::new(state, node)),
                        Some(UIActionSource::new(state, target)),
                    );
                }
            }
            reduce::PressFocus::Preserve => {}
            reduce::PressFocus::Blur => {
                if pointer.down == Some(UiPointerButton::Primary) && !covered && focus::may_take(state.view(), None) {
                    focused = true;
                    if let Some(Some(previous)) = focus::seat_focus(state, None, focus::UIFocusModality::Pointer) {
                        focus::flush_field_commit(
                            state,
                            stream.as_deref_mut(),
                            routed.canvas,
                            routed.window,
                            routed.modifiers,
                        );
                        push_focus_change(
                            state,
                            stream.as_deref_mut(),
                            routed.canvas,
                            routed.window,
                            routed.modifiers,
                            Some(UIActionSource::new(state, previous)),
                            None,
                        );
                    }
                }
            }
        }
    }

    if pointer.down == Some(UiPointerButton::Primary)
        && let (Some(target), Some(position)) = (primary.hovered, primary.position)
    {
        field_input::pointer_clear(
            state,
            target,
            position,
            stream,
            routed.canvas,
            routed.window,
            routed.modifiers,
        );
    }
    focused
}

/// What held buttons drag: every pointer's split handle, the primary
/// pointer's slider, and the selection it draws out in a field.
///
/// `extend` is held shift, the modifier that turns keyboard navigation into
/// selection.
pub(super) fn hold(
    state: &mut MountedUIInstance,
    mut stream: Option<&mut UIActionSink<'_>>,
    routed: &RoutedFrame<'_>,
    primary: &Primary,
    extend: bool,
) {
    for ((frame, target), position) in routed.pointers.iter().zip(routed.targets).zip(routed.positions) {
        match split::pointer(state, frame, *target, *position) {
            Some(split::SplitPointerEvent::Drag(owner, value)) => {
                push_number_input(
                    state,
                    stream.as_deref_mut(),
                    routed.canvas,
                    UIActionSource::new(state, owner),
                    routed.window,
                    routed.modifiers,
                    value,
                );
            }
            Some(split::SplitPointerEvent::Commit(owner, value)) => {
                push_number_changed(
                    state,
                    stream.as_deref_mut(),
                    routed.canvas,
                    UIActionSource::new(state, owner),
                    routed.window,
                    routed.modifiers,
                    value,
                );
            }
            None => {}
        }
    }

    let pointer = &primary.frame;
    let Some(pressed) = primary
        .pressed
        .filter(|&pressed| !is_within_disabled_control(state.view(), pressed))
    else {
        return;
    };
    if picker::hold(
        state,
        stream.as_deref_mut(),
        routed.canvas,
        routed.modifiers,
        pointer,
        pressed,
        primary.position,
    ) {
        return;
    }
    let control = nearest_interactive_control(state.view(), pressed);
    let kind = control.and_then(|control| control_kind(state.view(), control));

    // Native slider drag: after a press on (or within) a slider, the press and each
    // move while the primary button is held track the pointer across the rail, emitting
    // live `input` events; `change` fires on release if the final value differs.
    let press = pointer.down == Some(UiPointerButton::Primary);
    let moved = pointer.delta != [0.0, 0.0];
    if (press || moved)
        && pointer.buttons.contains(UiPointerButtons::PRIMARY)
        && let (Some(slider), Some(ControlKind::Slider), Some(position)) = (control, kind, primary.position)
    {
        if press {
            state.slider_drag_commit = Some(acacia_ui_mount::mounted::interaction::SliderDragCommit {
                control: slider,
                pointer: pointer.pointer,
                initial_value: controls::control_value(state.view(), slider),
            });
        }
        if let Some(value) = controls::set_slider_value_from_pointer(state, slider, position[0]) {
            push_number_input(
                state,
                stream,
                routed.canvas,
                UIActionSource::new(state, slider),
                routed.window,
                routed.modifiers,
                value,
            );
        }
    }

    // Native text caret placement: the press that lands on a field seats
    // its caret at the cluster edge it hit, and holding the button after
    // that drags a selection out from there. Both read the geometry the
    // caret paints from, so the caret lands where the click looked. A
    // shifted press extends instead of collapsing, from the caret the
    // field already had, and the authored `user-select` where the press
    // landed says what the pointer may do to the selection at all.
    if pointer.any_held
        && let (Some(input), Some(ControlKind::TextInput), Some(position)) = (control, kind, primary.position)
    {
        let extend = pointer.down.is_none() || extend;
        let select = state.style(pressed).user_select;
        text_edit::place_caret(state, input, position, extend, select);
    }
}

/// Report the release, and the click it completes.
///
/// An indirect pointer completes a click by letting go inside the control it
/// pressed, whatever is over it there now; a direct one completes a tap,
/// published by gesture recognition once the contact is no pan or pinch. A
/// `clickless` release, one that ended a drag or asked for a context menu,
/// completes none, and a cancelled press is no release.
pub(super) fn release(
    state: &mut MountedUIInstance,
    mut stream: Option<&mut UIActionSink<'_>>,
    routed: &RoutedFrame<'_>,
    primary: &Primary,
    clickless: bool,
    pressed_disclosure: bool,
    select_host: Option<&mut super::super::select::SelectMenuHost<'_>>,
) -> Option<u32> {
    let pointer = &primary.frame;
    picker::release(state, pointer);
    if let Some(button) = pointer.cancel {
        cancel(state, stream, routed, pointer, button, primary.pressed);
        return None;
    }
    // Letting the primary button go ends the slider drag this pointer began,
    // even where the slider can no longer report it, so no later release
    // commits it.
    let slider_drag = if pointer.up == Some(UiPointerButton::Primary) {
        state
            .slider_drag_commit
            .take_if(|commit| commit.pointer == pointer.pointer)
    } else {
        None
    };
    let (Some(button), Some(target)) = (pointer.up, primary.pressed) else {
        return None;
    };
    if is_within_disabled_control(state.view(), target) {
        return None;
    }
    let facts = pointer_facts(pointer, button, [0.0, 0.0]);
    let key = UiEventId::Press.at(UiEventPhase::End);
    push_pointer(state, stream.as_deref_mut(), routed, target, key, facts);
    if let Some(commit) = slider_drag {
        let current = controls::control_value(state.view(), commit.control);
        if current != commit.initial_value {
            push_number_changed(
                state,
                stream.as_deref_mut(),
                routed.canvas,
                UIActionSource::new(state, commit.control),
                routed.window,
                routed.modifiers,
                current,
            );
        }
    }
    if button != UiPointerButton::Primary
        || !matches!(pointer.pointer_type, UiPointerType::Mouse | UiPointerType::Ray)
        || clickless
    {
        return None;
    }
    let click_target = primary
        .position
        .filter(|_| primary.hovered.is_some())
        .and_then(|point| release_click_target(state, target, point))?;
    let key = UiEventId::Click.at(UiEventPhase::End);
    push_pointer(state, stream.as_deref_mut(), routed, click_target, key, facts);
    let click = stream.as_deref().and_then(UIActionSink::pending_default);
    let activation = PointerActivation {
        position: primary.position,
        pressed_disclosure,
    };
    // A label's activation is a click at its control (HTML §4.10.4), so the
    // control hears the click it is about to act on, with this pointer's
    // facts as browsers forward them.
    let labelled = controls::label::activatable_target(state.view(), click_target);
    if let (Some(event), Some(_)) = (click, labelled) {
        default_action::hold(
            state,
            event,
            routed.modifiers,
            DefaultAction::Activate {
                target: state.identify(click_target),
                pointer: Some(activation),
                label_click: Some(facts),
                pre_activation: None,
            },
        );
        double_click(state, stream, routed, click_target, facts);
        return None;
    }
    if let Some(control) = labelled {
        push_pointer(state, stream.as_deref_mut(), routed, control, key, facts);
    }
    let listened = click.or_else(|| stream.as_deref().and_then(UIActionSink::pending_default));
    let invoked = match listened {
        Some(event) => {
            default_action::hold_activation(state, event, routed.modifiers, click_target, Some(activation));
            false
        }
        None => invoke_pointer(
            state,
            stream.as_deref_mut(),
            routed.canvas,
            routed.window,
            routed.modifiers,
            click_target,
            activation,
            select_host,
            false,
        ),
    };
    double_click(state, stream, routed, click_target, facts);
    invoked.then_some(click_target)
}

/// Report `dblclick` once the click `facts` describes completes the second
/// click of a pair, at the deepest element both clicks of the pair landed
/// in, and remember this click as the one the next may pair with (UI Events
/// §4.3.3). Every even click of a streak completes a pair; the platform's
/// double-click limits decide how long the streak runs.
pub(super) fn double_click(
    state: &mut MountedUIInstance,
    stream: Option<&mut UIActionSink<'_>>,
    routed: &RoutedFrame<'_>,
    target: u32,
    facts: UiPointerFacts,
) {
    let previous = state.last_click.and_then(|element| state.resolve(element).ok());
    state.last_click = Some(state.identify(target));
    if facts.click_count < 2 || !facts.click_count.is_multiple_of(2) {
        return;
    }
    let Some(node) = previous.and_then(|previous| reduce::lowest_common_ancestor(state.view(), previous, target))
    else {
        return;
    };
    let key = UiEventId::DoubleClick.at(UiEventPhase::End);
    push_pointer(state, stream, routed, node, key, facts);
}

/// The button whose press asks for a context menu, which its release opens
/// on every platform: the secondary button, and on macOS the primary button
/// pressed with Control alone held.
pub(super) fn menu_button(
    pointer: &UiInputPointerFrame,
    modifiers: UiActionModifiers,
    macos: bool,
) -> Option<UiPointerButton> {
    match pointer.down? {
        UiPointerButton::Secondary => Some(UiPointerButton::Secondary),
        UiPointerButton::Primary if macos && modifiers == UiActionModifiers::CONTROL => Some(UiPointerButton::Primary),
        _ => None,
    }
}

/// Report `contextmenu` on the element the pointer asked about with
/// `button`, then raise the menu the author gave it at the pointer.
pub(super) fn context_menu(
    state: &mut MountedUIInstance,
    mut stream: Option<&mut UIActionSink<'_>>,
    routed: &RoutedFrame<'_>,
    primary: &Primary,
    button: UiPointerButton,
    witness: &mut popup::PressWitness,
) {
    if primary.over_disabled(state.view()) {
        return;
    }
    let (Some(target), Some(position)) = (primary.hovered, primary.position) else {
        return;
    };
    let facts = pointer_facts(&primary.frame, button, [0.0, 0.0]);
    let key = UiEventId::ContextMenu.at(UiEventPhase::End);
    push_pointer(state, stream.as_deref_mut(), routed, target, key, facts);
    popup::context_menu(
        state,
        stream,
        witness,
        routed.canvas,
        target,
        Some(position),
        routed.modifiers,
    );
}

/// Report each of the step's `wheels` as `wheel` at `target`, before any box
/// scrolls by it, in the web's sign: a positive delta scrolls right and down.
/// Shift turns a wheel across as it turns the scroll, and a report that
/// moves nothing, such as the bare start or end of a trackpad gesture, is no
/// wheel.
#[allow(clippy::too_many_arguments)]
pub(super) fn wheel(
    state: &MountedUIInstance,
    mut stream: Option<&mut UIActionSink<'_>>,
    canvas: acacia_core::Entity,
    window: WindowId,
    modifiers: UiActionModifiers,
    target: u32,
    pointer: &UiInputPointerFrame,
    wheels: &[UiInputWheel],
) {
    let facts = pointer_facts(pointer, UiPointerButton::None, [0.0, 0.0]);
    for wheel in wheels {
        let [x, y] = scrolling::wheel_axes(wheel.raw_delta, modifiers, cfg!(target_os = "macos"));
        if x == 0.0 && y == 0.0 {
            continue;
        }
        let payload = UiActionWheel {
            facts,
            delta_x: -x,
            delta_y: -y,
            delta_mode: wheel.delta_mode,
            reserved: UiReserved32::ZERO,
        };
        acacia_ui_mount::systems::push_node_event(
            stream.as_deref_mut(),
            state,
            canvas,
            target,
            window,
            UiEventId::Wheel.at(UiEventPhase::End),
            modifiers,
            UiActionPayloadData::Wheel(payload),
        );
    }
}

/// End `pointer`'s press on `pressed` without a release: `pointercancel`
/// takes the place of `pointerup` and the click, and the slider the pointer
/// was dragging keeps the value it reached without committing it.
pub(super) fn cancel(
    state: &mut MountedUIInstance,
    stream: Option<&mut UIActionSink<'_>>,
    routed: &RoutedFrame<'_>,
    pointer: &UiInputPointerFrame,
    button: UiPointerButton,
    pressed: Option<u32>,
) {
    if state
        .slider_drag_commit
        .as_ref()
        .is_some_and(|commit| commit.pointer == pointer.pointer)
    {
        state.slider_drag_commit = None;
    }
    let Some(target) = pressed.filter(|&target| !is_within_disabled_control(state.view(), target)) else {
        return;
    };
    let facts = pointer_facts(pointer, button, [0.0, 0.0]);
    push_pointer(
        state,
        stream,
        routed,
        target,
        UiEventId::Press.at(UiEventPhase::Cancel),
        facts,
    );
}

#[cfg(test)]
#[path = "../tests/lib/dispatch/pointer.rs"]
mod tests;
