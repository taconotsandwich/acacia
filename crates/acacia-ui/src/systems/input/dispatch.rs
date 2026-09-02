use acacia_ui_api::{
    UiActionCommand, UiActionModifiers, UiActionPayloadData, UiActionScroll, UiOptionElementId,
    UiOptionValue, UiPointerButton, UiPointerFacts, UiPointerId, UiPointerType, UiUnitScalar,
    UiValue, UiValueData,
};

use super::frame::{read_input_frame, PointerFrame};
use super::*;

/// The one logical pointer a mouse drives. Multi-pointer input names its own
/// pointers; this build routes exactly one.
const MOUSE_POINTER: UiPointerId = UiPointerId::new(1);

pub fn ui_input_system(world: &mut World) {
    let frame_context = ui_frame_context(world);
    let scale = frame_context
        .window_scales
        .get(&PRIMARY_WINDOW_ID)
        .copied()
        .unwrap_or(1.0);
    let Some((pointer, keyboard)) = read_input_frame(world, scale) else {
        return;
    };

    let world_space_pointer_positions = {
        let mut positions = HashMap::new();
        if let Some(store) = world.get_resource::<UiDocumentStore>() {
            for (&entity, state) in store.iter() {
                if state.render_mode == crate::canvas::RenderMode::WorldSpace {
                    positions.insert(
                        entity,
                        world_space_canvas_position(
                            world,
                            state,
                            pointer.position,
                            &frame_context.window_sizes,
                        ),
                    );
                }
            }
        }
        positions
    };

    // Whether any primary-window canvas ends the frame with a focused text
    // input. Drives the window's text-input (IME) enable state after the loop.
    let mut any_focused_input = false;

    {
        let resources = world.resources();
        let mut stream = resources.borrow_mut::<UiActionStream>();
        let Some(mut store) = resources.borrow_mut::<UiDocumentStore>() else {
            return;
        };

        for (&entity, state) in store.iter_mut() {
            if state.target_window != PRIMARY_WINDOW_ID {
                continue;
            }
            let window = state.target_window;
            let modifiers = keyboard.modifiers;
            if let Some(focused) = state.focused_node {
                if is_within_disabled_control(&state.dom, focused) {
                    text_edit::clear_text_composition(state);
                    state.focused_node = None;
                    state.caret = 0;
                    state.dom.mark_dirty(focused, DirtyFlags::PAINT_DIRTY);
                    push_ui_action(
                        stream.as_deref_mut(),
                        entity,
                        focused,
                        window,
                        UiActionKind::Blur,
                        modifiers,
                        UiActionPayloadData::Focus(UiOptionElementId::none()),
                    );
                }
            }
            let canvas_position = if state.render_mode == crate::canvas::RenderMode::WorldSpace {
                world_space_pointer_positions
                    .get(&entity)
                    .copied()
                    .flatten()
            } else {
                canvas_pointer_position(
                    state,
                    pointer.position,
                    &frame_context.window_sizes,
                    frame_context.authoring_preview.as_ref(),
                    screen_camera_viewport_for_state(state, &frame_context.camera_viewports),
                )
            };

            // Hit-test: depth-first order means later (deeper) nodes overwrite earlier ones
            let hovered_node =
                canvas_position.and_then(|position| hit_test_canvas_at(state, position));
            let disabled_target = hovered_node
                .map(|target| is_within_disabled_control(&state.dom, target))
                .unwrap_or(false);
            if state.hovered_node != hovered_node {
                if let Some(previous) = state.hovered_node {
                    push_ui_action(
                        stream.as_deref_mut(),
                        entity,
                        previous,
                        window,
                        UiActionKind::PointerExit,
                        modifiers,
                        UiActionPayloadData::Pointer(pointer_facts(
                            &pointer,
                            UiPointerButton::None,
                            [0.0, 0.0],
                        )),
                    );
                }
                if let Some(current) = hovered_node {
                    push_ui_action(
                        stream.as_deref_mut(),
                        entity,
                        current,
                        window,
                        UiActionKind::PointerEnter,
                        modifiers,
                        UiActionPayloadData::Pointer(pointer_facts(
                            &pointer,
                            UiPointerButton::None,
                            [0.0, 0.0],
                        )),
                    );
                }
                state.hovered_node = hovered_node;
            }

            // Motion over the element the pointer is on. The hover pair above
            // reports crossing a boundary; this reports movement within one.
            if let Some(current) = hovered_node {
                if pointer.delta != [0.0, 0.0] {
                    push_ui_action(
                        stream.as_deref_mut(),
                        entity,
                        current,
                        window,
                        UiActionKind::PointerMove,
                        modifiers,
                        UiActionPayloadData::Pointer(pointer_facts(
                            &pointer,
                            UiPointerButton::None,
                            pointer.delta,
                        )),
                    );
                }
            }

            if !disabled_target {
                if let (Some(button), Some(target)) = (pointer.down, hovered_node) {
                    state.pressed_node = Some(target);
                    push_ui_action(
                        stream.as_deref_mut(),
                        entity,
                        target,
                        window,
                        UiActionKind::PointerDown,
                        modifiers,
                        UiActionPayloadData::Pointer(pointer_facts(&pointer, button, [0.0, 0.0])),
                    );
                }
            }

            // Native control focus: a pointer press focuses a text input or slider,
            // and a press anywhere else (another control, or empty space) blurs.
            // Focus is canvas-level runtime state, mirrored onto `PseudoState::FOCUS`
            // in the pseudo pass below so `:focus` keeps resolving.
            if pointer.down.is_some() && !disabled_target {
                let focus_target = hovered_node
                    .and_then(|hovered| nearest_interactive_control(&state.dom, hovered))
                    .filter(|&idx| {
                        matches!(
                            control_kind(&state.dom.nodes[idx as usize]),
                            Some(ControlKind::TextInput | ControlKind::Slider)
                        )
                    });
                if state.focused_node != focus_target {
                    text_edit::clear_text_composition(state);
                    if let Some(previous) = state.focused_node {
                        state.dom.mark_dirty(previous, DirtyFlags::PAINT_DIRTY);
                    }
                    if let Some(next) = focus_target {
                        // Only a text input carries an editable caret; a slider seats
                        // it at the origin.
                        state.caret = if control_kind(&state.dom.nodes[next as usize])
                            == Some(ControlKind::TextInput)
                        {
                            state
                                .dom
                                .direct_text_content(next)
                                .as_deref()
                                .map(|text| text.len())
                                .unwrap_or(0)
                        } else {
                            0
                        };
                        state.dom.mark_dirty(next, DirtyFlags::PAINT_DIRTY);
                    }
                    let previous = state.focused_node;
                    state.focused_node = focus_target;
                    push_focus_change(
                        stream.as_deref_mut(),
                        entity,
                        window,
                        modifiers,
                        previous,
                        focus_target,
                    );
                }
            }

            // Native slider drag: while the pointer is held after pressing on (or
            // within) a slider, track the pointer across the rail. Because a press
            // frame is also a held frame, this covers click-on-track too.
            if pointer.any_held {
                if let Some(pressed) = state.pressed_node {
                    if !is_within_disabled_control(&state.dom, pressed) {
                        if let Some(slider) = nearest_interactive_control(&state.dom, pressed)
                            .filter(|&idx| {
                                control_kind(&state.dom.nodes[idx as usize])
                                    == Some(ControlKind::Slider)
                            })
                        {
                            if let Some(position) = canvas_position {
                                if let Some(value) = controls::set_slider_value_from_pointer(
                                    state,
                                    slider,
                                    position[0],
                                ) {
                                    push_number_changed(
                                        stream.as_deref_mut(),
                                        entity,
                                        slider,
                                        window,
                                        modifiers,
                                        value,
                                    );
                                }
                            }
                        }
                    }
                }
            }

            if let Some(button) = pointer.up {
                if let Some(target) = state.pressed_node {
                    if !is_within_disabled_control(&state.dom, target) {
                        push_ui_action(
                            stream.as_deref_mut(),
                            entity,
                            target,
                            window,
                            UiActionKind::PointerUp,
                            modifiers,
                            UiActionPayloadData::Pointer(pointer_facts(
                                &pointer,
                                button,
                                [0.0, 0.0],
                            )),
                        );
                        if hovered_node == Some(target) {
                            push_ui_action(
                                stream.as_deref_mut(),
                                entity,
                                target,
                                window,
                                UiActionKind::Click,
                                modifiers,
                                UiActionPayloadData::Pointer(pointer_facts(
                                    &pointer,
                                    button,
                                    [0.0, 0.0],
                                )),
                            );
                            // The authored `data-action` name is the semantic
                            // command a click stands for. It is published as its
                            // own action, so a consumer reads the command it
                            // subscribed to rather than re-deriving it from the
                            // pointer.
                            if let Some(action) = crate::action_id_for_node(&state.dom, target) {
                                push_ui_action(
                                    stream.as_deref_mut(),
                                    entity,
                                    target,
                                    window,
                                    UiActionKind::Command,
                                    modifiers,
                                    UiActionPayloadData::Command(UiActionCommand {
                                        action,
                                        argument: UiOptionValue::none(),
                                    }),
                                );
                            }
                            // Native toggle: a click (press+release on the same node)
                            // flips the runtime `checked` attribute. Runtime-only -- the
                            // authored `.html` is never rewritten. Marking STYLE_DIRTY
                            // (alongside PAINT_DIRTY) re-resolves styles so a
                            // `.toggle:checked { ... }` rule applies immediately; the
                            // STYLE_DIRTY flag also fans out to descendants so a
                            // `:checked` rule targeting inner parts restyles too.
                            if let Some(control) = nearest_interactive_control(&state.dom, target) {
                                if control_kind(&state.dom.nodes[control as usize])
                                    == Some(ControlKind::Toggle)
                                {
                                    let checked = state.dom.nodes[control as usize].is_checked();
                                    state.dom.nodes[control as usize].set_attribute(
                                        "checked",
                                        if checked { "false" } else { "true" },
                                    );
                                    state.dom.mark_dirty(
                                        control,
                                        DirtyFlags::STYLE_DIRTY | DirtyFlags::PAINT_DIRTY,
                                    );
                                    push_ui_action(
                                        stream.as_deref_mut(),
                                        entity,
                                        control,
                                        window,
                                        UiActionKind::ValueChanged,
                                        modifiers,
                                        UiActionPayloadData::Value(UiValue::boolean(!checked)),
                                    );
                                }
                            }
                        }
                    }
                }
                state.pressed_node = None;
            }

            // Native text editing: apply committed text exactly once, keep IME
            // preedit outside the DOM value, and edit by grapheme boundaries.
            if let Some(focused) = state.focused_node {
                let is_editable = control_kind(&state.dom.nodes[focused as usize])
                    == Some(ControlKind::TextInput)
                    && !state.dom.nodes[focused as usize].is_disabled();
                if is_editable {
                    let changed = text_edit::apply_text_input_frame(
                        state,
                        focused,
                        &keyboard.text_events,
                        &keyboard.composition,
                        keyboard.edit_keys,
                    );
                    if let (Some(text), Some(stream)) = (changed, stream.as_deref_mut()) {
                        push_text_changed(stream, entity, focused, window, modifiers, &text);
                    }
                }
            }

            // Native slider stepping: arrow/page/home/end keys nudge a focused
            // slider through the shared step math and stream the clamped result via
            // the same value-attribute write path as a pointer drag.
            if let (Some(op), Some(focused)) = (keyboard.slider_step, state.focused_node) {
                let is_slider = control_kind(&state.dom.nodes[focused as usize])
                    == Some(ControlKind::Slider)
                    && !state.dom.nodes[focused as usize].is_disabled();
                if is_slider {
                    if let Some(value) = controls::step_slider_value(state, focused, op) {
                        push_number_changed(
                            stream.as_deref_mut(),
                            entity,
                            focused,
                            window,
                            modifiers,
                            value,
                        );
                    }
                }
            }

            for i in 0..state.dom.nodes.len() {
                let idx = i as u32;
                let mut new_state = acacia_ui_style::PseudoState::empty();

                if hovered_node == Some(idx) {
                    new_state |= acacia_ui_style::PseudoState::HOVER;
                }
                if pointer.any_held && state.pressed_node == Some(idx) {
                    new_state |= acacia_ui_style::PseudoState::ACTIVE;
                }
                if state.focused_node == Some(idx) {
                    new_state |= acacia_ui_style::PseudoState::FOCUS;
                }

                let node = &state.dom.nodes[i];
                if node.pseudo_state != new_state {
                    let _ = node;
                    state.dom.nodes[i].pseudo_state = new_state;
                    state.dom.mark_dirty(idx, DirtyFlags::STYLE_DIRTY);
                }
            }

            // Scroll handling: find the scrollable ancestor of the hovered node
            // and apply the mouse wheel delta.
            if let Some(hovered) = hovered_node {
                if pointer.scroll[0] != 0.0 || pointer.scroll[1] != 0.0 {
                    if let Some(target_idx) = find_scrollable_ancestor(state, hovered) {
                        apply_scroll(state, target_idx, pointer.scroll);
                        push_ui_action(
                            stream.as_deref_mut(),
                            entity,
                            target_idx,
                            window,
                            UiActionKind::Scroll,
                            modifiers,
                            UiActionPayloadData::Scroll(UiActionScroll {
                                delta_x: pointer.scroll[0],
                                delta_y: pointer.scroll[1],
                            }),
                        );
                    }
                }
            }

            // Only a focused text input drives the window IME; a focused slider
            // takes keyboard steps without opening text input.
            if let Some(focused) = state.focused_node {
                if control_kind(&state.dom.nodes[focused as usize]) == Some(ControlKind::TextInput)
                {
                    any_focused_input = true;
                }
            }
        }
    }

    drop(frame_context);

    // Reconcile the window's text-input (IME) enable state with focus. This is
    // what makes committed characters flow to a focused input in a shipped
    // build; it is a no-op in headless tests that inject text directly. Only
    // push a command when the desired state actually differs from the current
    // one so the command queue is not spammed each frame.
    let current_text_input = {
        let windows = world.get_resource::<acacia_window::Windows>();
        let current = windows.as_deref().and_then(|windows| {
            windows
                .get(PRIMARY_WINDOW_ID)
                .map(|state| state.text_input_enabled)
        });
        drop(windows);
        current
    };
    let fallback_text_input = {
        let state = world.get_resource::<acacia_window::WindowState>();
        let current = state.as_deref().map(|state| state.text_input_enabled);
        drop(state);
        current
    };
    let current_text_input = current_text_input.or(fallback_text_input).unwrap_or(false);
    if current_text_input != any_focused_input {
        if let Some(commands) = world.get_resource_mut::<acacia_window::WindowCommands>() {
            commands.set_text_input_enabled_for(PRIMARY_WINDOW_ID, any_focused_input);
        }
    }
}

