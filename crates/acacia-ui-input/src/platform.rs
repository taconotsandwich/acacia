//! What a platform accessibility client asks of a document, carried out.
//!
//! A screen reader moves focus, invokes a control, sets a number and replaces
//! text. Those are the changes a pointer and a keyboard already make, so they
//! run through the same reducers and publish the same actions: there is no way
//! in here to change a document that an ordinary interaction cannot.
//!
//! A client may only act on what it was told. A request names a node by the
//! identity the last published tree gave it, so a request that arrives after
//! the element it named is gone does nothing rather than landing on whatever
//! took its place.

use acacia_core::Entity;
use acacia_text::TextAffinity;
use acacia_ui_api::{UIActionModifiers, UIElementId};
use acacia_window::{WindowAccessibility, WindowAccessibilityAction, WindowAccessibilityRequest};

use super::publish::{activate_without_pointer, clicks_when_activated, push_number_changed, push_number_input};
use super::reduce;
use super::*;

/// Carry out everything the platform asked since the last frame.
///
/// It runs with the input pass, before the pointer and the keyboard: what a
/// client asked for happened while the previous frame was on screen.
pub fn ui_accessibility_action_system(world: &mut World) {
    let asked = {
        let Some(mut accessibility) = world.resources().borrow_mut::<WindowAccessibility>() else {
            return;
        };
        if !accessibility.has_actions() {
            return;
        }
        accessibility.take_actions()
    };

    apply_requests(world, asked);
    super::ui_event_dispatch_system(world);
}

fn apply_requests(world: &mut World, asked: Vec<WindowAccessibilityAction>) {
    if !world.resources().contains::<UIDocumentStore>() {
        return;
    }
    let frame_context = (*ui_frame_context(world)).clone();
    with_optional_resource::<acacia_events::EngineEventQueue, _>(world, |world, queue| {
        let mut stream = queue.map(acacia_ui_mount::action_events::UIActionSink::new);
        with_optional_resource::<acacia_window::WindowMenus, _>(world, |world, mut window_menus| {
            for action in asked {
                let (entity, node, resolved_selection) = {
                    let Some(store) = world.get_resource::<UIDocumentStore>() else {
                        return;
                    };
                    let osk = world.get_resource::<super::osk::UIOnScreenKeyboard>();
                    let Some((entity, element_id, node)) = addressed(world, &store, &action) else {
                        continue;
                    };
                    let resolved_selection = match &action.request {
                        WindowAccessibilityRequest::SetTextSelection(selection) => {
                            let Some(anchor) =
                                acacia_ui_mount::systems::accessibility::resolve_accessibility_text_position(
                                    &store,
                                    element_id,
                                    selection.anchor,
                                )
                            else {
                                continue;
                            };
                            let Some(focus) =
                                acacia_ui_mount::systems::accessibility::resolve_accessibility_text_position(
                                    &store,
                                    element_id,
                                    selection.focus,
                                )
                            else {
                                continue;
                            };
                            Some((anchor, focus))
                        }
                        _ => None,
                    };
                    if navigate::canvas_covered(world, &store, osk.as_deref(), entity) {
                        continue;
                    }
                    (entity, node, resolved_selection)
                };
                UIDocumentStore::with_instance_mut(world, entity, |world, state| {
                    let runtime_viewport = screen_camera_viewport_for_state(state, &frame_context);
                    let mut select_host = window_menus.as_deref_mut().map(|menus| select::SelectMenuHost {
                        menus,
                        context: &frame_context,
                        runtime_viewport,
                    });
                    apply(
                        world,
                        state,
                        stream.as_mut(),
                        entity,
                        node,
                        action.request,
                        resolved_selection,
                        select_host.as_mut(),
                    );
                });
            }
        });
    });
}

/// The canvas, element handle and node one request names, or nothing when it
/// names an element that is no longer published or whose generation has retired.
fn addressed(
    world: &World,
    store: &UIDocumentStore,
    action: &WindowAccessibilityAction,
) -> Option<(Entity, UIElementId, Entity)> {
    let (entity, id) = acacia_ui_mount::systems::accessibility::resolve_accessibility_node(store, action.target)?;
    let state = store.get(entity)?;
    if state.target_window != action.window {
        return None;
    }
    let node = state.resolve(world, id).ok()?;
    state.semantics().get(id).map(|_| (entity, id, node))
}

