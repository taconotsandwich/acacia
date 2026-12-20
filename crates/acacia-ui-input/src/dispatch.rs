//! One ordered input step, routed through the canvases of the window it
//! happened on: what each pointer is over, what the primary pointer does
//! there, and what the keys do.
//!
//! A pointer on a mounted canvas stays there for direct input. Hover reaches
//! the host elements it is mounted at as it reaches the parents of a hovered
//! item, as does a wheel none of the canvas's own boxes takes.

use acacia_input::gesture::{
    GesturePermissions, SurfaceContact, SurfaceEnv, SurfaceGestureEvent, SurfacePanned, SurfacePointerSample,
};
use acacia_input::ui_bridge::InputDeviceKind;
use acacia_ui_api::{UIPointerButton, UIPointerButtons, UIPointerFacts, UIUnitScalar};
use acacia_ui_mount::systems::push_scroll;
use acacia_ui_mount::systems::window_hit::{UICanvasTarget, UIPointerSample, UIWindowPointing, canvas_target_at};
use acacia_window::TextInputPurpose;

use super::frame_builder::{GestureHost, pointer_kind_to_feed, pointer_type_from_feed};

use super::publish::invoke_pointer;
use super::reduce;
use super::routing::RoutedFrame;
use super::scrolling::Scrolling;
use super::system::WindowAnswer;
use super::*;
use super::{drag, focus, navigate, popup, window};

mod key_defaults;
mod keys;
mod pointer;

pub(super) use key_defaults::key_defaults;
/// Route one ordered input step through this window's canvases. Keyboard
/// actions accompany only a step that takes the keys.
pub(super) fn route_step(
    world: &World,
    frame_context: &UIFrameContext,
    window: WindowId,
    canvases: &[acacia_core::Entity],
    time: Option<&acacia_app::Time>,
    step: super::routing::InputStep<'_>,
    gestures: &mut GestureHost<'_>,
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
        let captures = world.get_resource::<UIPointerCapture>();
        let held = |pointer| {
            captures
                .as_deref()
                .and_then(|captures| captures.canvas_holding(window, pointer))
        };
        let hit_samples: Vec<UIPointerSample> = pointers.all.iter().map(UIInputPointerFrame::hit_sample).collect();
        world
            .get_resource::<UIDocumentStore>()
            .map(|store| UIWindowPointing::read(world, frame_context, &store, canvases, &hit_samples, held))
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
        text_input_purpose: TextInputPurpose::default(),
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
            .map(acacia_ui_mount::action_events::UIActionSink::new);
        // Clipboard reads/writes stay gated on live window clipboard access.
        let mut input_frames = resources.borrow_mut::<acacia_window::WindowInputFrames>();
        let mut window_commands = resources.borrow_mut::<acacia_window::WindowCommands>();
        let mut window_menus = resources.borrow_mut::<acacia_window::WindowMenus>();
        let mut store = resources.borrow_mut::<UIDocumentStore>()?;
        let mut captures = resources.borrow_mut::<UIPointerCapture>()?;
        let osk = resources.borrow::<super::osk::UIOnScreenKeyboard>();
        let osk_ref = osk.as_deref();
        let active_osk_canvas = osk_ref.and_then(|res| res.active_canvas(window));
        let allow_gamepad_osk =
            active_device_kind == InputDeviceKind::Gamepad && !super::osk::is_native_touch_osk_active(world, window);

        let popups = popup::stack(&store, canvases);
        let escape_for_composition = takes_keys
            && keyboard.cancel
            && canvases.iter().any(|&entity| {
                store.get(entity).is_some_and(|state| {
                    state.focused_node.is_some_and(|focused| {
                        control_kind(state.view(), focused) == Some(ControlKind::TextInput)
                            && !state.is_disabled(focused)
                            && field_input::is_composing_for_escape(state, focused, keyboard)
                    })
                })
            });
        let escape_for_popup = takes_keys && keyboard.cancel && !escape_for_composition && popups.dismisses_on_escape();
        let key_recipient = navigate::answering_canvas(&store, osk_ref, canvases);
        let navigating = navigate::plan(&store, osk_ref, canvases, keyboard.navigation);
        let keys = keys::Keys {
            keyboard,
            key_recipient,
            navigating,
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
            let covered = navigate::canvas_covered(&store, osk_ref, entity);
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
            let mut scrolling = Scrolling::read(world, state, &reachable, popups.modal(), entity, &mut carried, now);
            let hit = |state: &MountedUIInstance, scrolling: &Scrolling<'_>| -> Vec<Option<u32>> {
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
                            UICanvasTarget::Element(node) => Some(node),
                            UICanvasTarget::Scrollbar(_) => None,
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
            scrolling.press(state, &pointer, hovered_node.or(host_hover));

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
            let dragged = drag::recognize(state, stream.as_mut(), &routed, gestures);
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
                    gestures,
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
                if keyboard.context_menu && keys.key_recipient == Some(entity) {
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
            let flushed = scroll::wheel::flush_pending(world, entity, state);
            if !flushed.is_empty() {
                for (node, delta) in flushed {
                    push_scroll(stream.as_mut(), entity, state, node, window, modifiers, delta);
                }
            }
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
            answer.text_input_purpose = TextInputPurpose::default();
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

struct StateGestureEnv<'a> {
    state: &'a MountedUIInstance,
}

impl SurfaceEnv for StateGestureEnv<'_> {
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
    dragged: Option<UIPointerId>,
    primary: UIPointerId,
    captures: &'a mut UIPointerCapture,
}

impl Contacts<'_> {
    /// A pan or pinch that starts takes its contacts' presses over. Each one
    /// ends as cancelled before the gesture starts, so the element a contact
    /// pressed hears `pointercancel` in place of the `pointerup` and tap its
    /// lift would have made. Only the primary pointer reports presses, so
    /// only its press reports the cancel.
    fn take_over(
        &mut self,
        state: &mut MountedUIInstance,
        mut stream: Option<&mut UIActionSink<'_>>,
        frame: &RoutedFrame<'_>,
        taken: &[UIPointerId],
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
                    UIPointerButton::Primary,
                    pressed,
                );
            }
        }
    }
}

