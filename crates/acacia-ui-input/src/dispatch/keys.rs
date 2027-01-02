//! What a step's keys do on the canvas the window's keys are going to.

use acacia_ui_api::{
    UIActionPayloadData, UIPointerButton, UIPointerButtons, UIPointerFacts, UIPointerId, UIPointerType,
};

use super::super::publish::{
    activate_without_pointer, clicks_when_activated, keyboard_target, push_number_changed, push_number_input,
};
use super::super::routing::RoutedFrame;
use super::super::scrolling::Scrolling;
use super::super::{collection, field_input, navigate, panels, picker, select, split};
use super::*;

/// What the window's keys are addressed to this step, decided once for the
/// whole window before any canvas reads them.
pub(super) struct Keys<'k> {
    pub(super) keyboard: &'k UIInputKeyStep,
    /// The one canvas on this window receiving semantic `UIEventId::Key` events.
    pub(super) key_recipient: Option<Entity>,
    /// The focus step, and the one canvas that answers for it.
    pub(super) navigating: Option<navigate::Navigation>,
    pub(super) allow_gamepad_osk: bool,
    pub(super) active_osk_canvas: Option<Entity>,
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
    pub(super) open_osk: Option<(Entity, acacia_input_core::raw::TextInputPurpose)>,
}

pub(super) struct PlatformKeyHost<'a> {
    pub(super) input_frames: Option<&'a mut acacia_window::WindowInputFrames>,
    pub(super) window_commands: Option<&'a mut acacia_window::WindowCommands>,
    pub(super) select_host: Option<super::super::select::SelectMenuHost<'a>>,
}

/// Route the keys through this canvas's focused element: semantic Key events,
/// text editing, panel and split stepping, slider stepping, select keys,
/// scrolling by key, focus navigation, and commands.
#[allow(clippy::too_many_arguments)]
pub(super) fn route(
    world: &mut World,
    state: &mut MountedUIInstance,
    mut stream: Option<&mut UIActionSink<'_>>,
    routed: &RoutedFrame<'_>,
    keys: &Keys<'_>,
    now: f64,
    scrolling: &mut Scrolling<'_>,
    mut host: PlatformKeyHost<'_>,
) -> Typed {
    let (entity, window, modifiers) = (routed.canvas, routed.window, routed.modifiers);
    let keyboard = keys.keyboard;
    let mut typed = Typed::default();

    // Native text editing: apply committed text exactly once, keep IME
    // preedit outside the DOM value, and edit by grapheme boundaries.
    if let Some(focused) = state.focused_node {
        let editable = {
            let views = UIWorldViews::new(world);
            let view = views.tree(state);
            (control_kind(view, focused) == Some(ControlKind::TextInput) && !view.is_disabled(focused)).then(|| {
                let readonly = view.value(focused, "readonly").is_some();
                let purpose = crate::text_edit::element_text_input_purpose(view, focused);
                (readonly, purpose)
            })
        };
        if let Some((readonly, purpose)) = editable {
            let trigger_osk = keys.allow_gamepad_osk && !readonly && keyboard.submit && !keyboard.submit_from_keyboard;
            let field_step = if trigger_osk {
                typed.open_osk = Some((focused, purpose));
                let mut suppressed = keyboard.clone();
                suppressed.submit = false;
                suppressed.submit_activate = false;
                std::borrow::Cow::Owned(suppressed)
            } else {
                std::borrow::Cow::Borrowed(keyboard)
            };
            typed.escape_consumed = field_input::keyboard(
                world,
                state,
                focused,
                field_step.as_ref(),
                keys.allow_field_escape,
                stream.as_deref_mut(),
                entity,
                window,
                host.input_frames,
                host.window_commands,
            );
        }
    }

    panels::keyboard(world, state, stream.as_deref_mut(), entity, keyboard);
    if let Some((owner, value)) = split::keyboard(world, state, keyboard) {
        let source = UIActionSource::new(world, state, owner);
        push_number_input(
            world,
            state,
            stream.as_deref_mut(),
            entity,
            source.clone(),
            window,
            modifiers,
            value,
        );
        push_number_changed(
            world,
            state,
            stream.as_deref_mut(),
            entity,
            source,
            window,
            modifiers,
            value,
        );
    }

    let step = keyboard.step.map(step_op_from_port);
    if let (Some(op), Some(focused)) = (step, state.focused_node) {
        let is_slider = {
            let views = UIWorldViews::new(world);
            let view = views.tree(state);
            control_kind(view, focused) == Some(ControlKind::Slider) && !view.is_disabled(focused)
        };
        if is_slider && let Some(value) = controls::step_slider_value(world, state, focused, op) {
            let source = UIActionSource::new(world, state, focused);
            push_number_input(
                world,
                state,
                stream.as_deref_mut(),
                entity,
                source.clone(),
                window,
                modifiers,
                value,
            );
            push_number_changed(
                world,
                state,
                stream.as_deref_mut(),
                entity,
                source,
                window,
                modifiers,
                value,
            );
        }
    }

    select::keyboard(
        world,
        state,
        stream.as_deref_mut(),
        entity,
        keyboard,
        now,
        host.select_host.as_mut(),
    );
    picker::keyboard(world, state, stream.as_deref_mut(), entity, keyboard);

    let jumped = collection::jump(world, state, stream.as_deref_mut(), entity, modifiers, step);
    if !jumped {
        scrolling.keys(world, state, step);
    }

    if let Some(navigation) = keys.navigating.filter(|moving| moving.canvas == entity) {
        typed.navigated = navigate::apply(world, state, stream.as_deref_mut(), window, modifiers, navigation);
    }

    let previous_focus = state.focused_node;
    if let Some(target) = command(world, state, stream, routed, keys, host.select_host.as_mut()) {
        if state.focused_node != previous_focus {
            typed.navigated = true;
        }
        if keys.active_osk_canvas == Some(entity)
            && let Some(osk_key) = state.value_at(world, target, "acacia-osk-key")
        {
            typed.osk_key = Some(osk_key);
        }
    }
    typed
}

