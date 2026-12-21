//! What the primary pointer does on one canvas: the boundaries it crosses,
//! the press that focuses, what a held button drags, the release that
//! clicks, the cancel that ends a press without one, the gesture that asks
//! for a context menu, and the wheel it turns.

use acacia_ui_api::{
    UIActionModifiers, UIActionPayloadData, UIActionWheel, UIPointerButton, UIPointerButtons, UIPointerFacts,
    UIPointerType, UIReserved32,
};

use acacia_ui_mount::mounted::interaction::{DefaultAction, PointerActivation};

use super::super::publish::{invoke_pointer, pointer_facts, push_number_changed, push_number_input};
use super::super::routing::RoutedFrame;
use super::super::{default_action, field_input, picker, popup, reduce, scrolling, split};
use super::*;

/// This canvas's primary pointer: the one the single-pointer route follows.
pub(super) struct Primary {
    pub(super) frame: UIInputPointerFrame,
    /// Where it is on this canvas, while it is on it.
    pub(super) position: Option<[f32; 2]>,
    /// The element it is over.
    pub(super) hovered: Option<Entity>,
    /// The element it is bound to on this canvas, from the press that bound
    /// it until it lifts.
    pub(super) pressed: Option<Entity>,
}

impl Primary {
    /// Where the pointer's movement is addressed: the element holding it
    /// while a button is down, wherever the pointer has travelled to, and the
    /// element it is over once it has let go.
    pub(super) fn bound(&self) -> Option<Entity> {
        self.pressed.filter(|_| self.frame.any_held).or(self.hovered)
    }

    fn over_disabled(&self, view: UITreeView<'_, '_>) -> bool {
        self.hovered
            .map(|target| is_within_disabled_control(view, target))
            .unwrap_or(false)
    }
}

fn push_pointer(
    world: &World,
    state: &MountedUIInstance,
    stream: Option<&mut UIActionSink<'_>>,
    routed: &RoutedFrame<'_>,
    node: Entity,
    key: UIEventKey,
    facts: acacia_ui_api::UIPointerFacts,
) {
    acacia_ui_mount::systems::push_node_event(
        world,
        stream,
        state,
        routed.canvas,
        node,
        routed.window,
        key,
        routed.modifiers,
        UIActionPayloadData::Pointer(facts),
    );
}

