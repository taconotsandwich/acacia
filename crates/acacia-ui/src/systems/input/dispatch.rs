use acacia_ui_api::{UiActionPayloadData, UiPointerButton, UiPointerButtons, UiPointerType};

use super::frame::RoutedFrame;
use super::publish::{invoke, pointer_facts, push_focus_change, push_number_changed};
use super::reduce;
use super::scrolling::Scrolling;
use super::system::WindowAnswer;
use super::*;
use super::{drag, focus, gesture, navigate, popup, shortcut, window};

/// Route one ordered input step through this window's canvases. Keyboard
/// actions accompany only a step that takes the keys.
pub(super) fn route_step(
    world: &World,
    frame_context: &UiFrameContext,
    window: WindowId,
    canvases: &[acacia_core::Entity],
    now: f64,
    step: super::routing::InputStep<'_>,
) -> Option<WindowAnswer> {
    let super::routing::InputStep {
        pointers,
        keyboard,
        takes_keys,
    } = step;
    let scale = frame_context.window_scale(window);
    let pointer = pointers.primary();

    // A world-space canvas is placed in the scene, so every pointer's canvas
    // position is a raycast through the placement. The cast reads the world,
    // which the document store is borrowed out of below, so it happens here.
    let world_space_pointer_positions =
        world_space_pointer_positions(world, frame_context, pointers, canvases);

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
        hover_stale: false,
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
            .zip(navigate::answering_canvas(&store, canvases));
        // A chord means one command however many canvases the window holds, so
        // exactly one of them answers for it, the same way.
        let commanding = shortcut::answering_canvas(&store, canvases, keyboard);
        // What the window has open over it. A modal popup owns the pointer
        // while it is up, and a press away from every popup closes the ones
        // that dismiss that way -- both are the window's answer rather than a
        // canvas's, so both are read from the window's canvases at once.
        let popups = popup::stack(&store, canvases);
        let mut presses = popup::PressWitness::default();
        let mut field_escape_consumed = false;

        for &entity in canvases {
            let Some(state) = store.get_mut(entity) else {
                continue;
            };
            let modifiers = keyboard.modifiers;
            focus::drop_disabled(state, stream.as_deref_mut(), entity, window, modifiers);
            let canvas_positions = canvas_pointer_positions(
                state,
                frame_context,
                pointers,
                world_space_pointer_positions
                    .get(&entity)
                    .map(Vec::as_slice),
            );
            // What every pointer on this canvas is over. Depth-first order
            // means the deepest node under a pointer is the one it is over.
            // A pointer another canvas has captured is over nothing here: it
            // belongs to the element holding it until it lifts, and a canvas
            // it merely travels across may not take it away.
            // A pointer a scrollbar has taken is over nothing here either: a
            // bar is drawn over the box's content and is no part of the
            // document, so its pointer presses nothing, focuses nothing,
            // clicks nothing and drags nothing.
            let mut scrolling = Scrolling::read(state, &canvas_positions, &popups, entity, now);
            let hit = |state: &MountedUiInstance, scrolling: &Scrolling<'_>| -> Vec<Option<u32>> {
                canvas_positions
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
                        let target =
                            position.and_then(|position| hit_test_canvas_at(state, position));
                        popups.reached(state.view(), entity, target)
                    })
                    .collect()
            };
            let mut targets = hit(state, &scrolling);
            // The wheel moves its boxes before anything reads what the
            // pointers are over, so a pointer is over what the wheel brought
            // under it in the frame it did so.
            if scrolling.wheel(state, pointers, &targets, &canvas_positions, modifiers, now) {
                targets = hit(state, &scrolling);
            }
            let pressed = scrolling.owners(&targets);
            popups.note_press(&mut presses, state.view(), entity, pointers.all(), &pressed);
            // Hover is read before a menu takes the press that closes it, so the
            // pointer stays over what it is over.
            let hovering = targets.get(pointers.primary_index()).copied().flatten();
            popups.take_presses(state.view(), entity, pointers.all(), &mut targets);

            // What every pointer on this canvas is over, in the shape the
            // readings of pointer travel -- drag routing and gesture
            // recognition -- both consume.
            let routed = RoutedFrame {
                canvas: entity,
                window,
                modifiers,
                pointers: pointers.all(),
                positions: &canvas_positions,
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
            scrolling.hover(state, pointers.primary_index());
            Scrolling::press(state, &pointer, hovered_node);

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
                    captures.take(
                        window,
                        frame.pointer,
                        entity,
                        target,
                        state.identify(target),
                        routed
                            .position(frame.pointer)
                            .and_then(|point| super::tree::disclosure(state, target, point))
                            .is_some(),
                    );
                }
            }
            // The element the primary pointer is bound to on this canvas.
            let pressed_node = captures.node_on(window, pointer.pointer, entity);
            // Where that pointer's movement is addressed: the element holding
            // it while a button is down, wherever the pointer has travelled
            // to, and the element it is over once it has let go.
            let bound_node = pressed_node.filter(|_| pointer.any_held).or(hovered_node);
            if state.hovered_node != hovering {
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
                if let Some(current) = hovering {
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
                state.hovered_node = hovering;
            }

            // What the pointer itself raises: the tooltip of what it is
            // resting on, and the context menu of what it pressed. Both open
            // through the manager every other popup opens through, so what
            // they own and what closes them is decided in one place.
            popup::triggers(
                state,
                stream.as_deref_mut(),
                &mut presses,
                entity,
                popup::Pointing {
                    hovered: hovered_node,
                    bound: bound_node,
                    position: canvas_position,
                    down: pointer.down,
                },
                modifiers,
                now,
            );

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

            // Native control focus: a pointer press focuses what takes focus
            // from a press, and leaves focus where it was otherwise. Focus is
            // mirrored onto `PseudoState::FOCUS` in the pseudo pass below so
            // `:focus` keeps resolving, and the window it is on takes it from
            // its other canvases once the frame is routed.
            if pointer.down.is_some() && !disabled_target {
                let target =
                    hovered_node.and_then(|hovered| reduce::press_target(state.view(), hovered));
                // A modal scope keeps focus, so a press that lands outside one
                // moves focus nowhere.
                if let Some(target) =
                    target.filter(|&node| focus::may_take(state.view(), Some(node)))
                {
                    if let Some(previous) =
                        reduce::seat_focus(state, Some(target), focus::UiFocusModality::Pointer)
                    {
                        focus_holder = Some(entity);
                        push_focus_change(
                            stream.as_deref_mut(),
                            entity,
                            window,
                            modifiers,
                            previous.map(|node| UiActionSource::new(state, node)),
                            Some(UiActionSource::new(state, target)),
                        );
                    }
                }
            }

            if pointer.down == Some(UiPointerButton::Primary) {
                if let (Some(target), Some(position)) = (hovered_node, canvas_position) {
                    super::field_input::pointer_clear(
                        state,
                        target,
                        position,
                        stream.as_deref_mut(),
                        entity,
                        window,
                        modifiers,
                    );
                }
            }
            for ((frame, target), position) in
                pointers.all().iter().zip(&targets).zip(&canvas_positions)
            {
                if let Some((owner, value)) =
                    super::split::pointer(state, frame, *target, *position)
                {
                    push_number_changed(
                        stream.as_deref_mut(),
                        entity,
                        UiActionSource::new(state, owner),
                        window,
                        modifiers,
                        value,
                    );
                }
            }

            // Native slider drag: after a press on (or within) a slider, the press and each
            // move while the primary button is held track the pointer across the rail, as
            // Slint's slider follows `moved`; a pointer at rest leaves a written value alone.
            let press = pointer.down == Some(UiPointerButton::Primary);
            let moved = pointer.delta != [0.0, 0.0];
            if (press || moved) && pointer.buttons.contains(UiPointerButtons::PRIMARY) {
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
                        // An indirect pointer completes a click by letting go
                        // inside the control it pressed, whatever is over it
                        // there now; a direct one completes a tap, published by
                        // gesture recognition once the contact is no pan or pinch.
                        if canvas_position.is_some_and(|point| release_lands(state, target, point))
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
                            if button == UiPointerButton::Primary {
                                super::publish::invoke_pointer(
                                    state,
                                    stream.as_deref_mut(),
                                    entity,
                                    window,
                                    modifiers,
                                    target,
                                    canvas_position,
                                    captures.disclosure_on(window, pointer.pointer, entity),
                                );
                            }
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
            if takes_keys {
                if let Some(focused) = state.focused_node {
                    let is_editable = control_kind(state.view(), focused)
                        == Some(ControlKind::TextInput)
                        && !state.is_disabled(focused);
                    if is_editable {
                        field_escape_consumed |= super::field_input::keyboard(
                            state,
                            focused,
                            keyboard,
                            stream.as_deref_mut(),
                            entity,
                            window,
                            input_frames.as_deref_mut(),
                            window_commands.as_deref_mut(),
                        );
                    }
                }

                super::panels::keyboard(state, stream.as_deref_mut(), entity, keyboard);
                if let Some((owner, value)) = super::split::keyboard(state, keyboard) {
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
                    let is_slider = control_kind(state.view(), focused)
                        == Some(ControlKind::Slider)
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

                super::select::keyboard(state, stream.as_deref_mut(), entity, keyboard, now);

                // Native scrolling by key: the stepping keys a slider did not take
                // reach the box the focused element sits in.
                let jumped = super::collection::jump(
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
                if let Some((_, target, command_modifiers)) =
                    commanding.filter(|&(canvas, _, _)| canvas == entity)
                {
                    invoke(
                        state,
                        stream.as_deref_mut(),
                        entity,
                        window,
                        command_modifiers,
                        target,
                    );
                } else if commanding.is_none() {
                    if let Some((target, key_modifiers)) =
                        super::publish::keyboard_target(state, keyboard)
                    {
                        invoke(
                            state,
                            stream.as_deref_mut(),
                            entity,
                            window,
                            key_modifiers,
                            target,
                        );
                    }
                }
            }

            reduce::refresh_pseudo_states(
                state,
                hovered_node,
                pressed_node.filter(|_| pointer.any_held),
            );

            // The pan, last, and then the frame's whole answer about what
            // moved.
            scrolling.pan(state, panned);
            answer.hover_stale |=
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

        popup::dismiss(
            &mut store,
            &mut stream.as_deref_mut(),
            &popups,
            &presses,
            keyboard,
            takes_keys && !field_escape_consumed,
        );
    }

    answer.focus_took = focus_holder;
    Some(answer)
}
