//! One ordered input step, routed through the canvases of the window it
//! happened on: what each pointer is over, what the primary pointer does
//! there, and what the keys do.
//!
//! A pointer on a mounted canvas stays there for direct input. Hover reaches
//! the host elements it is mounted at as it reaches the parents of a hovered
//! item, as does a wheel none of the canvas's own boxes takes.

use acacia_ui_api::UiPointerButton;
use acacia_ui_api::input_port::{UiInputDeviceKind, UiTextInputPurpose};
use acacia_ui_mount::screen_flow::UiScreenStack;
use acacia_ui_mount::systems::window_hit::{UiCanvasTarget, UiWindowPointing, canvas_target_at};

use super::publish::invoke_pointer;
use super::reduce;
use super::routing::RoutedFrame;
use super::scrolling::Scrolling;
use super::system::WindowAnswer;
use super::*;
use super::{drag, focus, navigate, popup, shortcut, window};

mod keys;
mod pointer;

/// Route one ordered input step through this window's canvases. Keyboard
/// actions accompany only a step that takes the keys.
pub(super) fn route_step(
    world: &World,
    frame_context: &UiFrameContext,
    window: WindowId,
    canvases: &[acacia_core::Entity],
    time: Option<&acacia_app::Time>,
    step: super::routing::InputStep<'_>,
    port: &mut UiInputPort,
) -> Option<WindowAnswer> {
    let super::routing::InputStep {
        pointers,
        keyboard,
        takes_keys,
        active_device_kind,
    } = step;
    let scale = frame_context.window_scale(window);
    let pointer = pointers.primary_frame();

    let pointing = {
        let captures = world.get_resource::<UiPointerCapture>();
        let held = |pointer| {
            captures
                .as_deref()
                .and_then(|captures| captures.canvas_holding(window, pointer))
        };
        world
            .get_resource::<UiDocumentStore>()
            .map(|store| UiWindowPointing::read(world, frame_context, &store, canvases, &pointers.all, held))
            .unwrap_or_default()
    };

    let mut answer = WindowAnswer {
        window,
        held: pointers
            .all
            .iter()
            .filter(|frame| frame.any_held)
            .map(|frame| frame.pointer)
            .collect(),
        any_focused_input: false,
        candidate_area: None,
        owns_pointer: false,
        cursor_request: None,
        focus_took: None,
        hover_stale: false,
        text_input_purpose: UiTextInputPurpose::default(),
        cancel_unconsumed: false,
        osk_keys: Vec::new(),
        osk_open: None,
    };
    let mut cursor_stated = false;
    let mut focus_holder: Option<acacia_core::Entity> = None;

    {
        let resources = world.resources();
        let mut stream_queue = resources.borrow_mut::<acacia_events::EngineEventQueue>();
        let mut stream = stream_queue
            .as_deref_mut()
            .map(acacia_ui_mount::action_events::UiActionSink::new);
        // Clipboard reads/writes stay gated on live window clipboard access.
        let mut input_frames = resources.borrow_mut::<acacia_window::WindowInputFrames>();
        let mut window_commands = resources.borrow_mut::<acacia_window::WindowCommands>();
        let mut window_menus = resources.borrow_mut::<acacia_window::WindowMenus>();
        let mut store = resources.borrow_mut::<UiDocumentStore>()?;
        let mut captures = resources.borrow_mut::<UiPointerCapture>()?;
        let screens = resources.borrow::<UiScreenStack>();
        let osk = resources.borrow::<super::osk::UiOnScreenKeyboard>();
        let screens_ref = screens.as_deref();
        let active_osk_canvas = osk.as_deref().and_then(|res| res.active_canvas(window));
        let allow_gamepad_osk = (active_device_kind == UiInputDeviceKind::Gamepad
            || port.active_device_kind() == UiInputDeviceKind::Gamepad)
            && !super::osk::is_native_touch_osk_active(world, window, port);

        let popups = popup::stack(&store, canvases);
        let claimed = claimed_by_focus(&store, screens_ref, canvases, keyboard);
        let escape_for_composition = takes_keys
            && keyboard.cancel
            && !claimed
            && canvases.iter().any(|&entity| {
                store.get(entity).is_some_and(|state| {
                    state.focused_node.is_some_and(|focused| {
                        control_kind(state.view(), focused) == Some(ControlKind::TextInput)
                            && !state.is_disabled(focused)
                            && field_input::is_composing_for_escape(state, focused, keyboard)
                    })
                })
            });
        let escape_for_popup =
            takes_keys && keyboard.cancel && !claimed && !escape_for_composition && popups.dismisses_on_escape();
        let key_recipient = navigate::answering_canvas_with_screens(&store, screens_ref, canvases);
        let navigating = navigate::plan(&store, screens_ref, canvases, keyboard.navigation.filter(|_| !claimed));
        let commanding = shortcut::answering_canvas(
            &store,
            screens_ref,
            canvases,
            keyboard,
            escape_for_composition || escape_for_popup,
        );
        let keys = keys::Keys {
            keyboard,
            key_recipient,
            claimed,
            navigating,
            commanding,
            time,
            allow_gamepad_osk,
            active_osk_canvas,
            allow_field_escape: !escape_for_popup,
        };
        let mut presses = popup::PressWitness::default();
        let mut field_escape_consumed = false;
        let mut carried = super::scrolling::Carried::new();
        captures.travel(window, &pointers.all);
        let macos = cfg!(target_os = "macos");
        // Which pointers pressed on something on a canvas earlier in this
        // step. A press stops at the first canvas where it reaches something,
        // a scrollbar or a disabled control included, so no canvas behind is
        // offered it.
        let mut stopped = vec![false; pointers.all.len()];

        for &entity in canvases {
            let covered = focus::settle::covered_with_screens(&store, screens_ref, entity);
            let Some(state) = store.get_mut(entity) else {
                continue;
            };
            let now = acacia_ui_mount::systems::clock_time_secs(time, state.clock);
            let modifiers = keyboard.modifiers;
            focus::settle::drop_unfocusable(state, stream.as_mut(), entity, window, modifiers);
            let canvas_positions = pointing.positions(entity);
            // Where this canvas may meet each pointer: nowhere for a press an
            // earlier canvas stopped, on a box or on a bar.
            let reachable: Vec<Option<[f32; 2]>> = canvas_positions
                .iter()
                .zip(&stopped)
                .map(|(position, &stopped)| position.filter(|_| !stopped))
                .collect();
            let mut scrolling = Scrolling::read(state, &reachable, popups.modal(), entity, &mut carried, now);
            let hit = |state: &MountedUiInstance, scrolling: &Scrolling<'_>| -> Vec<Option<u32>> {
                reachable
                    .iter()
                    .zip(&pointers.all)
                    .enumerate()
                    .map(|(index, (position, frame))| {
                        if captures.is_bound_elsewhere(window, frame.pointer, entity) {
                            return None;
                        }
                        if scrolling.takes(state, index, frame.pointer) {
                            return None;
                        }
                        match canvas_target_at(state, entity, (*position)?, popups.modal())? {
                            UiCanvasTarget::Element(node) => Some(node),
                            UiCanvasTarget::Scrollbar(_) => None,
                        }
                    })
                    .collect()
            };
            let mut targets = hit(state, &scrolling);
            let primary_index = pointers.primary;
            let hosts = pointing.hosts(entity, primary_index);
            let aim = scrolling.aim(pointers, &targets, &canvas_positions, hosts);
            if let Some(aim) = &aim {
                let wheels = &pointers.wheels;
                pointer::wheel(
                    state,
                    stream.as_mut(),
                    entity,
                    window,
                    modifiers,
                    aim.target(),
                    &pointer,
                    wheels,
                );
            }
            let turned = scrolling.wheel(&mut store, aim, &mut carried, pointers, modifiers, now);
            let Some(state) = store.get_mut(entity) else {
                continue;
            };
            if turned {
                scrolling.reread(state, &reachable);
                targets = hit(state, &scrolling);
            }
            let pressed = scrolling.owners(&targets);
            for ((stopped, frame), reached) in stopped.iter_mut().zip(&pointers.all).zip(&pressed) {
                *stopped |= frame.down.is_some() && reached.is_some();
            }
            popups.note_press(&mut presses, state, entity, &pointers.all, &canvas_positions, &pressed);
            let hovering = targets.get(pointers.primary).copied().flatten();
            popups.take_presses(state, entity, &pointers.all, &canvas_positions, &mut targets);

            let routed = RoutedFrame {
                canvas: entity,
                window,
                modifiers,
                pointers: &pointers.all,
                positions: &canvas_positions,
                targets: &targets,
            };
            let canvas_position = canvas_positions.get(pointers.primary).copied().flatten();
            let hovered_node = targets.get(pointers.primary).copied().flatten();
            let host_hover = pointing
                .hovered_host(entity, primary_index)
                .filter(|&node| popups.modal().reaches(state.view(), entity, node));

            scrolling.bar(state, &pointer, pointers.primary, canvas_position);
            scrolling.hover(state, pointers.primary);
            Scrolling::press(state, &pointer, hovered_node.or(host_hover));

            for (frame, target) in pointers.all.iter().zip(&targets) {
                let (Some(_), Some(target)) = (frame.down, *target) else {
                    continue;
                };
                if !is_within_disabled_control(state.view(), target) {
                    let press = super::capture::Press {
                        disclosure: routed
                            .position(frame.pointer)
                            .and_then(|point| super::tree::disclosure(state, target, point))
                            .is_some(),
                        menu: pointer::menu_button(frame, keyboard.modifiers, macos),
                    };
                    captures.take(window, frame, entity, target, state.identify(target), press);
                }
            }
            let primary = pointer::Primary {
                frame: pointer,
                position: canvas_position,
                hovered: hovered_node,
                pressed: captures.node_on(window, pointer.pointer, entity),
            };
            pointer::cross(state, stream.as_mut(), &routed, &pointer, hovering);

            popup::tooltips(state, stream.as_mut(), entity, primary.bound(), modifiers, now);

            pointer::report(state, stream.as_mut(), &routed, &primary);
            if pointer::press(state, stream.as_mut(), &routed, &primary, covered) {
                focus_holder = Some(entity);
            }
            let extend = keyboard.edit_keys.extend;
            pointer::hold(state, stream.as_mut(), &routed, &primary, extend);

            let runtime_viewport = screen_camera_viewport_for_state(state, &frame_context.camera_viewports);
            let dragged = drag::recognize(state, stream.as_mut(), &routed, port);
            let menu = captures.menu_on(window, pointer.pointer, entity);
            let clicked_node = {
                let mut select_host = window_menus.as_deref_mut().map(|menus| select::SelectMenuHost {
                    menus,
                    context: frame_context,
                    runtime_viewport,
                });
                pointer::release(
                    state,
                    stream.as_mut(),
                    &routed,
                    &primary,
                    dragged == Some(pointer.pointer)
                        || captures.asks_instead_of_clicking(window, pointer.pointer, entity),
                    captures.disclosure_on(window, pointer.pointer, entity),
                    select_host.as_mut(),
                )
            };
            // The release of a press that asked for a context menu opens it,
            // after the press ends, unless the pointer travelled past the drag
            // slop in between: that press moved something, such as a camera.
            if let Some((button, true)) = menu
                && pointer.up == Some(button)
            {
                pointer::context_menu(state, stream.as_mut(), &routed, &primary, button, &mut presses);
            }
            if active_osk_canvas == Some(entity)
                && let Some(node) = clicked_node
                && let Some(owner) = controls::nearest_activatable_ancestor(state.view(), node)
                && let Some(osk_key) = state.view().value(owner, "acacia-osk-key")
            {
                answer.osk_keys.push(osk_key.to_owned());
            }

            let mut tapped_nodes = Vec::new();
            let panned = {
                let mut select_host = window_menus.as_deref_mut().map(|menus| select::SelectMenuHost {
                    menus,
                    context: frame_context,
                    runtime_viewport,
                });
                recognize_canvas_gestures(
                    state,
                    stream.as_mut(),
                    &routed,
                    port,
                    Contacts {
                        dragged,
                        primary: pointer.pointer,
                        captures: &mut captures,
                    },
                    &mut tapped_nodes,
                    select_host.as_mut(),
                )
            };
            if active_osk_canvas == Some(entity) {
                for node in tapped_nodes {
                    if let Some(owner) = controls::nearest_activatable_ancestor(state.view(), node)
                        && let Some(osk_key) = state.view().value(owner, "acacia-osk-key")
                    {
                        answer.osk_keys.push(osk_key.to_owned());
                    }
                }
            }

            if takes_keys {
                let select_host = window_menus.as_deref_mut().map(|menus| select::SelectMenuHost {
                    menus,
                    context: frame_context,
                    runtime_viewport,
                });
                let typed = keys::route(
                    state,
                    stream.as_mut(),
                    &routed,
                    &keys,
                    &mut scrolling,
                    keys::PlatformKeyHost {
                        input_frames: input_frames.as_deref_mut(),
                        window_commands: window_commands.as_deref_mut(),
                        select_host,
                    },
                );
                field_escape_consumed |= typed.escape_consumed;
                if typed.navigated {
                    focus_holder = Some(entity);
                }
                if keyboard.context_menu && !keys.claimed && keys.key_recipient == Some(entity) {
                    keys::context_menu(
                        state,
                        stream.as_mut(),
                        &routed,
                        frame_context,
                        runtime_viewport,
                        &mut presses,
                    );
                }
                if let Some(osk_key) = typed.osk_key {
                    answer.osk_keys.push(osk_key);
                }
                if let Some((focused, purpose)) = typed.open_osk
                    && answer.osk_open.is_none()
                {
                    answer.osk_open = Some((entity, state.identify(focused), focused, purpose));
                }
            }

            let bar_owner = scrolling.owner_hover(state, pointers.primary, pointer.pointer);
            // Read the capture again: a gesture may have taken the press over.
            let held_pressed = captures
                .node_on(window, pointer.pointer, entity)
                .filter(|_| pointer.any_held);
            reduce::refresh_pseudo_states(state, hovered_node.or(host_hover).or(bar_owner), held_pressed);
            reduce::refresh_slider_thumb_part_states(state, hovered_node, held_pressed, canvas_position);

            scrolling.pan(state, panned, now);
            answer.hover_stale |= scrolling.publish(state, stream.as_mut(), entity, window, modifiers);

            if let Some(focused) = state.focused_node
                && control_kind(state.view(), focused) == Some(ControlKind::TextInput)
            {
                if !answer.any_focused_input {
                    answer.text_input_purpose = crate::text_edit::element_text_input_purpose(state.view(), focused);
                }
                answer.any_focused_input = true;
                answer.candidate_area = answer.candidate_area.or_else(|| {
                    text_edit::candidate_area(
                        state,
                        focused,
                        scale,
                        &frame_context.window_sizes,
                        frame_context.authoring_preview.as_ref(),
                        runtime_viewport,
                    )
                });
            }

            if !cursor_stated && let Some(bound) = primary.bound() {
                let (owns_pointer, cursor_request) = window::window_cursor_request(world, state, bound);
                answer.owns_pointer = owns_pointer;
                answer.cursor_request = cursor_request;
                cursor_stated = true;
            }
        }

        let popup_closed_by_escape = popup::dismiss(
            &mut store,
            &mut stream.as_mut(),
            &popups,
            &presses,
            keyboard,
            takes_keys && !field_escape_consumed,
        );
        if popup_closed_by_escape {
            answer.any_focused_input = false;
            answer.candidate_area = None;
            answer.text_input_purpose = UiTextInputPurpose::default();
            for &entity in canvases {
                let Some(state) = store.get(entity) else {
                    continue;
                };
                if let Some(focused) = state.focused_node
                    && control_kind(state.view(), focused) == Some(ControlKind::TextInput)
                {
                    let runtime_viewport = screen_camera_viewport_for_state(state, &frame_context.camera_viewports);
                    if !answer.any_focused_input {
                        answer.text_input_purpose = crate::text_edit::element_text_input_purpose(state.view(), focused);
                    }
                    answer.any_focused_input = true;
                    answer.candidate_area = answer.candidate_area.or_else(|| {
                        text_edit::candidate_area(
                            state,
                            focused,
                            scale,
                            &frame_context.window_sizes,
                            frame_context.authoring_preview.as_ref(),
                            runtime_viewport,
                        )
                    });
                }
            }
        }
        if takes_keys && keyboard.cancel && !field_escape_consumed && !popup_closed_by_escape {
            answer.cancel_unconsumed = true;
        }
    }

    answer.focus_took = focus_holder;
    Some(answer)
}