/// Report the boundaries the pointer crossed: `pointerleave` innermost-first
/// for each left ancestor below the lowest common ancestor, then `pointerenter`
/// outermost-first for each entered ancestor (Pointer Events Level 3 §5.2.6/8).
pub(super) fn cross(
    world: &World,
    state: &mut MountedUIInstance,
    mut stream: Option<&mut UIActionSink<'_>>,
    routed: &RoutedFrame<'_>,
    pointer: &UIInputPointerFrame,
    hovering: Option<Entity>,
) {
    let synced = match hovering {
        Some(node) => state
            .hovered_chain
            .last()
            .is_some_and(|&(last, id)| last == node && state.resolve(world, id) == Ok(node)),
        None => state.hovered_chain.is_empty(),
    };
    if state.hovered_node == hovering && synced {
        return;
    }
    let mut next_chain = Vec::new();
    if let Some(target) = hovering {
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        let mut current = Some(target);
        while let Some(node) = current {
            if !view.is_select_picker(node) {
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
    let facts = pointer_facts(pointer, UIPointerButton::None, [0.0, 0.0]);
    let leave_key = UIEventId::Hover.at(UIEventPhase::End);
    for &(node, id) in state.hovered_chain[common..].iter().rev() {
        if state.resolve(world, id) == Ok(node) {
            push_pointer(world, state, stream.as_deref_mut(), routed, node, leave_key, facts);
        }
    }
    let enter_key = UIEventId::Hover.at(UIEventPhase::Start);
    for &(node, _) in &next_chain[common..] {
        push_pointer(world, state, stream.as_deref_mut(), routed, node, enter_key, facts);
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
    world: &World,
    state: &MountedUIInstance,
    mut stream: Option<&mut UIActionSink<'_>>,
    routed: &RoutedFrame<'_>,
    primary: &Primary,
) {
    let pointer = &primary.frame;
    if let Some(current) = primary.bound()
        && pointer.delta != [0.0, 0.0]
    {
        let facts = pointer_facts(pointer, UIPointerButton::None, pointer.delta);
        let key = UIEventId::Hover.at(UIEventPhase::Update);
        push_pointer(world, state, stream.as_deref_mut(), routed, current, key, facts);
    }
    let over_disabled = {
        let views = UIWorldViews::new(world);
        primary.over_disabled(views.tree(state))
    };
    if over_disabled {
        return;
    }
    if let (Some(button), Some(target)) = (pointer.down, primary.hovered) {
        let facts = pointer_facts(pointer, button, [0.0, 0.0]);
        let key = UIEventId::Press.at(UIEventPhase::Start);
        push_pointer(world, state, stream, routed, target, key, facts);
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
    world: &mut World,
    state: &mut MountedUIInstance,
    mut stream: Option<&mut UIActionSink<'_>>,
    routed: &RoutedFrame<'_>,
    primary: &Primary,
    covered: bool,
) -> bool {
    let pointer = &primary.frame;
    let mut focused = false;
    if pointer.down.is_some()
        && let Some(hovered) = primary.hovered
    {
        let action = {
            let views = UIWorldViews::new(world);
            let view = views.tree(state);
            if primary.over_disabled(view) {
                None
            } else {
                let press_focus = reduce::press_focus(view, hovered);
                let may_take = match press_focus {
                    reduce::PressFocus::Focus(target) => !covered && focus::may_take(view, Some(target)),
                    reduce::PressFocus::Blur => {
                        pointer.down == Some(UIPointerButton::Primary) && !covered && focus::may_take(view, None)
                    }
                    reduce::PressFocus::Preserve => false,
                };
                Some((press_focus, may_take))
            }
        };
        match action {
            Some((reduce::PressFocus::Focus(target), true)) => {
                // A modal scope keeps focus, so a press that lands outside one
                // moves focus nowhere.
                if let Some(previous) = focus::seat_focus(world, state, Some(target), focus::UIFocusModality::Pointer) {
                    focused = true;
                    focus::flush_field_commit(
                        world,
                        state,
                        stream.as_deref_mut(),
                        routed.canvas,
                        routed.window,
                        routed.modifiers,
                    );
                    push_focus_change(
                        world,
                        state,
                        stream.as_deref_mut(),
                        routed.canvas,
                        routed.window,
                        routed.modifiers,
                        previous.map(|node| UIActionSource::new(world, state, node)),
                        Some(UIActionSource::new(world, state, target)),
                    );
                }
            }
            Some((reduce::PressFocus::Blur, true)) => {
                focused = true;
                if let Some(Some(previous)) = focus::seat_focus(world, state, None, focus::UIFocusModality::Pointer) {
                    focus::flush_field_commit(
                        world,
                        state,
                        stream.as_deref_mut(),
                        routed.canvas,
                        routed.window,
                        routed.modifiers,
                    );
                    push_focus_change(
                        world,
                        state,
                        stream.as_deref_mut(),
                        routed.canvas,
                        routed.window,
                        routed.modifiers,
                        Some(UIActionSource::new(world, state, previous)),
                        None,
                    );
                }
            }
            _ => {}
        }
    }

    if pointer.down == Some(UIPointerButton::Primary)
        && let (Some(target), Some(position)) = (primary.hovered, primary.position)
    {
        field_input::pointer_clear(
            world,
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
    world: &mut World,
    state: &mut MountedUIInstance,
    mut stream: Option<&mut UIActionSink<'_>>,
    routed: &RoutedFrame<'_>,
    primary: &Primary,
    extend: bool,
) {
    for ((frame, target), position) in routed.pointers.iter().zip(routed.targets).zip(routed.positions) {
        match split::pointer(world, state, frame, *target, *position) {
            Some(split::SplitPointerEvent::Drag(owner, value)) => {
                push_number_input(
                    world,
                    state,
                    stream.as_deref_mut(),
                    routed.canvas,
                    UIActionSource::new(world, state, owner),
                    routed.window,
                    routed.modifiers,
                    value,
                );
            }
            Some(split::SplitPointerEvent::Commit(owner, value)) => {
                push_number_changed(
                    world,
                    state,
                    stream.as_deref_mut(),
                    routed.canvas,
                    UIActionSource::new(world, state, owner),
                    routed.window,
                    routed.modifiers,
                    value,
                );
            }
            None => {}
        }
    }

    let pointer = &primary.frame;
    let Some(pressed) = primary.pressed.filter(|&pressed| {
        let views = UIWorldViews::new(world);
        !is_within_disabled_control(views.tree(state), pressed)
    }) else {
        return;
    };
    if picker::hold(
        world,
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
    let (control, kind) = {
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        let control = nearest_interactive_control(view, pressed);
        let kind = control.and_then(|control| control_kind(view, control));
        (control, kind)
    };

    // Native slider drag: after a press on (or within) a slider, the press and each
    // move while the primary button is held track the pointer across the rail, emitting
    // live `input` events; `change` fires on release if the final value differs.
    let press = pointer.down == Some(UIPointerButton::Primary);
    let moved = pointer.delta != [0.0, 0.0];
    if (press || moved)
        && pointer.buttons.contains(UIPointerButtons::PRIMARY)
        && let (Some(slider), Some(ControlKind::Slider), Some(position)) = (control, kind, primary.position)
    {
        if press {
            let initial_value = {
                let views = UIWorldViews::new(world);
                controls::control_value(views.tree(state), slider)
            };
            state.slider_drag_commit = Some(acacia_ui_mount::mounted::interaction::SliderDragCommit {
                control: slider,
                pointer: pointer.pointer,
                initial_value,
            });
        }
        if let Some(value) = controls::set_slider_value_from_pointer(world, state, slider, position[0]) {
            push_number_input(
                world,
                state,
                stream,
                routed.canvas,
                UIActionSource::new(world, state, slider),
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
        let select = state.style(world, pressed).user_select;
        text_edit::place_caret(world, state, input, position, extend, select);
    }
}

/// Report the release, and the click it completes.
///
/// An indirect pointer completes a click by letting go inside the control it
/// pressed, whatever is over it there now; a direct one completes a tap,
/// published by gesture recognition once the contact is no pan or pinch. A
/// `clickless` release, one that ended a drag or asked for a context menu,
/// completes none, and a cancelled press is no release.
#[allow(clippy::too_many_arguments)]
pub(super) fn release(
    world: &mut World,
    state: &mut MountedUIInstance,
    mut stream: Option<&mut UIActionSink<'_>>,
    routed: &RoutedFrame<'_>,
    primary: &Primary,
    clickless: bool,
    pressed_disclosure: bool,
    select_host: Option<&mut super::super::select::SelectMenuHost<'_>>,
) -> Option<Entity> {
    let pointer = &primary.frame;
    picker::release(state, pointer);
    if let Some(button) = pointer.cancel {
        cancel(world, state, stream, routed, pointer, button, primary.pressed);
        return None;
    }
    // Letting the primary button go ends the slider drag this pointer began,
    // even where the slider can no longer report it, so no later release
    // commits it.
    let slider_drag = if pointer.up == Some(UIPointerButton::Primary) {
        state
            .slider_drag_commit
            .take_if(|commit| commit.pointer == pointer.pointer)
    } else {
        None
    };
    let (Some(button), Some(target)) = (pointer.up, primary.pressed) else {
        return None;
    };
    let disabled = {
        let views = UIWorldViews::new(world);
        is_within_disabled_control(views.tree(state), target)
    };
    if disabled {
        return None;
    }
    let facts = pointer_facts(pointer, button, [0.0, 0.0]);
    let key = UIEventId::Press.at(UIEventPhase::End);
    push_pointer(world, state, stream.as_deref_mut(), routed, target, key, facts);
    if let Some(commit) = slider_drag {
        let current = {
            let views = UIWorldViews::new(world);
            controls::control_value(views.tree(state), commit.control)
        };
        if current != commit.initial_value {
            push_number_changed(
                world,
                state,
                stream.as_deref_mut(),
                routed.canvas,
                UIActionSource::new(world, state, commit.control),
                routed.window,
                routed.modifiers,
                current,
            );
        }
    }
    if button != UIPointerButton::Primary
        || !matches!(pointer.pointer_type, UIPointerType::Mouse | UIPointerType::Ray)
        || clickless
    {
        return None;
    }
    let click_target = primary
        .position
        .filter(|_| primary.hovered.is_some())
        .and_then(|point| release_click_target(world, state, target, point))?;
    let key = UIEventId::Click.at(UIEventPhase::End);
    push_pointer(world, state, stream.as_deref_mut(), routed, click_target, key, facts);
    let click = stream.as_deref().and_then(UIActionSink::pending_default);
    let activation = PointerActivation {
        position: primary.position,
        pressed_disclosure,
    };
    // A label's activation is a click at its control (HTML §4.10.4), so the
    // control hears the click it is about to act on, with this pointer's
    // facts as browsers forward them.
    let labelled = {
        let views = UIWorldViews::new(world);
        controls::label::activatable_target(views.tree(state), click_target)
    };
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
        double_click(world, state, stream, routed, click_target, facts);
        return None;
    }
    if let Some(control) = labelled {
        push_pointer(world, state, stream.as_deref_mut(), routed, control, key, facts);
    }
    let listened = click.or_else(|| stream.as_deref().and_then(UIActionSink::pending_default));
    let invoked = match listened {
        Some(event) => {
            default_action::hold_activation(world, state, event, routed.modifiers, click_target, Some(activation));
            false
        }
        None => invoke_pointer(
            world,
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
    double_click(world, state, stream, routed, click_target, facts);
    invoked.then_some(click_target)
}

/// Report `dblclick` once the click `facts` describes completes the second
/// click of a pair, at the deepest element both clicks of the pair landed
/// in, and remember this click as the one the next may pair with (UI Events
/// §4.3.3). Every even click of a streak completes a pair; the platform's
/// double-click limits decide how long the streak runs.
pub(super) fn double_click(
    world: &World,
    state: &mut MountedUIInstance,
    stream: Option<&mut UIActionSink<'_>>,
    routed: &RoutedFrame<'_>,
    target: Entity,
    facts: UIPointerFacts,
) {
    let previous = state.last_click.and_then(|element| state.resolve(world, element).ok());
    state.last_click = Some(state.identify(target));
    if facts.click_count < 2 || !facts.click_count.is_multiple_of(2) {
        return;
    }
    let Some(node) = previous.and_then(|previous| {
        let views = UIWorldViews::new(world);
        reduce::lowest_common_ancestor(views.tree(state), previous, target)
    }) else {
        return;
    };
    let key = UIEventId::DoubleClick.at(UIEventPhase::End);
    push_pointer(world, state, stream, routed, node, key, facts);
}

/// The button whose press asks for a context menu, which its release opens
/// on every platform: the secondary button, and on macOS the primary button
/// pressed with Control alone held.
pub(super) fn menu_button(
    pointer: &UIInputPointerFrame,
    modifiers: UIActionModifiers,
    macos: bool,
) -> Option<UIPointerButton> {
    match pointer.down? {
        UIPointerButton::Secondary => Some(UIPointerButton::Secondary),
        UIPointerButton::Primary if macos && modifiers == UIActionModifiers::CONTROL => Some(UIPointerButton::Primary),
        _ => None,
    }
}

/// Report `contextmenu` on the element the pointer asked about with
/// `button`, then raise the menu the author gave it at the pointer.
pub(super) fn context_menu(
    world: &mut World,
    state: &mut MountedUIInstance,
    mut stream: Option<&mut UIActionSink<'_>>,
    routed: &RoutedFrame<'_>,
    primary: &Primary,
    button: UIPointerButton,
    witness: &mut popup::PressWitness,
) {
    let over_disabled = {
        let views = UIWorldViews::new(world);
        primary.over_disabled(views.tree(state))
    };
    if over_disabled {
        return;
    }
    let (Some(target), Some(position)) = (primary.hovered, primary.position) else {
        return;
    };
    let facts = pointer_facts(&primary.frame, button, [0.0, 0.0]);
    let key = UIEventId::ContextMenu.at(UIEventPhase::End);
    push_pointer(world, state, stream.as_deref_mut(), routed, target, key, facts);
    popup::context_menu(
        world,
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
    world: &World,
    state: &MountedUIInstance,
    mut stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    window: WindowId,
    modifiers: UIActionModifiers,
    target: Entity,
    pointer: &UIInputPointerFrame,
    wheels: &[UIInputWheel],
) {
    let facts = pointer_facts(pointer, UIPointerButton::None, [0.0, 0.0]);
    for wheel in wheels {
        let [x, y] = scrolling::wheel_axes(wheel.raw_delta, modifiers, cfg!(target_os = "macos"));
        if x == 0.0 && y == 0.0 {
            continue;
        }
        let payload = UIActionWheel {
            facts,
            delta_x: -x,
            delta_y: -y,
            delta_mode: wheel.delta_mode,
            reserved: UIReserved32::ZERO,
        };
        acacia_ui_mount::systems::push_node_event(
            world,
            stream.as_deref_mut(),
            state,
            canvas,
            target,
            window,
            UIEventId::Wheel.at(UIEventPhase::End),
            modifiers,
            UIActionPayloadData::Wheel(payload),
        );
    }
}

/// End `pointer`'s press on `pressed` without a release: `pointercancel`
/// takes the place of `pointerup` and the click, and the slider the pointer
/// was dragging keeps the value it reached without committing it.
pub(super) fn cancel(
    world: &World,
    state: &mut MountedUIInstance,
    stream: Option<&mut UIActionSink<'_>>,
    routed: &RoutedFrame<'_>,
    pointer: &UIInputPointerFrame,
    button: UIPointerButton,
    pressed: Option<Entity>,
) {
    if state
        .slider_drag_commit
        .as_ref()
        .is_some_and(|commit| commit.pointer == pointer.pointer)
    {
        state.slider_drag_commit = None;
    }
    let Some(target) = pressed.filter(|&target| {
        let views = UIWorldViews::new(world);
        !is_within_disabled_control(views.tree(state), target)
    }) else {
        return;
    };
    let facts = pointer_facts(pointer, button, [0.0, 0.0]);
    push_pointer(
        world,
        state,
        stream,
        routed,
        target,
        UIEventId::Press.at(UIEventPhase::Cancel),
        facts,
    );
}

#[cfg(test)]
#[path = "../tests/lib/dispatch/pointer.rs"]
mod tests;