/// Carry out one request on an element exposed to assistive technology.
#[allow(clippy::too_many_arguments)]
fn apply(
    world: &mut World,
    state: &mut MountedUIInstance,
    mut stream: Option<&mut UIActionSink<'_>>,
    entity: Entity,
    node: Entity,
    request: WindowAccessibilityRequest,
    resolved_selection: Option<((usize, TextAffinity), (usize, TextAffinity))>,
    select_host: Option<&mut select::SelectMenuHost<'_>>,
) {
    let blocked = {
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        is_within_disabled_control(view, node)
            || acacia_ui_mount::systems::inert::is_inert(view, node)
            || focus::active_trap(view)
                .is_some_and(|trap| view.is_open_popup(trap) && !focus::contains(view, trap, node))
    };
    if blocked {
        return;
    }
    let window = state.target_window;
    let modifiers = UIActionModifiers::EMPTY;
    match request {
        WindowAccessibilityRequest::Focus => {
            let (target, may_take) = {
                let views = UIWorldViews::new(world);
                let view = views.tree(state);
                let target = focus_target(view, node);
                (target, focus::may_take(view, target))
            };
            // A modal scope keeps focus wherever the ask came from.
            if !may_take {
                return;
            }
            if let Some(previous) = seat_focus(world, state, target, focus::UIFocusModality::Programmatic) {
                let mut stream = stream;
                focus::flush_field_commit(world, state, stream.as_deref_mut(), entity, window, modifiers);
                push_focus_change(
                    world,
                    state,
                    stream,
                    entity,
                    window,
                    modifiers,
                    previous.map(|node| UIActionSource::new(world, state, node)),
                    target.map(|node| UIActionSource::new(world, state, node)),
                );
            }
        }
        WindowAccessibilityRequest::Invoke => {
            // An invoke is a click, as a browser makes one for assistive
            // technology: a listener of that click can cancel what it does.
            let click = {
                let views = UIWorldViews::new(world);
                clicks_when_activated(views.tree(state), node)
            };
            activate_without_pointer(
                world,
                state,
                stream,
                entity,
                window,
                modifiers,
                node,
                click,
                select_host,
            );
        }
        WindowAccessibilityRequest::SetValue(value) => {
            let Some(control) = ({
                let views = UIWorldViews::new(world);
                let view = views.tree(state);
                let Some(control) = nearest_interactive_control(view, node) else {
                    return;
                };
                let field = controls::field_variant::is_numeric(view, control);
                if (!matches!(
                    control_kind(view, control),
                    Some(ControlKind::Slider | ControlKind::SplitView)
                ) && !field)
                    || (field && controls::text_field_policy(world, state, control).read_only)
                {
                    return;
                }
                Some(control)
            }) else {
                return;
            };
            let value = value.clamp(f64::from(f32::MIN), f64::from(f32::MAX)) as f32;
            if let Some(value) = controls::set_control_value(world, state, control, value) {
                let mut stream = stream;
                let source = UIActionSource::new(world, state, control);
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
                push_number_changed(world, state, stream, entity, source, window, modifiers, value);
                field_edit::sync_committed_baseline(world, state, control);
            }
        }
        WindowAccessibilityRequest::SetText(text) => {
            let Some(control) = ({
                let views = UIWorldViews::new(world);
                let view = views.tree(state);
                nearest_interactive_control(view, node)
                    .filter(|&control| control_kind(view, control) == Some(ControlKind::TextInput))
            }) else {
                return;
            };
            let Some(written) = reduce::replace_text(world, state, control, &text) else {
                return;
            };
            field_edit::sync_committed_baseline(world, state, control);
            let Some(stream) = stream else {
                return;
            };
            let source = UIActionSource::new(world, state, control);
            push_text_input(
                world,
                state,
                stream,
                entity,
                source.clone(),
                window,
                modifiers,
                &written,
            );
            push_text_changed(world, state, stream, entity, source, window, modifiers, &written);
        }
        WindowAccessibilityRequest::SetTextSelection(_) => {
            let Some((control, is_password)) = ({
                let views = UIWorldViews::new(world);
                let view = views.tree(state);
                nearest_interactive_control(view, node)
                    .filter(|&control| control_kind(view, control) == Some(ControlKind::TextInput))
                    .map(|control| (control, controls::field_variant::is_password(view, control)))
            }) else {
                return;
            };
            let Some((mut anchor, mut focus)) = resolved_selection else {
                return;
            };
            if is_password {
                let raw = state.direct_text_content(world, control).unwrap_or_default();
                anchor.0 = acacia_text::unmasked_offset(&raw, anchor.0);
                focus.0 = acacia_text::unmasked_offset(&raw, focus.0);
            }
            reduce::set_text_selection(world, state, control, anchor, focus);
            acacia_ui_mount::systems::selection_actions::flush(world, state, stream, entity, modifiers);
        }
        WindowAccessibilityRequest::ReplaceSelectedText(text) => {
            let Some((control, number_before)) = ({
                let views = UIWorldViews::new(world);
                let view = views.tree(state);
                nearest_interactive_control(view, node)
                    .filter(|&control| control_kind(view, control) == Some(ControlKind::TextInput))
                    .map(|control| {
                        let before = controls::field_variant::is_numeric(view, control)
                            .then(|| controls::control_value(view, control));
                        (control, before)
                    })
            }) else {
                return;
            };
            let Some(written) = reduce::replace_selected_text(world, state, control, &text) else {
                return;
            };
            if let Some(stream) = stream.as_deref_mut() {
                push_text_input(
                    world,
                    state,
                    stream,
                    entity,
                    UIActionSource::new(world, state, control),
                    window,
                    modifiers,
                    &written,
                );
            }
            if let Some(before) = number_before {
                let after = {
                    let views = UIWorldViews::new(world);
                    controls::control_value(views.tree(state), control)
                };
                if before != after {
                    push_number_input(
                        world,
                        state,
                        stream,
                        entity,
                        UIActionSource::new(world, state, control),
                        window,
                        modifiers,
                        after,
                    );
                }
            }
        }
    }
}
