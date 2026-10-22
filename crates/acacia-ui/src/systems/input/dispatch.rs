//! One ordered input step, routed through the canvases of the window it
//! happened on: what each pointer is over, what the primary pointer does
//! there, and what the keys do.

use super::frame::RoutedFrame;
use super::reduce;
use super::scrolling::Scrolling;
use super::system::WindowAnswer;
use super::*;
use super::{drag, focus, gesture, navigate, popup, shortcut, window};

mod keys;
mod pointer;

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

    // Where every pointer is on each canvas. A world-space canvas is reached by
    // a raycast and a mounted one through its host, both of which read what
    // the document store is borrowed out of below, so they are read here.
    let pointing =
        super::mounting::Pointing::read(world, frame_context, window, pointers, canvases);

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
        // canvas answers for it however many are mounted, and Tab walks them
        // all to find which.
        let claimed = super::keyboard::claimed_by_focus(&store, canvases, keyboard);
        let navigating = navigate::plan(&store, canvases, keyboard.navigation.filter(|_| !claimed));
        // A chord means one command however many canvases the window holds, so
        // exactly one of them answers for it, the same way.
        let commanding = shortcut::answering_canvas(&store, canvases, keyboard);
        let keys = keys::Keys {
            keyboard,
            claimed,
            navigating,
            commanding,
            now,
        };
        // What the window has open over it. A modal popup owns the pointer
        // while it is up, and a press away from every popup closes the ones
        // that dismiss that way -- both are the window's answer rather than a
        // canvas's, so both are read from the window's canvases at once.
        let popups = popup::stack(&store, canvases);
        let mut presses = popup::PressWitness::default();
        let mut field_escape_consumed = false;
        let mut carried = super::scrolling::Carried::new();

        for &entity in canvases {
            // A canvas a modal scope up on one of its hosts covers takes no
            // focus from a press.
            let covered = focus::covered(&store, entity);
            let Some(state) = store.get_mut(entity) else {
                continue;
            };
            let modifiers = keyboard.modifiers;
            focus::drop_disabled(state, stream.as_deref_mut(), entity, window, modifiers);
            let canvas_positions = pointing.positions(entity);
            // What every pointer on this canvas is over. Depth-first order
            // means the deepest node under a pointer is the one it is over.
            // A pointer another canvas has captured is over nothing here: it
            // belongs to the element holding it until it lifts, and a canvas
            // it merely travels across may not take it away.
            // A pointer a scrollbar has taken is over nothing here either: a
            // bar is drawn over the box's content and is no part of the
            // document, so its pointer presses nothing, focuses nothing,
            // clicks nothing and drags nothing.
            let mut scrolling =
                Scrolling::read(state, &canvas_positions, &popups, entity, &mut carried, now);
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
            // under it in the frame it did so. What none of this canvas's
            // boxes takes goes on to the boxes holding it on its hosts.
            let primary_index = pointers.primary_index();
            let hosts = pointing.hosts(entity, primary_index);
            let aim = scrolling.aim(pointers, &targets, &canvas_positions, hosts);
            let turned = scrolling.wheel(&mut store, aim, &mut carried, pointers, modifiers, now);
            let Some(state) = store.get_mut(entity) else {
                continue;
            };
            if turned {
                scrolling.reread(state, &canvas_positions);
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
            // The element a canvas mounted here is at, when the pointer is
            // over that canvas.
            let host_hover = popups.reached(
                state.view(),
                entity,
                pointing.hovered_host(entity, primary_index),
            );

            // What the primary pointer does to a bar. A wheel, a pan, a
            // scrollbar and a stepping key all move a box through the one
            // seam, so all four are collected in `scrolling` and published
            // once, below, in the same terms.
            scrolling.bar(state, &pointer, pointers.primary_index(), canvas_position);
            scrolling.hover(state, pointers.primary_index());
            Scrolling::press(state, &pointer, hovered_node.or(host_hover));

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
            let primary = pointer::Primary {
                frame: pointer,
                position: canvas_position,
                hovered: hovered_node,
                pressed: captures.node_on(window, pointer.pointer, entity),
            };
            pointer::cross(state, stream.as_deref_mut(), &routed, &pointer, hovering);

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
                    bound: primary.bound(),
                    position: canvas_position,
                    down: pointer.down,
                },
                modifiers,
                now,
            );

            pointer::report(state, stream.as_deref_mut(), &routed, &primary);
            if pointer::press(state, stream.as_deref_mut(), &routed, &primary, covered) {
                focus_holder = Some(entity);
            }
            let extend = keyboard.edit_keys.extend;
            pointer::hold(state, stream.as_deref_mut(), &routed, &primary, extend);

            // What a pointer that pressed on a drag source is carrying. It
            // reads the same travel a click or a gesture would, and decides
            // first, so a completed drag is not also a click.
            let dragged = drag::recognize(state, stream.as_deref_mut(), &routed);
            pointer::release(
                state,
                stream.as_deref_mut(),
                &routed,
                &primary,
                dragged == Some(pointer.pointer),
                captures.disclosure_on(window, pointer.pointer, entity),
            );

            // What the direct pointers on this canvas are doing: a tap, a pan,
            // or a pinch. The single-pointer route above reports where each
            // pointer is; this decides what its travel means.
            let panned = gesture::recognize(state, stream.as_deref_mut(), &routed);

            if takes_keys {
                let typed = keys::route(
                    state,
                    stream.as_deref_mut(),
                    &routed,
                    &keys,
                    &mut scrolling,
                    input_frames.as_deref_mut(),
                    window_commands.as_deref_mut(),
                );
                field_escape_consumed |= typed.escape_consumed;
                if typed.navigated {
                    focus_holder = Some(entity);
                }
            }

            reduce::refresh_pseudo_states(
                state,
                hovered_node.or(host_hover),
                primary.pressed.filter(|_| pointer.any_held),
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
                if let Some(bound) = primary.bound() {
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