fn claimed_by_focus(
    store: &UiDocumentStore,
    screens: Option<&UiScreenStack>,
    canvases: &[acacia_core::Entity],
    keyboard: &UiInputKeyStep,
) -> bool {
    let Some(state) =
        navigate::answering_canvas_with_screens(store, screens, canvases).and_then(|canvas| store.get(canvas))
    else {
        return false;
    };
    let view = state.view();
    state.focused_node.is_some_and(|focused| {
        focus::is_focusable(view, focused)
            && view.value(focused, "acacia-key-claims").is_some_and(|claims| {
                claims.split_ascii_whitespace().any(|name| {
                    name == "*"
                        || keyboard
                            .pressed_keys
                            .iter()
                            .any(|press| press.key.eq_ignore_ascii_case(name))
                })
            })
    })
}

struct StateGestureEnv<'a> {
    state: &'a MountedUiInstance,
}

impl UiGestureEnv for StateGestureEnv<'_> {
    fn accepts_input(&self, node: u32) -> bool {
        node_accepts_input(self.state, node)
    }

    fn common_ancestor(&self, a: u32, b: u32) -> u32 {
        let view = self.state.view();
        reduce::lowest_common_ancestor(view, a, b).unwrap_or_else(|| view.root())
    }

    fn release_lands(&self, node: u32, position: [f32; 2]) -> bool {
        release_lands(self.state, node, position)
    }
}

