//! What a step's keys do on the canvas the window's keys are going to.
//!
//! Only the window the keys are going to edits, steps or navigates: a field
//! or a slider left focused on another window keeps what it holds.

use acacia_ui_api::UiActionModifiers;

use super::super::frame::{KeyboardFrame, RoutedFrame};
use super::super::publish::{invoke, keyboard_target, push_number_changed};
use super::super::scrolling::Scrolling;
use super::super::{collection, field_input, navigate, panels, select, split};
use super::*;

/// What the window's keys are addressed to this step, decided once for the
/// whole window before any canvas reads them.
pub(super) struct Keys<'k> {
    pub(super) keyboard: &'k KeyboardFrame,
    /// The focused element reserves this key for its consumer.
    pub(super) claimed: bool,
    /// The focus step, and the one canvas that answers for it.
    pub(super) navigating: Option<navigate::Navigation>,
    /// The chord's command: the canvas that answers for it, the element it
    /// invokes and the modifiers the command carries.
    pub(super) commanding: Option<(acacia_core::Entity, u32, UiActionModifiers)>,
    pub(super) now: f64,
}

/// What the keys did on this canvas that the window's answer reads.
#[derive(Default)]
pub(super) struct Typed {
    /// A focused element took Escape, so no popup closes on it.
    pub(super) escape_consumed: bool,
    /// Focus navigation moved focus onto this canvas.
    pub(super) navigated: bool,
}

/// Route the keys through this canvas's focused element: text editing, panel
/// and split stepping, slider stepping, select keys, scrolling by key, focus
/// navigation and the command a chord or an activation key stands for.
pub(super) fn route(
    state: &mut MountedUiInstance,
    mut stream: Option<&mut UiActionStream>,
    routed: &RoutedFrame<'_>,
    keys: &Keys<'_>,
    scrolling: &mut Scrolling<'_>,
    input_frames: Option<&mut acacia_window::WindowInputFrames>,
    window_commands: Option<&mut acacia_window::WindowCommands>,
) -> Typed {
    let (entity, window, modifiers) = (routed.canvas, routed.window, routed.modifiers);
    let keyboard = keys.keyboard;
    let mut typed = Typed::default();
    if keys.claimed {
        command(state, stream, routed, keys);
        typed.escape_consumed = true;
        return typed;
    }

    // Native text editing: apply committed text exactly once, keep IME
    // preedit outside the DOM value, and edit by grapheme boundaries.
    if let Some(focused) = state.focused_node {
        let is_editable = control_kind(state.view(), focused) == Some(ControlKind::TextInput)
            && !state.is_disabled(focused);
        if is_editable {
            typed.escape_consumed = field_input::keyboard(
                state,
                focused,
                keyboard,
                stream.as_deref_mut(),
                entity,
                window,
                input_frames,
                window_commands,
            );
        }
    }

    panels::keyboard(state, stream.as_deref_mut(), entity, keyboard);
    if let Some((owner, value)) = split::keyboard(state, keyboard) {
        push_number_changed(
            stream.as_deref_mut(),
            entity,
            UiActionSource::new(state, owner),
            window,
            modifiers,
            value,
        );
    }

    // Native slider stepping: arrow/page/home/end keys nudge a focused
    // slider through the shared step math and stream the clamped result via
    // the same value-attribute write path as a pointer drag. The keys are
    // the focused window's, so a slider on any other window does not move.
    if let (Some(op), Some(focused)) = (keyboard.slider_step, state.focused_node) {
        let is_slider = control_kind(state.view(), focused) == Some(ControlKind::Slider)
            && !state.is_disabled(focused);
        if is_slider {
            if let Some(value) = controls::step_slider_value(state, focused, op) {
                push_number_changed(
                    stream.as_deref_mut(),
                    entity,
                    UiActionSource::new(state, focused),
                    window,
                    modifiers,
                    value,
                );
            }
        }
    }

    select::keyboard(state, stream.as_deref_mut(), entity, keyboard, keys.now);

    // Native scrolling by key: the stepping keys a slider did not take
    // reach the box the focused element sits in.
    let jumped = collection::jump(
        state,
        stream.as_deref_mut(),
        entity,
        modifiers,
        keyboard.slider_step,
    );
    if !jumped {
        scrolling.keys(state, keyboard.slider_step);
    }

    // Keyboard focus navigation. A canvas that navigated has taken the
    // window's focus exactly as a press would.
    if let Some(navigation) = keys.navigating.filter(|moving| moving.canvas == entity) {
        typed.navigated =
            navigate::apply(state, stream.as_deref_mut(), window, modifiers, navigation);
    }

    command(state, stream, routed, keys);
    typed
}

fn command(
    state: &mut MountedUiInstance,
    stream: Option<&mut UiActionStream>,
    routed: &RoutedFrame<'_>,
    keys: &Keys<'_>,
) {
    let (entity, window) = (routed.canvas, routed.window);
    // An authored chord stands for the same command a press on the
    // element stands for, so it is invoked rather than published apart.
    if let Some((_, target, command_modifiers)) =
        keys.commanding.filter(|&(canvas, _, _)| canvas == entity)
    {
        invoke(state, stream, entity, window, command_modifiers, target);
    } else if keys.commanding.is_none() && !keys.claimed {
        if let Some((target, key_modifiers)) = keyboard_target(state, keys.keyboard) {
            invoke(state, stream, entity, window, key_modifiers, target);
        }
    }
}
