use super::*;

pub fn ui_input_system(world: &mut World) {
    let time_secs = world
        .get_resource::<acacia_app::Time>()
        .map_or(0.0, |time| time.total_secs());
    let frame_context = ui_frame_context(world);
    let scale = frame_context
        .window_scales
        .get(&PRIMARY_WINDOW_ID)
        .copied()
        .unwrap_or(1.0);
    let (
        window_mx,
        window_my,
        any_held,
        pointer_down,
        pointer_up,
        scroll_delta,
        typed_text,
        edit_keys,
        slider_step,
    ) = {
        let Some(input) = world.get_resource::<acacia_input::InputResource>() else {
            return;
        };
        let [raw_mx, raw_my] = input.raw_state.mouse.position;
        let mx = raw_mx / scale;
        let my = raw_my / scale;
        let held = !input.raw_state.mouse.held.is_empty();
        let pointer_down = input
            .raw_state
            .mouse
            .down_this_frame
            .iter()
            .next()
            .map(|id| id.0.min(u8::MAX as u32) as u8);
        let pointer_up = input
            .raw_state
            .mouse
            .up_this_frame
            .iter()
            .next()
            .map(|id| id.0.min(u8::MAX as u32) as u8);
        let scroll = input.raw_state.mouse.scroll_delta;
        // Native text-editing facts, reused from the shared keyboard routing
        // (not the C#-facing event queue): committed printable text plus the
        // edit keys that fired this frame.
        let typed_text = input.raw_state.keyboard.text_this_frame().to_owned();
        let key_down = |path: &str| {
            input
                .interner
                .lookup(path)
                .map(|id| {
                    input
                        .raw_state
                        .keyboard
                        .is_down(acacia_input::ControlId(id))
                })
                .unwrap_or(false)
        };
        let edit_keys = TextEditKeys {
            backspace: key_down("Keyboard/Backspace"),
            delete: key_down("Keyboard/Delete"),
            left: key_down("Keyboard/ArrowLeft"),
            right: key_down("Keyboard/ArrowRight"),
            home: key_down("Keyboard/Home"),
            end: key_down("Keyboard/End"),
        };
        // Slider stepping shares the arrow/home/end keys with text editing; they
        // route by focused control kind, so at most one consumer acts per frame.
        let slider_step = if key_down("Keyboard/ArrowUp") || key_down("Keyboard/ArrowRight") {
            Some(StepOp::Increment)
        } else if key_down("Keyboard/ArrowDown") || key_down("Keyboard/ArrowLeft") {
            Some(StepOp::Decrement)
        } else if key_down("Keyboard/PageUp") {
            Some(StepOp::PageIncrement)
        } else if key_down("Keyboard/PageDown") {
            Some(StepOp::PageDecrement)
        } else if key_down("Keyboard/Home") {
            Some(StepOp::Home)
        } else if key_down("Keyboard/End") {
            Some(StepOp::End)
        } else {
            None
        };
        (
            mx,
            my,
            held,
            pointer_down,
            pointer_up,
            scroll,
            typed_text,
            edit_keys,
            slider_step,
        )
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
                            [window_mx, window_my],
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
    let mut transition_empty_nodes = Vec::new();

    {
        let resources = world.resources();
        let mut event_queue = resources.borrow_mut::<UiEventQueue>();
        let Some(mut store) = resources.borrow_mut::<UiDocumentStore>() else {
            return;
        };

        for (&entity, state) in store.iter_mut() {
            if state.target_window != PRIMARY_WINDOW_ID {
                continue;
            }
            if let Some(focused) = state.focused_node {
                if is_within_disabled_control(&state.dom, focused) {
                    state.focused_node = None;
                    state.caret = 0;
                    state.dom.mark_dirty(focused, DirtyFlags::PAINT_DIRTY);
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
                    [window_mx, window_my],
                    &frame_context.window_sizes,
                    frame_context.authoring_preview.as_ref(),
                    screen_camera_viewport_for_state(state, &frame_context.camera_viewports),
                )
            };
            let event_position = canvas_position.unwrap_or([window_mx, window_my]);

            // Hit-test: depth-first order means later (deeper) nodes overwrite earlier ones
            let hovered_node =
                canvas_position.and_then(|position| hit_test_canvas_at(state, position));
            let disabled_target = hovered_node
                .map(|target| is_within_disabled_control(&state.dom, target))
                .unwrap_or(false);
            if state.hovered_node != hovered_node {
                if let Some(previous) = state.hovered_node {
                    push_ui_event(
                        event_queue.as_deref_mut(),
                        UiEventType::PointerExit,
                        entity,
                        previous,
                        event_position,
                        [0.0, 0.0],
                        0,
                    );
                }
                if let Some(current) = hovered_node {
                    push_ui_event(
                        event_queue.as_deref_mut(),
                        UiEventType::PointerEnter,
                        entity,
                        current,
                        event_position,
                        [0.0, 0.0],
                        0,
                    );
                }
                state.hovered_node = hovered_node;
            }

            if !disabled_target {
                if let (Some(button), Some(target)) = (pointer_down, hovered_node) {
                    state.pressed_node = Some(target);
                    push_ui_event(
                        event_queue.as_deref_mut(),
                        UiEventType::PointerDown,
                        entity,
                        target,
                        event_position,
                        [0.0, 0.0],
                        button,
                    );
                }
            }

            // Native control focus: a pointer press focuses a text input or slider,
            // and a press anywhere else (another control, or empty space) blurs.
            // Focus is canvas-level runtime state, mirrored onto `PseudoState::FOCUS`
            // in the pseudo pass below so `:focus` keeps resolving.
            if pointer_down.is_some() && !disabled_target {
                let focus_target = hovered_node
                    .and_then(|hovered| nearest_interactive_control(&state.dom, hovered))
                    .filter(|&idx| {
                        matches!(
                            control_kind(&state.dom.nodes[idx as usize]),
                            Some(ControlKind::TextInput | ControlKind::Slider)
                        )
                    });
                if state.focused_node != focus_target {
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
                                .map(|text| text.chars().count())
                                .unwrap_or(0)
                        } else {
                            0
                        };
                        state.dom.mark_dirty(next, DirtyFlags::PAINT_DIRTY);
                    }
                    state.focused_node = focus_target;
                }
            }

            // Native slider drag: while the pointer is held after pressing on (or
            // within) a slider, track the pointer across the rail. Because a press
            // frame is also a held frame, this covers click-on-track too.
            if any_held {
                if let Some(pressed) = state.pressed_node {
                    if !is_within_disabled_control(&state.dom, pressed) {
                        if let Some(slider) = nearest_interactive_control(&state.dom, pressed)
                            .filter(|&idx| {
                                control_kind(&state.dom.nodes[idx as usize])
                                    == Some(ControlKind::Slider)
                            })
                        {
                            if let Some(position) = canvas_position {
                                controls::set_slider_value_from_pointer(state, slider, position[0]);
                            }
                        }
                    }
                }
            }

            if let Some(button) = pointer_up {
                if let Some(target) = state.pressed_node {
                    if !is_within_disabled_control(&state.dom, target) {
                        push_ui_event(
                            event_queue.as_deref_mut(),
                            UiEventType::PointerUp,
                            entity,
                            target,
                            event_position,
                            [0.0, 0.0],
                            button,
                        );
                        if hovered_node == Some(target) {
                            push_ui_event(
                                event_queue.as_deref_mut(),
                                UiEventType::Click,
                                entity,
                                target,
                                event_position,
                                [0.0, 0.0],
                                button,
                            );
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
                                }
                            }
                        }
                    }
                }
                state.pressed_node = None;
            }

            // Native text editing: apply this frame's typed characters and edit
            // keys to the focused input's runtime text/caret. Text changes trigger a
            // reshape (LAYOUT_DIRTY); a bare caret move only repaints (PAINT_DIRTY).
            if let Some(focused) = state.focused_node {
                let is_editable = control_kind(&state.dom.nodes[focused as usize])
                    == Some(ControlKind::TextInput)
                    && !state.dom.nodes[focused as usize].is_disabled();
                if is_editable && (!typed_text.is_empty() || edit_keys.any()) {
                    let text = state.dom.direct_text_content(focused).unwrap_or_default();
                    let (new_text, new_caret) = acacia_ui_controls::apply_text_edit(
                        &text,
                        state.caret,
                        &typed_text,
                        edit_keys,
                    );
                    if new_text != text {
                        let text_node = state.dom.set_text_content(focused, new_text);
                        state.caret = new_caret;
                        state.dom.mark_dirty(
                            text_node,
                            DirtyFlags::LAYOUT_DIRTY | DirtyFlags::PAINT_DIRTY,
                        );
                        state.dom.nodes[focused as usize]
                            .dirty
                            .insert(DirtyFlags::PAINT_DIRTY);
                    } else if new_caret != state.caret {
                        state.caret = new_caret;
                        state.dom.mark_dirty(focused, DirtyFlags::PAINT_DIRTY);
                    }
                }
            }

            // Native slider stepping: arrow/page/home/end keys nudge a focused
            // slider through the shared step math and stream the clamped result via
            // the same value-attribute write path as a pointer drag.
            if let (Some(op), Some(focused)) = (slider_step, state.focused_node) {
                let is_slider = control_kind(&state.dom.nodes[focused as usize])
                    == Some(ControlKind::Slider)
                    && !state.dom.nodes[focused as usize].is_disabled();
                if is_slider {
                    controls::step_slider_value(state, focused, op);
                }
            }

            for i in 0..state.dom.nodes.len() {
                let idx = i as u32;
                let mut new_state = acacia_ui_style::PseudoState::empty();

                if hovered_node == Some(idx) {
                    new_state |= acacia_ui_style::PseudoState::HOVER;
                }
                if any_held && state.pressed_node == Some(idx) {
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
                if scroll_delta[0] != 0.0 || scroll_delta[1] != 0.0 {
                    if let Some(target_idx) = find_scrollable_ancestor(state, hovered) {
                        apply_scroll(state, target_idx, scroll_delta);
                        push_ui_event(
                            event_queue.as_deref_mut(),
                            UiEventType::Scroll,
                            entity,
                            target_idx,
                            event_position,
                            scroll_delta,
                            0,
                        );
                    }
                }
            }

            // Input changes pseudo-classes and native control attributes after the
            // regular LateUpdate style pass. Resolve just the dirty nodes now so
            // `:checked`, `:active`, and `:focus` paint with their new style in the
            // same frame instead of visibly lagging one frame behind interaction.
            crate::systems::style::resolve_styles_for_canvas(state, time_secs);
            // The regular transition tick already ran earlier in LateUpdate. Apply
            // transitions detected by the post-input resolve at this same timestamp
            // so the frame paints their start value and advances smoothly next frame.
            crate::systems::style::tick_transitions_for_canvas(
                state,
                time_secs,
                &mut transition_empty_nodes,
            );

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

/// Walk from `start` up through ancestors to find the nearest node with
/// `overflow: scroll`.
fn find_scrollable_ancestor(state: &UICanvasState, start: u32) -> Option<u32> {
    let mut current = Some(start);
    while let Some(idx) = current {
        if state.dom.nodes[idx as usize].computed_style.overflow == Overflow::Scroll {
            return Some(idx);
        }
        current = state.dom.nodes[idx as usize].parent;
    }
    None
}

/// Apply scroll delta to a scrollable node, clamping within content bounds.
fn apply_scroll(state: &mut UICanvasState, node_idx: u32, delta: [f32; 2]) {
    let node = &state.dom.nodes[node_idx as usize];
    let Some(layout) = state.inline_layout.node_box(node_idx).or_else(|| {
        node.taffy_node
            .map(|taffy_id| state.layout_tree.layout(taffy_id))
    }) else {
        return;
    };
    let container_w = layout.width;
    let container_h = layout.height;

    // Sum up children content size to determine scroll bounds
    let mut content_w: f32 = 0.0;
    let mut content_h: f32 = 0.0;
    for &child_idx in &node.children {
        let child = &state.dom.nodes[child_idx as usize];
        if let Some(child_layout) = state.inline_layout.node_box(child_idx).or_else(|| {
            child
                .taffy_node
                .map(|taffy_id| state.layout_tree.layout(taffy_id))
        }) {
            let right = child_layout.x + child_layout.width;
            let bottom = child_layout.y + child_layout.height;
            content_w = content_w.max(right);
            content_h = content_h.max(bottom);
        }
    }

    let max_scroll_x = (content_w - container_w).max(0.0);
    let max_scroll_y = (content_h - container_h).max(0.0);

    let scroll_speed = 20.0;
    let old_offset = state.dom.nodes[node_idx as usize].scroll_offset;
    let new_offset = [
        (old_offset[0] + delta[0] * scroll_speed).clamp(0.0, max_scroll_x),
        (old_offset[1] + delta[1] * scroll_speed).clamp(0.0, max_scroll_y),
    ];
    if new_offset == old_offset {
        return;
    }
    state.dom.nodes[node_idx as usize].scroll_offset = new_offset;

    // Cached geometry is stored in canvas coordinates. Scrolling moves the
    // descendants without changing layout, so repaint exactly this subtree.
    let mut stack = vec![node_idx];
    while let Some(idx) = stack.pop() {
        let node = &mut state.dom.nodes[idx as usize];
        node.dirty.insert(DirtyFlags::PAINT_DIRTY);
        stack.extend_from_slice(&node.children);
    }
}
