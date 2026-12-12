//! What a step's keys do on the canvas the window's keys are going to.

use acacia_ui_api::{
    UiActionModifiers, UiActionPayloadData, UiPointerButton, UiPointerButtons, UiPointerFacts, UiPointerId,
    UiPointerType, UiUnitScalar, UiValue,
};

use acacia_ui_mount::mounted::interaction::DefaultAction;

use super::super::publish::{activate_by_keys, invoke, keyboard_target, push_number_changed, push_number_input};
use super::super::routing::RoutedFrame;
use super::super::scrolling::Scrolling;
use super::super::{collection, default_action, field_input, navigate, panels, select, split};
use super::*;

/// What the window's keys are addressed to this step, decided once for the
/// whole window before any canvas reads them.
pub(super) struct Keys<'k> {
    pub(super) keyboard: &'k UiInputKeyStep,
    /// The one canvas on this window receiving semantic `UiEventId::Key` events.
    pub(super) key_recipient: Option<acacia_core::Entity>,
    /// The focused element reserves this key for its consumer.
    pub(super) claimed: bool,
    /// The focus step, and the one canvas that answers for it.
    pub(super) navigating: Option<navigate::Navigation>,
    /// The chord's command: the canvas that answers for it, the element it
    /// invokes and the modifiers the command carries.
    pub(super) commanding: Option<(acacia_core::Entity, u32, UiActionModifiers)>,
    pub(super) time: Option<&'k acacia_app::Time>,
    pub(super) allow_gamepad_osk: bool,
    pub(super) active_osk_canvas: Option<acacia_core::Entity>,
    /// Whether Escape may cancel a focused text field edit. False when a
    /// dismissable dialog or popover sits above the field and owns Escape.
    pub(super) allow_field_escape: bool,
}

/// What the keys did on this canvas that the window's answer reads.
#[derive(Default)]
pub(super) struct Typed {
    /// A focused element took Escape, so no popup closes on it.
    pub(super) escape_consumed: bool,
    /// Focus navigation moved focus onto this canvas.
    pub(super) navigated: bool,
    /// Invoked `acacia-osk-key` inside an active modal OSK canvas.
    pub(super) osk_key: Option<String>,
    /// Request to open the modal OSK fallback for a focused text field.
    pub(super) open_osk: Option<(u32, acacia_ui_api::input_port::UiTextInputPurpose)>,
}

pub(super) struct PlatformKeyHost<'a> {
    pub(super) input_frames: Option<&'a mut acacia_window::WindowInputFrames>,
    pub(super) window_commands: Option<&'a mut acacia_window::WindowCommands>,
    pub(super) select_host: Option<super::super::select::SelectMenuHost<'a>>,
}