/// Activate the focused element when the step asks for it.
fn command(
    world: &mut World,
    state: &mut MountedUIInstance,
    stream: Option<&mut UIActionSink<'_>>,
    routed: &RoutedFrame<'_>,
    keys: &Keys<'_>,
    select_host: Option<&mut super::super::select::SelectMenuHost<'_>>,
) -> Option<Entity> {
    let (entity, window) = (routed.canvas, routed.window);
    if let Some((target, key_modifiers)) = keyboard_target(world, state, keys.keyboard) {
        let click = {
            let views = UIWorldViews::new(world);
            clicks_when_activated(views.tree(state), target)
        };
        activate_without_pointer(
            world,
            state,
            stream,
            entity,
            window,
            key_modifiers,
            target,
            click,
            select_host,
        );
        return Some(target);
    }
    None
}

/// Report `contextmenu` at the focused element when a key asked for its
/// context menu, or at the document when nothing is focused, then raise the
/// menu the author gave it against it. No pointer asked: the facts name none
/// and stand at the middle of the element's box.
#[allow(clippy::too_many_arguments)]
pub(super) fn context_menu(
    world: &mut World,
    state: &mut MountedUIInstance,
    mut stream: Option<&mut UIActionSink<'_>>,
    routed: &RoutedFrame<'_>,
    frame_context: &UIFrameContext,
    runtime_viewport: Option<[f32; 4]>,
    witness: &mut super::super::popup::PressWitness,
) {
    let target = state
        .focused_node
        .filter(|&node| node_accepts_input(world, state, node))
        .unwrap_or_else(|| state.root());
    let [window_x, window_y] = state
        .layout_rect(world, target)
        .and_then(|rect| {
            window_position_from_canvas(
                state,
                [rect.x() + rect.width() * 0.5, rect.y() + rect.height() * 0.5],
                &frame_context.window_sizes,
                frame_context.authoring_preview.as_ref(),
                runtime_viewport,
            )
        })
        .unwrap_or_default();
    let facts = UIPointerFacts::new(UIPointerId::NONE, UIPointerType::Mouse)
        .with_button(UIPointerButton::None)
        .with_buttons(UIPointerButtons::NONE)
        .with_window_x(window_x)
        .with_window_y(window_y)
        .with_delta_x(0.0)
        .with_delta_y(0.0)
        .with_pressure(0.0)
        .with_click_count(1);
    acacia_ui_mount::systems::push_node_event(
        world,
        stream.as_deref_mut(),
        state,
        routed.canvas,
        target,
        routed.window,
        UIEventId::ContextMenu.at(UIEventPhase::End),
        routed.modifiers,
        UIActionPayloadData::Pointer(facts),
    );
    super::super::popup::context_menu(
        world,
        state,
        stream,
        witness,
        routed.canvas,
        target,
        None,
        routed.modifiers,
    );
}
