//! One ordered input step, routed through the canvases of the window it
//! happened on: what each pointer is over, what the primary pointer does
//! there, and what the keys do.
//!
//! A pointer on a mounted canvas stays there for direct input. Hover reaches
//! the host elements it is mounted at as it reaches the parents of a hovered
//! item, as does a wheel none of the canvas's own boxes takes.

use std::cell::OnceCell;
use std::collections::HashMap;

use acacia_input::gesture::{
    GesturePermissions, GestureRecognizer, SurfaceContact, SurfaceEnv, SurfaceGestureEvent, SurfacePanned,
    SurfacePointerSample, SurfaceTap,
};
use acacia_input::ui_bridge::InputDeviceKind;
use acacia_ui_api::{UIPointerButton, UIPointerButtons, UIPointerFacts, UIUnitScalar};
use acacia_ui_mount::systems::push_scroll;
use acacia_ui_mount::systems::window_hit::{
    UICanvasTarget, UIModalReach, UIPointerSample, UIWindowPointing, canvas_target_at,
};
use acacia_window::TextInputPurpose;

use super::frame_builder::{pointer_kind_to_feed, pointer_type_from_feed};

use super::publish::invoke_pointer;
use super::reduce;
use super::routing::RoutedFrame;
use super::scrolling::{self, Scrolling};
use super::system::WindowAnswer;
use super::*;
use super::{drag, focus, navigate, popup, window};

mod key_defaults;
mod keys;
mod pointer;

pub(super) use key_defaults::key_defaults;

#[allow(clippy::too_many_arguments)]
fn hit_targets(
    world: &World,
    state: &MountedUIInstance,
    scrolling: &Scrolling<'_>,
    reachable: &[Option<[f32; 2]>],
    pointers: &UIInputPointerStep,
    captures: &UIPointerCapture,
    window: WindowId,
    entity: Entity,
    modal: &UIModalReach,
) -> Vec<Option<Entity>> {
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
            match canvas_target_at(world, state, entity, (*position)?, modal)? {
                UICanvasTarget::Element(node) => Some(node),
                UICanvasTarget::Scrollbar(_) => None,
            }
        })
        .collect()
}