fn recognize_canvas_gestures(
    state: &mut MountedUIInstance,
    mut stream: Option<&mut UIActionSink<'_>>,
    frame: &RoutedFrame<'_>,
    gestures: &mut GestureHost<'_>,
    mut contacts_held: Contacts<'_>,
    tapped_nodes: &mut Vec<u32>,
    mut select_host: Option<&mut select::SelectMenuHost<'_>>,
) -> SurfacePanned {
    let dragged = contacts_held.dragged;
    let mut contacts = Vec::new();
    for pointer in frame.pointers {
        if matches!(pointer.pointer_type, UIPointerType::Mouse | UIPointerType::Ray) || pointer.down.is_none() {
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
        contacts.push(SurfaceContact {
            pointer: pointer.pointer.value(),
            kind: pointer_kind_to_feed(pointer.pointer_type),
            node,
            position: pointer.position,
            click_count: pointer.click_count.max(1),
            down: true,
            disclosure,
            spent_by_drag: dragged == Some(pointer.pointer),
            permissions: GesturePermissions {
                pan_x: permissions.pan_x(),
                pan_y: permissions.pan_y(),
                pinch: permissions.pinch(),
            },
        });
    }

    let samples: Vec<SurfacePointerSample> = frame
        .pointers
        .iter()
        .map(|p| SurfacePointerSample {
            pointer: p.pointer.value(),
            position: (!p.away).then_some(p.position),
            delta: p.delta,
            any_held: p.any_held,
            canceled: p.cancel.is_some(),
            click_count: p.click_count,
        })
        .collect();

    let output = {
        let env = StateGestureEnv { state };
        gestures.with_recognizer(|rec| rec.recognize_surface(canvas_key(frame.canvas), &samples, &contacts, &env))
    };

    for event in output.events {
        match event {
            SurfaceGestureEvent::PinchStarted { pointers } => {
                let ids = [UIPointerId::new(pointers[0]), UIPointerId::new(pointers[1])];
                contacts_held.take_over(state, stream.as_deref_mut(), frame, &ids);
            }
            SurfaceGestureEvent::PanStarted { pointer } => {
                contacts_held.take_over(state, stream.as_deref_mut(), frame, &[UIPointerId::new(pointer)]);
            }
            SurfaceGestureEvent::Tap(tap) => {
                let facts = UIPointerFacts {
                    pointer: UIPointerId::new(tap.pointer),
                    pointer_type: pointer_type_from_feed(tap.kind),
                    button: UIPointerButton::Primary,
                    buttons: UIPointerButtons::EMPTY,
                    window_x: tap.position[0],
                    window_y: tap.position[1],
                    delta_x: 0.0,
                    delta_y: 0.0,
                    pressure: UIUnitScalar::ZERO,
                    click_count: tap.click_count.max(1),
                };
                let key = UIEventId::Click.at(UIEventPhase::End);
                push_ui_event(
                    state,
                    stream.as_deref_mut(),
                    frame.canvas,
                    UIActionSource::new(state, tap.node),
                    frame.window,
                    key,
                    frame.modifiers,
                    UIActionPayloadData::Pointer(facts),
                );
                let activation = acacia_ui_mount::mounted::interaction::PointerActivation {
                    position: frame.position(facts.pointer),
                    pressed_disclosure: tap.disclosure,
                };
                if let Some(event) = stream.as_deref().and_then(UIActionSink::pending_default) {
                    super::default_action::hold_activation(state, event, frame.modifiers, tap.node, Some(activation));
                } else if invoke_pointer(
                    state,
                    stream.as_deref_mut(),
                    frame.canvas,
                    frame.window,
                    frame.modifiers,
                    tap.node,
                    activation,
                    select_host.as_deref_mut(),
                    false,
                ) {
                    tapped_nodes.push(tap.node);
                }
                pointer::double_click(state, stream.as_deref_mut(), frame, tap.node, facts);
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
