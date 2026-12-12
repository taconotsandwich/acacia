//! What the primary pointer does on one canvas: the boundaries it crosses,
//! the press that focuses, what a held button drags, and the release that
//! clicks.

use acacia_ui_api::{UiActionPayloadData, UiPointerButton, UiPointerButtons, UiPointerType};

use super::super::publish::{invoke_pointer, pointer_facts, push_number_changed};
use super::super::routing::RoutedFrame;
use super::super::{field_input, reduce, split};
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
    state: &MountedUiInstance,
    stream: Option<&mut UiActionSink<'_>>,
    routed: &RoutedFrame<'_>,
    node: u32,
    key: UiEventKey,
    facts: acacia_ui_api::UiPointerFacts,
) {
    push_ui_event(
        stream,
        routed.canvas,
        UiActionSource::new(state, node),
        routed.window,
        key,
        routed.modifiers,
        UiActionPayloadData::Pointer(facts),
    );
}

/// Report the boundary the pointer crossed: out of what it was over and into
/// what it is over now.
pub(super) fn cross(
    state: &mut MountedUiInstance,
    mut stream: Option<&mut UiActionSink<'_>>,
    routed: &RoutedFrame<'_>,
    pointer: &UiInputPointerFrame,
    hovering: Option<u32>,
) {
    if state.hovered_node == hovering {
        return;
    }
    let facts = pointer_facts(pointer, UiPointerButton::None, [0.0, 0.0]);
    if let Some(previous) = state.hovered_node {
        let key = UiEventId::Hover.at(UiEventPhase::End);
        push_pointer(state, stream.as_deref_mut(), routed, previous, key, facts);
    }
    if let Some(current) = hovering {
        let key = UiEventId::Hover.at(UiEventPhase::Start);
        push_pointer(state, stream, routed, current, key, facts);
    }
    state.hovered_node = hovering;
}

/// Report the motion and the press the pointer made.
///
/// Motion is addressed to the element the pointer is bound to: the boundary
/// crossings report leaving an element, this reports movement a held element
/// is entitled to hear about even once the pointer has left it.
pub(super) fn report(
    state: &MountedUiInstance,
    mut stream: Option<&mut UiActionSink<'_>>,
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
    state: &mut MountedUiInstance,
    mut stream: Option<&mut UiActionSink<'_>>,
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
                    && let Some(previous) = focus::seat_focus(state, Some(target), focus::UiFocusModality::Pointer)
                {
                    focused = true;
                    push_focus_change(
                        stream.as_deref_mut(),
                        routed.canvas,
                        routed.window,
                        routed.modifiers,
                        previous.map(|node| UiActionSource::new(state, node)),
                        Some(UiActionSource::new(state, target)),
                    );
                }
            }
            reduce::PressFocus::Preserve => {}
            reduce::PressFocus::Blur => {
                if pointer.down == Some(UiPointerButton::Primary) && !covered && focus::may_take(state.view(), None) {
                    focused = true;
                    if let Some(Some(previous)) = focus::seat_focus(state, None, focus::UiFocusModality::Pointer) {
                        push_focus_change(
                            stream.as_deref_mut(),
                            routed.canvas,
                            routed.window,
                            routed.modifiers,
                            Some(UiActionSource::new(state, previous)),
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
    state: &mut MountedUiInstance,
    mut stream: Option<&mut UiActionSink<'_>>,
    routed: &RoutedFrame<'_>,
    primary: &Primary,
    extend: bool,
) {
    for ((frame, target), position) in routed.pointers.iter().zip(routed.targets).zip(routed.positions) {
        if let Some((owner, value)) = split::pointer(state, frame, *target, *position) {
            push_number_changed(
                stream.as_deref_mut(),
                routed.canvas,
                UiActionSource::new(state, owner),
                routed.window,
                routed.modifiers,
                value,
            );
        }
    }

    let pointer = &primary.frame;
    let Some(pressed) = primary
        .pressed
        .filter(|&pressed| !is_within_disabled_control(state.view(), pressed))
    else {
        return;
    };
    let control = nearest_interactive_control(state.view(), pressed);
    let kind = control.and_then(|control| control_kind(state.view(), control));

    // Native slider drag: after a press on (or within) a slider, the press and each
    // move while the primary button is held track the pointer across the rail, as
    // Slint's slider follows `moved`; a pointer at rest leaves a written value alone.
    let press = pointer.down == Some(UiPointerButton::Primary);
    let moved = pointer.delta != [0.0, 0.0];
    if (press || moved)
        && pointer.buttons.contains(UiPointerButtons::PRIMARY)
        && let (Some(slider), Some(ControlKind::Slider), Some(position)) = (control, kind, primary.position)
        && let Some(value) = controls::set_slider_value_from_pointer(state, slider, position[0])
    {
        push_number_changed(
            stream,
            routed.canvas,
            UiActionSource::new(state, slider),
            routed.window,
            routed.modifiers,
            value,
        );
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
        let select = used_user_select(state.view(), pressed);
        text_edit::place_caret(state, input, position, extend, select);
    }
}

/// Used `user-select` value for `node` (CSS Basic UI 4 § 5.1): `user-select`
/// is not inherited, and `auto` resolves to the nearest ancestor's non-`auto`
/// value (`none`, `all`, or `text`), defaulting to `text`.
fn used_user_select(view: acacia_ui_mount::MountedDom<'_>, node: u32) -> UserSelect {
    let mut cursor = Some(node);
    while let Some(idx) = cursor {
        match view.style(idx).user_select {
            UserSelect::Auto => cursor = view.parent(idx),
            explicit => return explicit,
        }
    }
    UserSelect::Text
}

/// Report the release, and the click it completes.
///
/// An indirect pointer completes a click by letting go inside the control it
/// pressed, whatever is over it there now; a direct one completes a tap,
/// published by gesture recognition once the contact is no pan or pinch. A
/// completed drag is no click.
pub(super) fn release(
    state: &mut MountedUiInstance,
    mut stream: Option<&mut UiActionSink<'_>>,
    routed: &RoutedFrame<'_>,
    primary: &Primary,
    dragged: bool,
    pressed_disclosure: bool,
    select_host: Option<&mut super::super::select::SelectMenuHost<'_>>,
) -> Option<u32> {
    let pointer = &primary.frame;
    let (Some(button), Some(target)) = (pointer.up, primary.pressed) else {
        return None;
    };
    if is_within_disabled_control(state.view(), target) {
        return None;
    }
    let facts = pointer_facts(pointer, button, [0.0, 0.0]);
    let key = UiEventId::Press.at(UiEventPhase::End);
    push_pointer(state, stream.as_deref_mut(), routed, target, key, facts);
    if button != UiPointerButton::Primary
        || !matches!(pointer.pointer_type, UiPointerType::Mouse | UiPointerType::Ray)
        || dragged
    {
        return None;
    }
    let click_target = primary
        .position
        .filter(|_| primary.hovered.is_some())
        .and_then(|point| release_click_target(state, target, point))?;
    let key = UiEventId::Click.at(UiEventPhase::End);
    push_pointer(state, stream.as_deref_mut(), routed, click_target, key, facts);
    if invoke_pointer(
        state,
        stream,
        routed.canvas,
        routed.window,
        routed.modifiers,
        click_target,
        primary.position,
        pressed_disclosure,
        select_host,
    ) {
        return Some(click_target);
    }
    None
}
