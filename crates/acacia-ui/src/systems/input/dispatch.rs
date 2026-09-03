use acacia_ui_api::{UiActionPayloadData, UiPointerButton, UiPointerId, UiPointerType};

use super::frame::{
    read_keyboard_frame, read_pointer_frames, window_holds_keyboard_focus, KeyboardFrame,
    RoutedFrame,
};
use super::publish::{
    invoke, pointer_facts, push_focus_change, push_number_changed, push_text_changed,
};
use super::reduce;
use super::scrolling::Scrolling;
use super::*;
use super::{capture, drag, focus, frame, gesture, navigate, shortcut, window};

/// Route this frame's input into the canvases it belongs to.
///
/// Every window is routed on its own facts: its own pointers, at its own
/// display scale, through the canvases mounted on it. Nothing a window reports
/// is ever offered to a canvas on another window, so the reach of a pointer is
/// bounded by the window it arrived on rather than by a check each canvas
/// remembers to make.
pub fn ui_input_system(world: &mut World) {
    // A host assembled without the UI plugin -- a test world, an adapter that
    // mounts a store by hand -- still routes pointers, and a pointer routed is
    // a pointer that can be captured, so the book it is captured in is the
    // router's to open.
    if world.get_resource::<UiPointerCapture>().is_none() {
        world.insert_resource(UiPointerCapture::new());
    }
    let Some(keyboard) = read_keyboard_frame(world) else {
        return;
    };
    // A modal scope that has appeared takes focus, and one that has gone away
    // gives it back. That happens whether or not a window reported anything, so
    // it is settled before the frame's input is routed rather than inside it.
    focus::settle(world, keyboard.modifiers);
    let frame_context = ui_frame_context(world);

    let order = frame::routing_order(world);
    let mut answers: Vec<WindowAnswer> = Vec::new();
    for (window, canvases) in &order {
        if let Some(answer) = route_window(world, &frame_context, &keyboard, *window, canvases) {
            answers.push(answer);
        }
    }

    drop(frame_context);

    // Focus belongs to the window rather than to a canvas, and a canvas takes
    // it from a press or from a scope that appeared -- neither of which asked
    // the window's other canvases to let go. Settling it here rather than
    // inside the routing pass reaches a window that reported nothing at all.
    let took: Vec<(WindowId, acacia_core::Entity)> = answers
        .iter()
        .filter_map(|answer| Some((answer.window, answer.focus_took?)))
        .collect();
    focus::settle_owners(world, &order, &took, keyboard.modifiers);

    let still_held: Vec<(WindowId, &[UiPointerId])> = answers
        .iter()
        .map(|answer| (answer.window, answer.held.as_slice()))
        .collect();
    capture::release_spent(world, &still_held);

    for answer in answers {
        text_edit::sync_window_text_input(
            world,
            answer.window,
            answer.any_focused_input,
            answer.candidate_area,
        );
        window::sync_window_cursor(world, answer.window, answer.cursor);
    }
}

/// What one window's routing pass leaves for that window to be told.
struct WindowAnswer {
    /// The window this answers for.
    window: WindowId,
    /// The pointers the window still reports holding a button, which are the
    /// only ones whose captures outlive this frame.
    held: Vec<UiPointerId>,
    /// Whether any canvas on it ends the frame with a focused text input.
    /// Drives the window's text-input (IME) enable state.
    any_focused_input: bool,
    /// Where that field paints its caret, which is where the platform stands
    /// the candidate window an input method composes in.
    candidate_area: Option<acacia_window::WindowCandidateArea>,
    /// The shape the window's pointer takes, from the element the pointer is
    /// bound to on the topmost canvas that had it.
    cursor: acacia_window::WindowCursorIcon,
    /// The canvas a press on it moved focus onto, which is the one that keeps
    /// the window's focus when the frame is settled.
    focus_took: Option<acacia_core::Entity>,
}