/// Route one ordered input step through this window's canvases. Keyboard
/// actions accompany only a step that takes the keys.
pub(super) fn route_step(
    world: &mut World,
    frame_context: &UIFrameContext,
    window: WindowId,
    canvases: &[Entity],
    step: super::routing::InputStep<'_>,
    gestures: &mut GestureRecognizer,
) -> Option<WindowAnswer> {
    let super::routing::InputStep {
        pointers,
        keyboard,
        takes_keys,
        active_device_kind,
    } = step;
    if !world.resources().contains::<UIDocumentStore>() || !world.resources().contains::<UIPointerCapture>() {
        return None;
    }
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

    let allow_gamepad_osk =
        active_device_kind == InputDeviceKind::Gamepad && !super::osk::is_native_touch_osk_active(world, window);

    let (active_osk_canvas, popups, escape_for_popup, key_recipient, navigating) = {
        let store = world.get_resource::<UIDocumentStore>()?;
        let osk = world.get_resource::<super::osk::UIOnScreenKeyboard>();
        let osk_ref = osk.as_deref();
        let active_osk_canvas = osk_ref.and_then(|res| res.active_canvas(window));
        let popups = popup::stack(world, &store, canvases);
        let escape_for_composition = takes_keys
            && keyboard.cancel
            && canvases.iter().any(|&entity| {
                store.get(entity).is_some_and(|state| {
                    state.focused_node.is_some_and(|focused| {
                        let views = UIWorldViews::new(world);
                        let view = views.tree(state);
                        control_kind(view, focused) == Some(ControlKind::TextInput)
                            && !view.is_disabled(focused)
                            && field_input::is_composing_for_escape(world, state, focused, keyboard)
                    })
                })
            });
        let escape_for_popup = takes_keys && keyboard.cancel && !escape_for_composition && popups.dismisses_on_escape();
        let key_recipient = navigate::answering_canvas(world, &store, osk_ref, canvases);
        let navigating = navigate::plan(world, &store, osk_ref, canvases, keyboard.navigation);
        (active_osk_canvas, popups, escape_for_popup, key_recipient, navigating)
    };

    let keys = keys::Keys {
        keyboard,
        key_recipient,
        navigating,
        allow_gamepad_osk,
        active_osk_canvas,
        allow_field_escape: !escape_for_popup,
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
    let mut focus_holder: Option<Entity> = None;

    world.resource_scope::<UIPointerCapture, _>(|world, captures| {
        with_optional_resource::<acacia_events::EngineEventQueue, _>(world, |world, queue| {
            let mut stream = queue.map(acacia_ui_mount::action_events::UIActionSink::new);
            // Clipboard reads/writes stay gated on live window clipboard access.
            with_optional_resource::<acacia_window::WindowInputFrames, _>(world, |world, mut input_frames| {
                with_optional_resource::<acacia_window::WindowCommands, _>(world, |world, mut window_commands| {
                    with_optional_resource::<acacia_window::WindowMenus, _>(world, |world, mut window_menus| {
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
                        let modifiers = keyboard.modifiers;

                        for &entity in canvases {
                            let covered = {
                                let store = world.get_resource::<UIDocumentStore>();
                                let osk = world.get_resource::<super::osk::UIOnScreenKeyboard>();
                                store
                                    .as_deref()
                                    .is_some_and(|store| navigate::canvas_covered(world, store, osk.as_deref(), entity))
                            };
                            let Some((now, mut scrolling, mut targets, aim, canvas_positions, reachable)) =
                                UIDocumentStore::with_instance_mut(world, entity, |world, state| {
                                    let now = {
                                        let time = world.get_resource::<acacia_app::Time>();
                                        acacia_ui_mount::systems::clock_time_secs(time.as_deref(), state.clock)
                                    };
                                    focus::settle::drop_unfocusable(
                                        world,
                                        state,
                                        stream.as_mut(),
                                        entity,
                                        window,
                                        modifiers,
                                    );
                                    let canvas_positions = pointing.positions(entity);
                                    // Where this canvas may meet each pointer: nowhere for a press an
                                    // earlier canvas stopped, on a box or on a bar.
                                    let reachable: Vec<Option<[f32; 2]>> = canvas_positions
                                        .iter()
                                        .zip(&stopped)
                                        .map(|(position, &stopped)| position.filter(|_| !stopped))
                                        .collect();
                                    let scrolling = Scrolling::read(
                                        world,
                                        state,
                                        &reachable,
                                        popups.modal(),
                                        entity,
                                        &mut carried,
                                        now,
                                    );
                                    let targets = hit_targets(
                                        world,
                                        state,
                                        &scrolling,
                                        &reachable,
                                        pointers,
                                        captures,
                                        window,
                                        entity,
                                        popups.modal(),
                                    );
                                    let primary_index = pointers.primary;
                                    let hosts = pointing.hosts(entity, primary_index);
                                    let aim = scrolling.aim(pointers, &targets, &canvas_positions, hosts);
                                    if let Some(aim) = &aim {
                                        let wheels = &pointers.wheels;
                                        pointer::wheel(
                                            world,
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
                                    (now, scrolling, targets, aim, canvas_positions, reachable)
                                })
                            else {
                                continue;
                            };

                            let turned = scrolling.wheel(world, aim, &mut carried, pointers, modifiers, now);
                            UIDocumentStore::with_instance_mut(world, entity, |world, state| {
                                if turned {
                                    scrolling.reread(world, state, &reachable);
                                    targets = hit_targets(
                                        world,
                                        state,
                                        &scrolling,
                                        &reachable,
                                        pointers,
                                        captures,
                                        window,
                                        entity,
                                        popups.modal(),
                                    );
                                }
                                let pressed = scrolling.owners(&targets);
                                for ((stopped, frame), reached) in stopped.iter_mut().zip(&pointers.all).zip(&pressed) {
                                    *stopped |= frame.down.is_some() && reached.is_some();
                                }
                                popups.note_press(
                                    world,
                                    &mut presses,
                                    state,
                                    entity,
                                    &pointers.all,
                                    &canvas_positions,
                                    &pressed,
                                );
                                let hovering = targets.get(pointers.primary).copied().flatten();
                                popups.take_presses(
                                    world,
                                    state,
                                    entity,
                                    &pointers.all,
                                    &canvas_positions,
                                    &mut targets,
                                );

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
                                let primary_index = pointers.primary;
                                let host_hover = pointing.hovered_host(entity, primary_index).filter(|&node| {
                                    let views = UIWorldViews::new(world);
                                    popups.modal().reaches(views.tree(state), entity, node)
                                });

                                scrolling.bar(world, state, &pointer, pointers.primary, canvas_position);
                                scrolling.hover(world, state, pointers.primary);
                                scrolling.press(world, state, &pointer, hovered_node.or(host_hover));

                                for (frame, target) in pointers.all.iter().zip(&targets) {
                                    let (Some(_), Some(target)) = (frame.down, *target) else {
                                        continue;
                                    };
                                    let enabled = {
                                        let views = UIWorldViews::new(world);
                                        !is_within_disabled_control(views.tree(state), target)
                                    };
                                    if enabled {
                                        let press = super::capture::Press {
                                            disclosure: routed
                                                .position(frame.pointer)
                                                .and_then(|point| super::tree::disclosure(world, state, target, point))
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
                                pointer::cross(world, state, stream.as_mut(), &routed, &pointer, hovering);

                                popup::tooltips(world, state, stream.as_mut(), entity, primary.bound(), modifiers, now);

                                pointer::report(world, state, stream.as_mut(), &routed, &primary);
                                if pointer::press(world, state, stream.as_mut(), &routed, &primary, covered) {
                                    focus_holder = Some(entity);
                                }
                                let extend = keyboard.edit_keys.extend;
                                pointer::hold(world, state, stream.as_mut(), &routed, &primary, extend);

                                let runtime_viewport = screen_camera_viewport_for_state(state, frame_context);
                                let dragged = drag::recognize(world, state, stream.as_mut(), &routed, gestures);
                                let menu = captures.menu_on(window, pointer.pointer, entity);
                                let clicked_node = {
                                    let mut select_host =
                                        window_menus.as_deref_mut().map(|menus| select::SelectMenuHost {
                                            menus,
                                            context: frame_context,
                                            runtime_viewport,
                                        });
                                    pointer::release(
                                        world,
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
                                    pointer::context_menu(
                                        world,
                                        state,
                                        stream.as_mut(),
                                        &routed,
                                        &primary,
                                        button,
                                        &mut presses,
                                    );
                                }
                                if active_osk_canvas == Some(entity)
                                    && let Some(node) = clicked_node
                                {
                                    let views = UIWorldViews::new(world);
                                    let view = views.tree(state);
                                    if let Some(owner) = controls::nearest_activatable_ancestor(view, node)
                                        && let Some(osk_key) = view.value(owner, "acacia-osk-key")
                                    {
                                        answer.osk_keys.push(osk_key.to_owned());
                                    }
                                }

                                let mut tapped_nodes = Vec::new();
                                let panned = {
                                    let mut select_host =
                                        window_menus.as_deref_mut().map(|menus| select::SelectMenuHost {
                                            menus,
                                            context: frame_context,
                                            runtime_viewport,
                                        });
                                    recognize_canvas_gestures(
                                        world,
                                        state,
                                        stream.as_mut(),
                                        &routed,
                                        gestures,
                                        Contacts {
                                            dragged,
                                            primary: pointer.pointer,
                                            captures,
                                        },
                                        &mut tapped_nodes,
                                        select_host.as_mut(),
                                    )
                                };
                                if active_osk_canvas == Some(entity) {
                                    let views = UIWorldViews::new(world);
                                    let view = views.tree(state);
                                    for node in tapped_nodes {
                                        if let Some(owner) = controls::nearest_activatable_ancestor(view, node)
                                            && let Some(osk_key) = view.value(owner, "acacia-osk-key")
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
                                        world,
                                        state,
                                        stream.as_mut(),
                                        &routed,
                                        &keys,
                                        now,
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
                                            world,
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
                                reduce::refresh_pseudo_states(
                                    world,
                                    state,
                                    hovered_node.or(host_hover).or(bar_owner),
                                    held_pressed,
                                );

                                scrolling.pan(world, state, panned, now);
                                let flushed = scroll::wheel::flush_pending(world, entity, state);
                                if !flushed.is_empty() {
                                    for (node, delta) in flushed {
                                        push_scroll(
                                            world,
                                            stream.as_mut(),
                                            entity,
                                            state,
                                            node,
                                            window,
                                            modifiers,
                                            delta,
                                        );
                                    }
                                }
                                answer.hover_stale |=
                                    scrolling.publish(world, state, stream.as_mut(), entity, window, modifiers);

                                if let Some(focused) = state.focused_node {
                                    let focused_purpose = {
                                        let views = UIWorldViews::new(world);
                                        let view = views.tree(state);
                                        (control_kind(view, focused) == Some(ControlKind::TextInput))
                                            .then(|| crate::text_edit::element_text_input_purpose(view, focused))
                                    };
                                    if let Some(purpose) = focused_purpose {
                                        if !answer.any_focused_input {
                                            answer.text_input_purpose = purpose;
                                        }
                                        answer.any_focused_input = true;
                                        answer.candidate_area = answer.candidate_area.or_else(|| {
                                            text_edit::candidate_area(
                                                world,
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

                                if !cursor_stated && let Some(bound) = primary.bound() {
                                    let (owns_pointer, cursor_request) =
                                        window::window_cursor_request(world, state, bound);
                                    answer.owns_pointer = owns_pointer;
                                    answer.cursor_request = cursor_request;
                                    cursor_stated = true;
                                }
                            });
                        }

                        let popup_closed_by_escape = popup::dismiss(
                            world,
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
                            if let Some(store) = world.get_resource::<UIDocumentStore>() {
                                let views = UIWorldViews::new(world);
                                for &entity in canvases {
                                    let Some(state) = store.get(entity) else {
                                        continue;
                                    };
                                    let view = views.tree(state);
                                    if let Some(focused) = state.focused_node
                                        && control_kind(view, focused) == Some(ControlKind::TextInput)
                                    {
                                        let runtime_viewport = screen_camera_viewport_for_state(state, frame_context);
                                        if !answer.any_focused_input {
                                            answer.text_input_purpose =
                                                crate::text_edit::element_text_input_purpose(view, focused);
                                        }
                                        answer.any_focused_input = true;
                                        answer.candidate_area = answer.candidate_area.or_else(|| {
                                            text_edit::candidate_area(
                                                world,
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
                        }
                        if takes_keys && keyboard.cancel && !field_escape_consumed && !popup_closed_by_escape {
                            answer.cancel_unconsumed = true;
                        }
                    });
                });
            });
        });
    });

    answer.focus_took = focus_holder;
    Some(answer)
}

struct StateGestureEnv<'a> {
    world: &'a World,
    state: &'a MountedUIInstance,
    nodes: OnceCell<HashMap<u32, Entity>>,
}

impl<'a> StateGestureEnv<'a> {
    fn new(world: &'a World, state: &'a MountedUIInstance) -> Self {
        Self {
            world,
            state,
            nodes: OnceCell::new(),
        }
    }

    fn resolve(&self, index: u32) -> Option<Entity> {
        let map = self.nodes.get_or_init(|| {
            let views = UIWorldViews::new(self.world);
            views
                .tree(self.state)
                .pre_order()
                .map(|entity| (entity.index(), entity))
                .collect()
        });
        map.get(&index).copied()
    }
}

impl SurfaceEnv for StateGestureEnv<'_> {
    fn accepts_input(&self, node: u32) -> bool {
        self.resolve(node)
            .is_some_and(|entity| node_accepts_input(self.world, self.state, entity))
    }

    fn common_ancestor(&self, a: u32, b: u32) -> u32 {
        let views = UIWorldViews::new(self.world);
        let view = views.tree(self.state);
        match (self.resolve(a), self.resolve(b)) {
            (Some(a), Some(b)) => reduce::lowest_common_ancestor(view, a, b)
                .unwrap_or_else(|| view.root())
                .index(),
            _ => view.root().index(),
        }
    }

    fn release_lands(&self, node: u32, position: [f32; 2]) -> bool {
        self.resolve(node)
            .is_some_and(|entity| release_lands(self.world, self.state, entity, position))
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
        world: &World,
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
                    world,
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

enum ResolvedGestureEvent {
    PinchStarted { pointers: [u64; 2] },
    PanStarted { pointer: u64 },
    Tap { tap: SurfaceTap, node: Entity },
}

#[allow(clippy::too_many_arguments)]
fn recognize_canvas_gestures(
    world: &mut World,
    state: &mut MountedUIInstance,
    mut stream: Option<&mut UIActionSink<'_>>,
    frame: &RoutedFrame<'_>,
    gestures: &mut GestureRecognizer,
    mut contacts_held: Contacts<'_>,
    tapped_nodes: &mut Vec<Entity>,
    mut select_host: Option<&mut select::SelectMenuHost<'_>>,
) -> scrolling::Panned {
    let dragged = contacts_held.dragged;
    let mut contacts = Vec::new();
    {
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        for pointer in frame.pointers {
            if matches!(pointer.pointer_type, UIPointerType::Mouse | UIPointerType::Ray) || pointer.down.is_none() {
                continue;
            }
            let Some(node) = frame
                .target(pointer.pointer)
                .filter(|&node| node_accepts_input(world, state, node))
            else {
                continue;
            };
            let permissions = resolve_touch_action(view, node);
            let disclosure = frame
                .position(pointer.pointer)
                .and_then(|point| super::tree::disclosure(world, state, node, point))
                .is_some();
            contacts.push(SurfaceContact {
                pointer: pointer.pointer.value(),
                kind: pointer_kind_to_feed(pointer.pointer_type),
                node: node.index(),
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

    let (events, panned) = {
        let env = StateGestureEnv::new(world, state);
        let output = gestures.recognize_surface(canvas_key(frame.canvas), &samples, &contacts, &env);
        let events: Vec<ResolvedGestureEvent> = output
            .events
            .into_iter()
            .filter_map(|event| match event {
                SurfaceGestureEvent::PinchStarted { pointers } => Some(ResolvedGestureEvent::PinchStarted { pointers }),
                SurfaceGestureEvent::PanStarted { pointer } => Some(ResolvedGestureEvent::PanStarted { pointer }),
                SurfaceGestureEvent::Tap(tap) => env
                    .resolve(tap.node)
                    .map(|node| ResolvedGestureEvent::Tap { tap, node }),
            })
            .collect();
        let panned = match output.panned {
            SurfacePanned::Nothing => scrolling::Panned::Nothing,
            SurfacePanned::Lifted => scrolling::Panned::Lifted,
            SurfacePanned::Resting => scrolling::Panned::Resting,
            SurfacePanned::Moved(node, travel) => match env.resolve(node) {
                Some(entity) => scrolling::Panned::Moved(entity, travel),
                None => scrolling::Panned::Nothing,
            },
        };
        (events, panned)
    };

    for event in events {
        match event {
            ResolvedGestureEvent::PinchStarted { pointers } => {
                let ids = [UIPointerId::new(pointers[0]), UIPointerId::new(pointers[1])];
                contacts_held.take_over(world, state, stream.as_deref_mut(), frame, &ids);
            }
            ResolvedGestureEvent::PanStarted { pointer } => {
                contacts_held.take_over(world, state, stream.as_deref_mut(), frame, &[UIPointerId::new(pointer)]);
            }
            ResolvedGestureEvent::Tap { tap, node } => {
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
                    world,
                    state,
                    stream.as_deref_mut(),
                    frame.canvas,
                    UIActionSource::new(world, state, node),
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
                    super::default_action::hold_activation(
                        world,
                        state,
                        event,
                        frame.modifiers,
                        node,
                        Some(activation),
                    );
                } else if invoke_pointer(
                    world,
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
                pointer::double_click(world, state, stream.as_deref_mut(), frame, node, facts);
            }
        }
    }
    panned
}

fn resolve_touch_action(view: UITreeView<'_, '_>, node: Entity) -> acacia_ui_style::TouchActionPermissions {
    let mut permissions = acacia_ui_style::TouchActionPermissions::ALL;
    let mut current = Some(node);
    while let Some(index) = current {
        permissions = permissions.intersect(view.style(index).touch_action.permissions());
        current = view.parent(index);
    }
    permissions
}