/// Route the keys through this canvas's focused element: semantic Key events,
/// text editing, panel and split stepping, slider stepping, select keys,
/// scrolling by key, focus navigation, and commands.
pub(super) fn route(
    state: &mut MountedUiInstance,
    mut stream: Option<&mut UiActionSink<'_>>,
    routed: &RoutedFrame<'_>,
    keys: &Keys<'_>,
    scrolling: &mut Scrolling<'_>,
    mut host: PlatformKeyHost<'_>,
) -> Typed {
    let (entity, window, modifiers) = (routed.canvas, routed.window, routed.modifiers);
    let keyboard = keys.keyboard;
    let mut typed = Typed::default();

    let keys_heard = if keys.key_recipient == Some(entity) && !keyboard.key_events.is_empty() {
        publish_key_events(state, stream.as_deref_mut(), entity, window, &keyboard.key_events)
    } else {
        Vec::new()
    };

    if keys.claimed {
        command(state, stream, routed, keys, &keys_heard, host.select_host.as_mut());
        typed.escape_consumed = true;
        return typed;
    }

    // Native text editing: apply committed text exactly once, keep IME
    // preedit outside the DOM value, and edit by grapheme boundaries.
    if let Some(focused) = state.focused_node {
        let is_editable =
            control_kind(state.view(), focused) == Some(ControlKind::TextInput) && !state.is_disabled(focused);
        if is_editable {
            let readonly = state.view().value(focused, "readonly").is_some();
            let trigger_osk = keys.allow_gamepad_osk && !readonly && keyboard.submit && !keyboard.submit_from_keyboard;
            let field_step = if trigger_osk {
                typed.open_osk = Some((
                    focused,
                    crate::text_edit::element_text_input_purpose(state.view(), focused),
                ));
                let mut suppressed = keyboard.clone();
                suppressed.submit = false;
                suppressed.submit_activate = false;
                std::borrow::Cow::Owned(suppressed)
            } else {
                std::borrow::Cow::Borrowed(keyboard)
            };
            typed.escape_consumed = field_input::keyboard(
                state,
                focused,
                field_step.as_ref(),
                keys.allow_field_escape,
                stream.as_deref_mut(),
                entity,
                window,
                host.input_frames,
                host.window_commands,
                &keys_heard,
            );
        }
    }

    panels::keyboard(state, stream.as_deref_mut(), entity, keyboard);
    if let Some((owner, value)) = split::keyboard(state, keyboard) {
        let source = UiActionSource::new(state, owner);
        push_number_input(stream.as_deref_mut(), entity, source.clone(), window, modifiers, value);
        push_number_changed(stream.as_deref_mut(), entity, source, window, modifiers, value);
    }

    let step = keyboard.step.map(step_op_from_port);
    if let (Some(op), Some(focused)) = (step, state.focused_node) {
        let is_slider = control_kind(state.view(), focused) == Some(ControlKind::Slider) && !state.is_disabled(focused);
        if is_slider && let Some(value) = controls::step_slider_value(state, focused, op) {
            let source = UiActionSource::new(state, focused);
            push_number_input(stream.as_deref_mut(), entity, source.clone(), window, modifiers, value);
            push_number_changed(stream.as_deref_mut(), entity, source, window, modifiers, value);
        }
    }

    let now = acacia_ui_mount::systems::clock_time_secs(keys.time, state.clock);
    select::keyboard(
        state,
        stream.as_deref_mut(),
        entity,
        keyboard,
        now,
        host.select_host.as_mut(),
    );

    let jumped = collection::jump(state, stream.as_deref_mut(), entity, modifiers, step);
    if !jumped {
        scrolling.keys(state, step);
    }

    if let Some(navigation) = keys.navigating.filter(|moving| moving.canvas == entity) {
        typed.navigated = navigate::apply(state, stream.as_deref_mut(), window, modifiers, navigation);
    }

    let previous_focus = state.focused_node;
    if let Some(target) = command(state, stream, routed, keys, &keys_heard, host.select_host.as_mut()) {
        if state.focused_node != previous_focus {
            typed.navigated = true;
        }
        if keys.active_osk_canvas == Some(entity)
            && let Some(osk_key) = state.view().value(target, "acacia-osk-key")
        {
            typed.osk_key = Some(osk_key.to_owned());
        }
    }
    typed
}

/// Publish the step's key transitions at the focused element, and answer
/// the records of each `keydown` and `keyup` a listener may cancel: what the
/// keys go on to do is their default.
fn publish_key_events(
    state: &MountedUiInstance,
    mut stream: Option<&mut UiActionSink<'_>>,
    canvas: acacia_core::Entity,
    window: WindowId,
    events: &[acacia_ui_api::input_port::UiInputKeyTransition],
) -> Vec<std::ops::Range<u64>> {
    let mut heard = Vec::new();
    let target = state
        .focused_node
        .filter(|&node| node_accepts_input(state, node))
        .unwrap_or_else(|| focus::active_trap(state.view()).unwrap_or_else(|| state.view().root()));
    if !node_accepts_input(state, target) {
        return heard;
    }
    let source = UiActionSource::new(state, target);
    for event in events {
        let Some(sink) = stream.as_deref_mut() else {
            break;
        };
        let Some(text) = sink.push_text(&event.key) else {
            continue;
        };
        let key = UiEventKey::key(&event.key, event.phase);
        let from = default_action::cursor(Some(&*sink));
        push_ui_event(
            Some(sink),
            canvas,
            source.clone(),
            window,
            key,
            event.modifiers,
            UiActionPayloadData::Value(UiValue::text(text)),
        );
        heard.extend(default_action::listened(state, stream.as_deref(), target, key, from));
    }
    heard
}