/// Who holds the contacts gesture recognition reads: the pointer a drag
/// consumed, the step's primary pointer, and the presses each pointer holds.
struct Contacts<'a> {
    dragged: Option<UiPointerId>,
    primary: UiPointerId,
    captures: &'a mut UiPointerCapture,
}

impl Contacts<'_> {
    /// A pan or pinch that starts takes its contacts' presses over. Each one
    /// ends as cancelled before the gesture starts, so the element a contact
    /// pressed hears `pointercancel` in place of the `pointerup` and tap its
    /// lift would have made. Only the primary pointer reports presses, so
    /// only its press reports the cancel.
    fn take_over(
        &mut self,
        state: &mut MountedUiInstance,
        mut stream: Option<&mut UiActionSink<'_>>,
        frame: &RoutedFrame<'_>,
        taken: &[UiPointerId],
    ) {
        for &id in taken {
            let pressed = self.captures.node_on(frame.window, id, frame.canvas);
            self.captures.cancel(frame.window, id);
            if id != self.primary {
                continue;
            }
            if let Some(contact) = frame.pointers.iter().find(|contact| contact.pointer == id) {
                pointer::cancel(
                    state,
                    stream.as_deref_mut(),
                    frame,
                    contact,
                    UiPointerButton::Primary,
                    pressed,
                );
            }
        }
    }
}