/// Route one frame of `window`'s own input through the canvases mounted on it,
/// reporting what the window is left to be told. `None` where the window
/// reported no input this frame, or where the world holds no document store.
fn route_window(
    world: &World,
    frame_context: &UiFrameContext,
    keyboard: &KeyboardFrame,
    window: WindowId,
    canvases: &[acacia_core::Entity],
) -> Option<WindowAnswer> {
    let scale = frame_context.window_scale(window);
    let pointers = read_pointer_frames(world, window, scale)?;
    let pointer = pointers.primary();
    // Keys are one application-wide fact, so the UI they are meant for is the
    // one on the window holding focus. A field left focused on any other window
    // is not being typed into.
    let takes_keys = window_holds_keyboard_focus(world, window);

    // A world-space canvas is placed in the scene, so every pointer's canvas
    // position is a raycast through the placement. The cast reads the world,
    // which the document store is borrowed out of below, so it happens here.
    let world_space_pointer_positions =
        world_space_pointer_positions(world, frame_context, &pointers, canvases);

    let mut answer = WindowAnswer {
        window,
        held: pointers
            .all()
            .iter()
            .filter(|frame| frame.any_held)
            .map(|frame| frame.pointer)
            .collect(),
        any_focused_input: false,
        candidate_area: None,
        cursor: acacia_window::WindowCursorIcon::default(),
        focus_took: None,
    };
    // Whether a canvas nearer the front has already stated the window's cursor.
    let mut cursor_stated = false;
    // The canvas that took the window's focus this frame, if one did.
    let mut focus_holder: Option<acacia_core::Entity> = None;

    {
        let resources = world.resources();
        let mut stream = resources.borrow_mut::<UiActionStream>();
        // Both halves of the clipboard exchange, or neither: a field must never
        // let go of text it could not hand over.
        let mut input_frames = resources.borrow_mut::<acacia_window::WindowInputFrames>();
        let mut window_commands = resources.borrow_mut::<acacia_window::WindowCommands>();
        let mut store = resources.borrow_mut::<UiDocumentStore>()?;
        let mut captures = resources.borrow_mut::<UiPointerCapture>()?;

        // Focus navigation is the window's, not a canvas's, so exactly one
        // canvas answers for it however many are mounted.
        let navigating = keyboard
            .navigation
            .filter(|_| takes_keys)
            .zip(navigate::answering_canvas(&store, canvases));
        // A chord means one command however many canvases the window holds, so
        // exactly one of them answers for it, the same way.
        let commanding = takes_keys
            .then(|| shortcut::answering_canvas(&store, canvases, keyboard))
            .flatten();

        for &entity in canvases {
            let Some(state) = store.get_mut(entity) else {
                continue;
            };
            let modifiers = keyboard.modifiers;
            focus::drop_disabled(state, stream.as_deref_mut(), entity, window, modifiers);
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
            // What every pointer on this canvas is over. Depth-first order
            // means the deepest node under a pointer is the one it is over.
            // A pointer another canvas has captured is over nothing here: it
            // belongs to the element holding it until it lifts, and a canvas
            // it merely travels across may not take it away.
            // A pointer a scrollbar has taken is over nothing here either: a
            // bar is drawn over the box's content and is no part of the
            // document, so its pointer presses nothing, focuses nothing,
            // clicks nothing and drags nothing.
            let mut scrolling = Scrolling::read(state, &canvas_positions);
            let targets: Vec<Option<u32>> = canvas_positions
                .iter()
                .zip(pointers.all())
                .enumerate()
                .map(|(index, (position, frame))| {
                    if captures.is_bound_elsewhere(window, frame.pointer, entity) {
                        return None;
                    }
                    if scrolling.takes(state, index, frame.pointer) {
                        return None;
                    }
                    position.and_then(|position| hit_test_canvas_at(state, position))
                })
                .collect();

            // What every pointer on this canvas is over, in the shape the
            // readings of pointer travel -- drag routing and gesture
            // recognition -- both consume.
            let routed = RoutedFrame {
                canvas: entity,
                window,
                modifiers,
                pointers: pointers.all(),
                targets: &targets,
            };
            let canvas_position = canvas_positions
                .get(pointers.primary_index())
                .copied()
                .flatten();
            let hovered_node = targets.get(pointers.primary_index()).copied().flatten();
            let disabled_target = hovered_node
                .map(|target| is_within_disabled_control(state.view(), target))
                .unwrap_or(false);

            // What the primary pointer does to a bar. A wheel, a pan, a
            // scrollbar and a stepping key all move a box through the one
            // seam, so all four are collected in `scrolling` and published
            // once, below, in the same terms.
            scrolling.bar(state, &pointer, pointers.primary_index(), canvas_position);

            // A press binds the pointer to the element it landed on, and from
            // here until it lifts the pointer is that element's wherever it
            // travels. Every pointer binds, not only the one the
            // single-pointer route follows, so a second contact holds its own
            // element rather than borrowing the first one's.
            for (frame, target) in pointers.all().iter().zip(&targets) {
                let (Some(_), Some(target)) = (frame.down, *target) else {
                    continue;
                };
                if !is_within_disabled_control(state.view(), target) {
                    captures.take(window, frame.pointer, entity, target);
                }
            }
            // The element the primary pointer is bound to on this canvas.
            let pressed_node = captures.node_on(window, pointer.pointer, entity);
            // Where that pointer's movement is addressed: the element holding
            // it while a button is down, wherever the pointer has travelled
            // to, and the element it is over once it has let go.
            let bound_node = pressed_node.filter(|_| pointer.any_held).or(hovered_node);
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

            // Motion the pointer reports, addressed to the element it is
            // bound to: the hover pair above reports crossing a boundary, this
            // reports movement a held element is entitled to hear about even
            // once the pointer has left it.
            if let Some(current) = bound_node {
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

            // Native control focus: a pointer press focuses the nearest element
            // able to hold focus, and a press anywhere else blurs. Focus is
            // mirrored onto `PseudoState::FOCUS` in the pseudo pass below so
            // `:focus` keeps resolving, and the window it is on takes it from
            // its other canvases once the frame is routed.
            if pointer.down.is_some() && !disabled_target {
                let target =
                    hovered_node.and_then(|hovered| reduce::focus_target(state.view(), hovered));
                // A modal scope keeps focus, so a press that lands outside one
                // moves focus nowhere -- not even to nothing.
                if focus::may_take(state.view(), target) {
                    if let Some(previous) =
                        reduce::seat_focus(state, target, focus::UiFocusModality::Pointer)
                    {
                        // Only a canvas that took focus keeps it: one that
                        // pressed on nothing gave focus up rather than won it.
                        if target.is_some() {
                            focus_holder = Some(entity);
                        }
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
            }

            // Native slider drag: while the pointer is held after pressing on (or
            // within) a slider, track the pointer across the rail. Because a press
            // frame is also a held frame, this covers click-on-track too.
            if pointer.any_held {
                if let Some(pressed) = pressed_node {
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
            // field already had, and the authored `user-select` where the press
            // landed says what the pointer may do to the selection at all.
            if pointer.any_held {
                if let (Some(pressed), Some(position)) = (pressed_node, canvas_position) {
                    if !is_within_disabled_control(state.view(), pressed) {
                        if let Some(input) = nearest_interactive_control(state.view(), pressed)
                            .filter(|&idx| {
                                control_kind(state.view(), idx) == Some(ControlKind::TextInput)
                            })
                        {
                            // Held shift, the same modifier that turns keyboard
                            // navigation into selection.
                            let extend = pointer.down.is_none() || keyboard.edit_keys.extend;
                            let select = state.style(pressed).user_select;
                            text_edit::place_caret(state, input, position, extend, select);
                        }
                    }
                }
            }

            // What a pointer that pressed on a drag source is carrying. It
            // reads the same travel a click or a gesture would, and decides
            // first, so a completed drag is not also a click.
            let dragged = drag::recognize(state, stream.as_deref_mut(), &routed);

            if let Some(button) = pointer.up {
                if let Some(target) = pressed_node {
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
                            && dragged != Some(pointer.pointer)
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
            }

            // What the direct pointers on this canvas are doing: a tap, a pan,
            // or a pinch. The single-pointer route above reports where each
            // pointer is; this decides what its travel means.
            let panned = gesture::recognize(state, stream.as_deref_mut(), &routed);

            // Native text editing: apply committed text exactly once, keep IME
            // preedit outside the DOM value, and edit by grapheme boundaries.
            // Only the window the keys are going to edits: a field left focused
            // on another window keeps what it holds, caret and all.
            if let Some(focused) = state.focused_node.filter(|_| takes_keys) {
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
            // the same value-attribute write path as a pointer drag. The keys are
            // the focused window's, so a slider on any other window does not move.
            if let (Some(op), Some(focused)) = (
                keyboard.slider_step.filter(|_| takes_keys),
                state.focused_node,
            ) {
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

            // Native scrolling by key: the stepping keys a slider did not take
            // reach the box the focused element sits in.
            scrolling.keys(state, keyboard.slider_step.filter(|_| takes_keys));

            // Keyboard focus navigation. A canvas that navigated has taken the
            // window's focus exactly as a press would.
            if let Some((step, _)) = navigating.filter(|&(_, canvas)| canvas == entity) {
                if navigate::apply(
                    state,
                    stream.as_deref_mut(),
                    entity,
                    window,
                    modifiers,
                    step,
                ) {
                    focus_holder = Some(entity);
                }
            }

            // An authored chord stands for the same command a press on the
            // element stands for, so it is invoked rather than published apart.
            if let Some((_, target)) = commanding.filter(|&(canvas, _)| canvas == entity) {
                invoke(
                    state,
                    stream.as_deref_mut(),
                    entity,
                    window,
                    modifiers,
                    target,
                );
            }

            reduce::refresh_pseudo_states(
                state,
                hovered_node,
                pressed_node.filter(|_| pointer.any_held),
            );

            // The wheel and the pan, last, and then the frame's whole answer
            // about what moved.
            scrolling.travel(state, hovered_node, pointer.scroll, panned);
            scrolling.publish(state, stream.as_deref_mut(), entity, window, modifiers);

            // Only a focused text input drives the window IME; a focused slider
            // takes keyboard steps without opening text input. The topmost such
            // field also names where the platform composes: one window has one
            // candidate window, and it belongs to the field being typed into.
            if let Some(focused) = state.focused_node {
                if control_kind(state.view(), focused) == Some(ControlKind::TextInput) {
                    answer.any_focused_input = true;
                    answer.candidate_area = answer.candidate_area.or_else(|| {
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

            // The element the pointer is bound to states the window's cursor:
            // the one it pressed while a button is held, so a shape survives a
            // drag off its own element, and the one it is over otherwise.
            // Canvases are visited topmost first and the first one holding the
            // pointer answers, the way a deeper hit answers over a shallower.
            if !cursor_stated {
                if let Some(bound) = bound_node {
                    answer.cursor = window::cursor_icon(state, bound);
                    cursor_stated = true;
                }
            }
        }
    }

    answer.focus_took = focus_holder;
    Some(answer)
}
