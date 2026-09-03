use acacia_ui_api::{
    UiActionCommand, UiActionModifiers, UiActionPayloadData, UiActionScroll, UiOptionElementId,
    UiOptionValue, UiPointerButton, UiPointerFacts, UiPointerType, UiValue, UiValueData,
};

use super::frame::{read_keyboard_frame, read_pointer_frames, PointerFrame};
use super::gesture::{self, GestureFrame};
use super::reduce;
use super::*;

pub fn ui_input_system(world: &mut World) {
    let frame_context = ui_frame_context(world);
    let scale = frame_context
        .window_scales
        .get(&PRIMARY_WINDOW_ID)
        .copied()
        .unwrap_or(1.0);
    let pointers = read_pointer_frames(world, PRIMARY_WINDOW_ID, scale);
    let keyboard = read_keyboard_frame(world);
    let (Some(pointers), Some(keyboard)) = (pointers, keyboard) else {
        return;
    };
    let pointer = pointers.primary();

    // A world-space canvas is placed in the scene, so every pointer's canvas
    // position is a raycast through the placement. The cast reads the world,
    // which the document store is borrowed out of below, so it happens here.
    let world_space_pointer_positions = {
        let mut positions: HashMap<acacia_core::Entity, Vec<Option<[f32; 2]>>> = HashMap::new();
        if let Some(store) = world.get_resource::<UiDocumentStore>() {
            for (&entity, state) in store.iter() {
                if state.render_mode == crate::canvas::RenderMode::WorldSpace {
                    positions.insert(
                        entity,
                        pointers
                            .all()
                            .iter()
                            .map(|pointer| {
                                world_space_canvas_position(
                                    world,
                                    state,
                                    pointer.position,
                                    &frame_context.window_sizes,
                                )
                            })
                            .collect(),
                    );
                }
            }
        }
        positions
    };

    // Whether any primary-window canvas ends the frame with a focused text
    // input. Drives the window's text-input (IME) enable state after the loop.
    let mut any_focused_input = false;
    // Where that field paints its caret, which is where the platform stands the
    // candidate window an input method composes in.
    let mut candidate_area: Option<acacia_window::WindowCandidateArea> = None;

    {
        let resources = world.resources();
        let mut stream = resources.borrow_mut::<UiActionStream>();
        // Both halves of the clipboard exchange, or neither: a field must never
        // let go of text it could not hand over.
        let mut input_frames = resources.borrow_mut::<acacia_window::WindowInputFrames>();
        let mut window_commands = resources.borrow_mut::<acacia_window::WindowCommands>();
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
                if is_within_disabled_control(state.view(), focused) {
                    let source = UiActionSource::new(state, focused);
                    text_edit::clear_text_composition(state);
                    seal_history(state, focused);
                    state.focused_node = None;
                    state.selection = TextSelection::default();
                    state.pending_paste = None;
                    state.mark_dirty(focused, DirtyFlags::PAINT_DIRTY);
                    push_ui_action(
                        stream.as_deref_mut(),
                        entity,
                        source,
                        window,
                        UiActionKind::Blur,
                        modifiers,
                        UiActionPayloadData::Focus(UiOptionElementId::none()),
                    );
                }
            }
            let canvas_positions: Vec<Option<[f32; 2]>> =
                if state.render_mode == crate::canvas::RenderMode::WorldSpace {
                    world_space_pointer_positions
                        .get(&entity)
                        .cloned()
                        .unwrap_or_default()
                } else {
                    let viewport =
                        screen_camera_viewport_for_state(state, &frame_context.camera_viewports);
                    pointers
                        .all()
                        .iter()
                        .map(|pointer| {
                            canvas_pointer_position(
                                state,
                                pointer.position,
                                &frame_context.window_sizes,
                                frame_context.authoring_preview.as_ref(),
                                viewport,
                            )
                        })
                        .collect()
                };
            // Hit-test: depth-first order means later (deeper) nodes overwrite earlier ones
            let targets: Vec<Option<u32>> = canvas_positions
                .iter()
                .map(|position| position.and_then(|position| hit_test_canvas_at(state, position)))
                .collect();
            let canvas_position = canvas_positions
                .get(pointers.primary_index())
                .copied()
                .flatten();
            let hovered_node = targets.get(pointers.primary_index()).copied().flatten();
            let disabled_target = hovered_node
                .map(|target| is_within_disabled_control(state.view(), target))
                .unwrap_or(false);
            if state.hovered_node != hovered_node {
                if let Some(previous) = state.hovered_node {
                    push_ui_action(
                        stream.as_deref_mut(),
                        entity,
                        UiActionSource::new(state, previous),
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
                        UiActionSource::new(state, current),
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
                        UiActionSource::new(state, current),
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
                        UiActionSource::new(state, target),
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
                let target =
                    hovered_node.and_then(|hovered| reduce::focus_target(state.view(), hovered));
                if let Some(previous) = reduce::seat_focus(state, target) {
                    push_focus_change(
                        stream.as_deref_mut(),
                        entity,
                        window,
                        modifiers,
                        previous.map(|node| UiActionSource::new(state, node)),
                        target.map(|node| UiActionSource::new(state, node)),
                    );
                }
            }

            // Native slider drag: while the pointer is held after pressing on (or
            // within) a slider, track the pointer across the rail. Because a press
            // frame is also a held frame, this covers click-on-track too.
            if pointer.any_held {
                if let Some(pressed) = state.pressed_node {
                    if !is_within_disabled_control(state.view(), pressed) {
                        if let Some(slider) = nearest_interactive_control(state.view(), pressed)
                            .filter(|&idx| {
                                control_kind(state.view(), idx) == Some(ControlKind::Slider)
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
                                        UiActionSource::new(state, slider),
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

            // Native text caret placement: the press that lands on a field seats
            // its caret at the cluster edge it hit, and holding the button after
            // that drags a selection out from there. Both read the geometry the
            // caret paints from, so the caret lands where the click looked. A
            // shifted press extends instead of collapsing, from the caret the
            // field already had.
            if pointer.any_held {
                if let (Some(pressed), Some(position)) = (state.pressed_node, canvas_position) {
                    if !is_within_disabled_control(state.view(), pressed) {
                        if let Some(input) = nearest_interactive_control(state.view(), pressed)
                            .filter(|&idx| {
                                control_kind(state.view(), idx) == Some(ControlKind::TextInput)
                            })
                        {
                            // Held shift, the same modifier that turns keyboard
                            // navigation into selection.
                            let extend = pointer.down.is_none() || keyboard.edit_keys.extend;
                            text_edit::place_caret(state, input, position, extend);
                        }
                    }
                }
            }

            if let Some(button) = pointer.up {
                if let Some(target) = state.pressed_node {
                    if !is_within_disabled_control(state.view(), target) {
                        push_ui_action(
                            stream.as_deref_mut(),
                            entity,
                            UiActionSource::new(state, target),
                            window,
                            UiActionKind::PointerUp,
                            modifiers,
                            UiActionPayloadData::Pointer(pointer_facts(
                                &pointer,
                                button,
                                [0.0, 0.0],
                            )),
                        );
                        // A click is what an indirect pointer completes. A
                        // direct one completes a tap instead, which gesture
                        // recognition publishes once it knows the contact was
                        // not the start of a pan or a pinch.
                        if hovered_node == Some(target)
                            && pointer.pointer_type == UiPointerType::Mouse
                        {
                            push_ui_action(
                                stream.as_deref_mut(),
                                entity,
                                UiActionSource::new(state, target),
                                window,
                                UiActionKind::Click,
                                modifiers,
                                UiActionPayloadData::Pointer(pointer_facts(
                                    &pointer,
                                    button,
                                    [0.0, 0.0],
                                )),
                            );
                            invoke(
                                state,
                                stream.as_deref_mut(),
                                entity,
                                window,
                                modifiers,
                                target,
                            );
                        }
                    }
                }
                state.pressed_node = None;
            }

            // What the direct pointers on this canvas are doing: a tap, a pan,
            // or a pinch. The single-pointer route above reports where each
            // pointer is; this decides what its travel means.
            gesture::recognize(
                state,
                stream.as_deref_mut(),
                &GestureFrame {
                    canvas: entity,
                    window,
                    modifiers,
                    pointers: pointers.all(),
                    targets: &targets,
                },
            );

            // Native text editing: apply committed text exactly once, keep IME
            // preedit outside the DOM value, and edit by grapheme boundaries.
            if let Some(focused) = state.focused_node {
                let is_editable = control_kind(state.view(), focused)
                    == Some(ControlKind::TextInput)
                    && !state.is_disabled(focused);
                if is_editable {
                    let policy = controls::text_field_policy(state.view(), focused);
                    let changed = text_edit::apply_text_input_frame(
                        state,
                        focused,
                        &keyboard.text_events,
                        &keyboard.composition,
                        keyboard.edit_keys,
                        policy,
                    );
                    let source = UiActionSource::new(state, focused);
                    if let (Some(text), Some(stream)) = (changed, stream.as_deref_mut()) {
                        push_text_changed(stream, entity, source, window, modifiers, &text);
                    }
                    // Copy, cut and paste. The answer to a paste arrives on some
                    // later frame, so this also delivers the one this field has
                    // been waiting for.
                    let pasted = apply_clipboard_frame(
                        state,
                        focused,
                        window,
                        keyboard.clipboard,
                        input_frames.as_deref_mut(),
                        window_commands.as_deref_mut(),
                    );
                    let source = UiActionSource::new(state, focused);
                    if let (Some(text), Some(stream)) = (pasted, stream.as_deref_mut()) {
                        push_text_changed(stream, entity, source, window, modifiers, &text);
                    }
                    // Undo and redo: one transaction per press, taken from the
                    // control's own bounded history.
                    let stepped = apply_history_frame(state, focused, keyboard.history);
                    let source = UiActionSource::new(state, focused);
                    if let (Some(text), Some(stream)) = (stepped, stream.as_deref_mut()) {
                        push_text_changed(stream, entity, source, window, modifiers, &text);
                    }
                }
            }

            // Native slider stepping: arrow/page/home/end keys nudge a focused
            // slider through the shared step math and stream the clamped result via
            // the same value-attribute write path as a pointer drag.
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

            for i in 0..state.node_count() {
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

                if state.nodes[i].pseudo_state != new_state {
                    state.nodes[i].pseudo_state = new_state;
                    state.mark_dirty(idx, DirtyFlags::STYLE_DIRTY);
                }
            }

            // Scroll handling: find the scrollable ancestor of the hovered node
            // and apply the mouse wheel delta.
            if let Some(hovered) = hovered_node {
                if pointer.scroll[0] != 0.0 || pointer.scroll[1] != 0.0 {
                    if let Some(target_idx) =
                        find_scrollable_ancestor(state, hovered, pointer.scroll)
                    {
                        apply_scroll(state, target_idx, pointer.scroll);
                        push_ui_action(
                            stream.as_deref_mut(),
                            entity,
                            UiActionSource::new(state, target_idx),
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
            // takes keyboard steps without opening text input. The first such
            // field also names where the platform composes: one window has one
            // candidate window, and it belongs to the field being typed into.
            if let Some(focused) = state.focused_node {
                if control_kind(state.view(), focused) == Some(ControlKind::TextInput) {
                    any_focused_input = true;
                    candidate_area = candidate_area.or_else(|| {
                        text_edit::candidate_area(
                            state,
                            focused,
                            scale,
                            &frame_context.window_sizes,
                            frame_context.authoring_preview.as_ref(),
                            screen_camera_viewport_for_state(
                                state,
                                &frame_context.camera_viewports,
                            ),
                        )
                    });
                }
            }
        }
    }

    drop(frame_context);

    text_edit::sync_window_text_input(world, any_focused_input, candidate_area);
}

/// The pointer facts one action reports: the identity, kind and pressure the
/// window reported for this pointer, in logical window units.
pub(super) fn pointer_facts(
    pointer: &PointerFrame,
    button: UiPointerButton,
    delta: [f32; 2],
) -> UiPointerFacts {
    UiPointerFacts {
        pointer: pointer.pointer,
        pointer_type: pointer.pointer_type,
        button,
        buttons: pointer.buttons,
        window_x: pointer.position[0],
        window_y: pointer.position[1],
        delta_x: delta[0],
        delta_y: delta[1],
        pressure: pointer.pressure,
    }
}

/// Do what invoking `target` does beyond reporting the pointer that did it.
///
/// A click and a platform client's invoke request mean the same thing to a
/// document: the authored command the element stands for is published, and a
/// native toggle flips. The pointer facts are the caller's, because only a
/// pointer has any.
pub(super) fn invoke(
    state: &mut MountedUiInstance,
    mut stream: Option<&mut UiActionStream>,
    canvas: acacia_core::Entity,
    window: acacia_window::WindowId,
    modifiers: UiActionModifiers,
    target: u32,
) {
    // The authored `data-action` name is the semantic command an invocation
    // stands for. It is published as its own action, so a consumer reads the
    // command it subscribed to rather than re-deriving it from the pointer.
    if let Some(action) = crate::action_id_for_node(state.dom(), target) {
        push_ui_action(
            stream.as_deref_mut(),
            canvas,
            UiActionSource::new(state, target),
            window,
            UiActionKind::Command,
            modifiers,
            UiActionPayloadData::Command(UiActionCommand {
                action,
                argument: UiOptionValue::none(),
            }),
        );
    }
    // Native toggle: invoking a two-state control flips it.
    let Some(control) = nearest_interactive_control(state.view(), target) else {
        return;
    };
    if control_kind(state.view(), control) != Some(ControlKind::Toggle) {
        return;
    }
    let checked = controls::toggle_checked(state, control);
    push_ui_action(
        stream,
        canvas,
        UiActionSource::new(state, control),
        window,
        UiActionKind::ValueChanged,
        modifiers,
        UiActionPayloadData::Value(UiValue::boolean(checked)),
    );
}

/// Publish the blur/focus pair one focus move produces. Each side names the
/// other, so a consumer sees where focus went without correlating two frames.
pub(super) fn push_focus_change(
    mut stream: Option<&mut UiActionStream>,
    canvas: acacia_core::Entity,
    window: acacia_window::WindowId,
    modifiers: UiActionModifiers,
    previous: Option<UiActionSource>,
    next: Option<UiActionSource>,
) {
    // Each side names the other by the handle the instance already minted for
    // it, so the pair is consistent without asking anything else who that node
    // is.
    let related = |source: Option<UiActionSource>| match source {
        Some(source) => UiOptionElementId::some(source.element),
        None => UiOptionElementId::none(),
    };
    if let Some(previous) = previous {
        push_ui_action(
            stream.as_deref_mut(),
            canvas,
            previous,
            window,
            UiActionKind::Blur,
            modifiers,
            UiActionPayloadData::Focus(related(next)),
        );
    }
    if let Some(next) = next {
        push_ui_action(
            stream.as_deref_mut(),
            canvas,
            next,
            window,
            UiActionKind::Focus,
            modifiers,
            UiActionPayloadData::Focus(related(previous)),
        );
    }
}

/// Publish a control's new numeric value.
pub(super) fn push_number_changed(
    stream: Option<&mut UiActionStream>,
    canvas: acacia_core::Entity,
    source: UiActionSource,
    window: acacia_window::WindowId,
    modifiers: UiActionModifiers,
    value: f32,
) {
    push_ui_action(
        stream,
        canvas,
        source,
        window,
        UiActionKind::ValueChanged,
        modifiers,
        UiActionPayloadData::Value(UiValue::new(UiValueData::Number(f64::from(value)))),
    );
}

/// Publish a control's new text. The text is copied into the producing frame's
/// arena; a frame whose arena is full publishes no action rather than one
/// naming bytes it does not hold.
pub(super) fn push_text_changed(
    stream: &mut UiActionStream,
    canvas: acacia_core::Entity,
    source: UiActionSource,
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
        source,
        window,
        UiActionKind::TextChanged,
        modifiers,
        UiActionPayloadData::Text(text),
    );
}