/// Run the command the step's chord names, or activate the element its keys
/// activate. Activation is the default of the keys, held while a listener
/// of one of them may cancel it.
fn command(
    state: &mut MountedUiInstance,
    stream: Option<&mut UiActionSink<'_>>,
    routed: &RoutedFrame<'_>,
    keys: &Keys<'_>,
    keys_heard: &[std::ops::Range<u64>],
    select_host: Option<&mut super::super::select::SelectMenuHost<'_>>,
) -> Option<u32> {
    let (entity, window) = (routed.canvas, routed.window);
    if let Some((_, target, command_modifiers)) = keys.commanding.filter(|&(canvas, _, _)| canvas == entity) {
        invoke(state, stream, entity, window, command_modifiers, target, select_host);
        return Some(target);
    } else if keys.commanding.is_none()
        && !keys.claimed
        && let Some((target, key_modifiers)) = keyboard_target(state, keys.keyboard)
    {
        let click = clicks_when_activated(state.view(), target);
        if keys_heard.is_empty() {
            activate_by_keys(state, stream, entity, window, key_modifiers, target, click, select_host);
        } else {
            let target_id = state.identify(target);
            let action = DefaultAction::KeyActivate {
                target: target_id,
                click,
            };
            default_action::hold(state, keys_heard.to_vec(), key_modifiers, action);
        }
        return Some(target);
    }
    None
}

/// Whether HTML activates `target` by firing `click` at it: a button, a
/// checkbox, a radio, a summary or a link. Rows, columns and elements that
/// only carry a command are Acacia's own and activate without one.
fn clicks_when_activated(view: MountedDom<'_>, target: u32) -> bool {
    match control_kind(view, target) {
        Some(ControlKind::Button | ControlKind::Toggle | ControlKind::Radio | ControlKind::Disclosure) => true,
        Some(_) => false,
        None => controls::is_link(view, target),
    }
}

/// Report `contextmenu` at the focused element when a key asked for its
/// context menu, or at the document when nothing is focused, then raise the
/// menu the author gave it against it. No pointer asked: the facts name none
/// and stand at the middle of the element's box.
pub(super) fn context_menu(
    state: &mut MountedUiInstance,
    mut stream: Option<&mut UiActionSink<'_>>,
    routed: &RoutedFrame<'_>,
    frame_context: &UiFrameContext,
    runtime_viewport: Option<[f32; 4]>,
    witness: &mut super::super::popup::PressWitness,
) {
    let target = state
        .focused_node
        .filter(|&node| node_accepts_input(state, node))
        .unwrap_or_else(|| state.view().root());
    let [window_x, window_y] = state
        .layout_rect(target)
        .and_then(|rect| {
            window_position_from_canvas(
                state,
                [rect.x + rect.width * 0.5, rect.y + rect.height * 0.5],
                &frame_context.window_sizes,
                frame_context.authoring_preview.as_ref(),
                runtime_viewport,
            )
        })
        .unwrap_or_default();
    let facts = UiPointerFacts {
        pointer: UiPointerId::ZERO,
        pointer_type: UiPointerType::Mouse,
        button: UiPointerButton::None,
        buttons: UiPointerButtons::EMPTY,
        window_x,
        window_y,
        delta_x: 0.0,
        delta_y: 0.0,
        pressure: UiUnitScalar::ZERO,
        click_count: 1,
    };
    acacia_ui_mount::systems::push_node_event(
        stream.as_deref_mut(),
        state,
        routed.canvas,
        target,
        routed.window,
        UiEventId::ContextMenu.at(UiEventPhase::End),
        routed.modifiers,
        UiActionPayloadData::Pointer(facts),
    );
    super::super::popup::context_menu(state, stream, witness, routed.canvas, target, None, routed.modifiers);
}