fn recognize_canvas_gestures(
    state: &mut MountedUiInstance,
    mut stream: Option<&mut UiActionSink<'_>>,
    frame: &RoutedFrame<'_>,
    port: &mut UiInputPort,
    mut contacts_held: Contacts<'_>,
    tapped_nodes: &mut Vec<u32>,
    mut select_host: Option<&mut select::SelectMenuHost<'_>>,
) -> UiPanned {
    let dragged = contacts_held.dragged;
    let mut contacts = Vec::new();
    for pointer in frame.pointers {
        if matches!(pointer.pointer_type, UiPointerType::Mouse | UiPointerType::Ray) || pointer.down.is_none() {
            continue;
        }
        let Some(node) = frame
            .target(pointer.pointer)
            .filter(|&node| node_accepts_input(state, node))
        else {
            continue;
        };
        let permissions = resolve_touch_action(state.view(), node);
        let disclosure = frame
            .position(pointer.pointer)
            .and_then(|point| super::tree::disclosure(state, node, point))
            .is_some();
        contacts.push(UiGestureContactInput {
            pointer: pointer.pointer,
            pointer_type: pointer.pointer_type,
            node,
            position: pointer.position,
            buttons: pointer.buttons,
            pressure: pointer.pressure,
            click_count: pointer.click_count.max(1),
            down: true,
            held: pointer.any_held,
            disclosure,
            spent_by_drag: dragged == Some(pointer.pointer),
            can_pan_x: permissions.pan_x(),
            can_pan_y: permissions.pan_y(),
            can_pinch: permissions.pinch(),
        });
    }

    let output = {
        let env = StateGestureEnv { state };
        port.recognize_gestures(canvas_key(frame.canvas), frame.pointers, &contacts, &env)
    };

    for event in output.events {
        match event {
            UiGestureEvent::Pinch {
                phase,
                node,
                pointers,
                pinch,
            } => {
                if phase == UiEventPhase::Start {
                    contacts_held.take_over(state, stream.as_deref_mut(), frame, &pointers);
                }
                push_ui_event(
                    stream.as_deref_mut(),
                    frame.canvas,
                    UiActionSource::new(state, node),
                    frame.window,
                    UiEventId::Pinch.at(phase),
                    frame.modifiers,
                    UiActionPayloadData::Pinch(pinch),
                );
            }
            UiGestureEvent::Pan { phase, node, facts } => {
                if phase == UiEventPhase::Start {
                    contacts_held.take_over(state, stream.as_deref_mut(), frame, &[facts.pointer]);
                }
                push_ui_event(
                    stream.as_deref_mut(),
                    frame.canvas,
                    UiActionSource::new(state, node),
                    frame.window,
                    UiEventId::Pan.at(phase),
                    frame.modifiers,
                    UiActionPayloadData::Pointer(facts),
                );
            }
            UiGestureEvent::Tap {
                node,
                disclosure,
                facts,
            } => {
                let key = UiEventId::Click.at(UiEventPhase::End);
                let from = super::default_action::cursor(stream.as_deref());
                push_ui_event(
                    stream.as_deref_mut(),
                    frame.canvas,
                    UiActionSource::new(state, node),
                    frame.window,
                    key,
                    frame.modifiers,
                    UiActionPayloadData::Pointer(facts),
                );
                let activation = acacia_ui_mount::mounted::interaction::PointerActivation {
                    position: frame.position(facts.pointer),
                    pressed_disclosure: disclosure,
                };
                if let Some(records) = super::default_action::listened(state, stream.as_deref(), node, key, from) {
                    super::default_action::hold_activation(
                        state,
                        vec![records],
                        frame.modifiers,
                        node,
                        Some(activation),
                    );
                } else if invoke_pointer(
                    state,
                    stream.as_deref_mut(),
                    frame.canvas,
                    frame.window,
                    frame.modifiers,
                    node,
                    activation,
                    select_host.as_deref_mut(),
                    false,
                ) {
                    tapped_nodes.push(node);
                }
                pointer::double_click(state, stream.as_deref_mut(), frame, node, facts);
            }
        }
    }
    output.panned
}

fn resolve_touch_action(view: MountedDom<'_>, node: u32) -> acacia_ui_style::TouchActionPermissions {
    let mut permissions = acacia_ui_style::TouchActionPermissions::ALL;
    let mut current = Some(node);
    while let Some(index) = current {
        permissions = permissions.intersect(view.style(index).touch_action.permissions());
        current = view.parent(index);
    }
    permissions
}