/// The pointer facts one action reports. Coordinates are logical window units;
/// a mouse reports full pressure while a button is held and none otherwise.
fn pointer_facts(
    pointer: &PointerFrame,
    button: UiPointerButton,
    delta: [f32; 2],
) -> UiPointerFacts {
    UiPointerFacts {
        pointer: MOUSE_POINTER,
        pointer_type: UiPointerType::Mouse,
        button,
        buttons: pointer.buttons,
        window_x: pointer.position[0],
        window_y: pointer.position[1],
        delta_x: delta[0],
        delta_y: delta[1],
        pressure: if pointer.any_held {
            UiUnitScalar::ONE
        } else {
            UiUnitScalar::ZERO
        },
    }
}

/// Publish the blur/focus pair one focus move produces. Each side names the
/// other, so a consumer sees where focus went without correlating two frames.
fn push_focus_change(
    mut stream: Option<&mut UiActionStream>,
    canvas: acacia_core::Entity,
    window: acacia_window::WindowId,
    modifiers: UiActionModifiers,
    previous: Option<u32>,
    next: Option<u32>,
) {
    let related = |stream: &mut Option<&mut UiActionStream>, node: Option<u32>| match (
        stream.as_deref_mut(),
        node,
    ) {
        (Some(stream), Some(node)) => UiOptionElementId::some(stream.identify(canvas, node)),
        _ => UiOptionElementId::none(),
    };
    if let Some(previous) = previous {
        let related = related(&mut stream, next);
        push_ui_action(
            stream.as_deref_mut(),
            canvas,
            previous,
            window,
            UiActionKind::Blur,
            modifiers,
            UiActionPayloadData::Focus(related),
        );
    }
    if let Some(next) = next {
        let related = related(&mut stream, previous);
        push_ui_action(
            stream.as_deref_mut(),
            canvas,
            next,
            window,
            UiActionKind::Focus,
            modifiers,
            UiActionPayloadData::Focus(related),
        );
    }
}

/// Publish a control's new numeric value.
fn push_number_changed(
    stream: Option<&mut UiActionStream>,
    canvas: acacia_core::Entity,
    node: u32,
    window: acacia_window::WindowId,
    modifiers: UiActionModifiers,
    value: f32,
) {
    push_ui_action(
        stream,
        canvas,
        node,
        window,
        UiActionKind::ValueChanged,
        modifiers,
        UiActionPayloadData::Value(UiValue::new(UiValueData::Number(f64::from(value)))),
    );
}

/// Publish a control's new text. The text is copied into the producing frame's
/// arena; a frame whose arena is full publishes no action rather than one
/// naming bytes it does not hold.
fn push_text_changed(
    stream: &mut UiActionStream,
    canvas: acacia_core::Entity,
    node: u32,
    window: acacia_window::WindowId,
    modifiers: UiActionModifiers,
    text: &str,
) {
    let Some(text) = stream.push_text(text) else {
        return;
    };
    push_ui_action(
        Some(stream),
        canvas,
        node,
        window,
        UiActionKind::TextChanged,
        modifiers,
        UiActionPayloadData::Text(text),
    );
}
