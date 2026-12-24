use acacia_input::Input;
use acacia_input::engine::InputState;
use acacia_input::ui_bridge::UIWindowContextClaim;
use acacia_input_core::cursor::CursorRequest;
use acacia_input_core::pointer::PointerCapabilities;
use acacia_input_core::raw::TextInputPurpose;
use acacia_ui_mount::{UITextEditCommand, UITextEditQueue};

use super::frame_builder::{FallbackUIInputState, build_window_frames};
use super::routing::route_window;
use super::*;

/// Ensures `Input` has the default `"UI"` action map installed before
/// `input_poll` runs. Scheduled by `UIPlugin` in `WINDOW_INPUT_FEED_SET`.
pub fn ensure_ui_actions_enabled(world: &mut World) {
    if let Some(input) = world.get_resource_mut::<Input>() {
        InputState::of_mut(input).enable_ui_actions();
    }
}

/// Routes every window's frame from [`WindowFramesFeed`](acacia_input_core::window_feed::WindowFramesFeed)
/// and [`Input`] through the canvases mounted on it, applies context
/// claims and cursor ownership directly onto [`Input`], and runs UI
/// accessibility requests.
pub fn ui_input_system(world: &mut World) {
    acacia_ui_mount::systems::selection_actions::flush_world(world);
    if world.get_resource::<UIPointerCapture>().is_none() {
        world.insert_resource(UIPointerCapture::new());
    }
    if world.get_resource::<window::UICursorPictures>().is_none() {
        world.insert_resource(window::UICursorPictures::default());
    }
    if world.get_resource::<window::UIReportedCursors>().is_none() {
        world.insert_resource(window::UIReportedCursors::default());
    }
    if world.get_resource::<Input>().is_none() && world.get_resource::<FallbackUIInputState>().is_none() {
        world.insert_resource(FallbackUIInputState::default());
    }
    capture::release_stale(world);
    focus::settle::settle(world);
    select::poll_native_results(world);
    ui_event_dispatch_system(world);

    flush_forgotten_gesture_nodes(world);
    let frames = build_window_frames(world);
    let pending_text_edits: Vec<(WindowId, UITextEditCommand)> = world
        .get_resource_mut::<UITextEditQueue>()
        .map(|queue| queue.drain().collect())
        .unwrap_or_default();

    let order = acacia_ui_mount::systems::mount::routing_order(world);
    let mut answers: Vec<WindowAnswer> = Vec::new();
    for (window, canvases) in &order {
        let Some(frame) = frames.iter().find(|frame| frame.window == window.0) else {
            continue;
        };
        if let Some(answer) = route_window(world, *window, canvases, frame) {
            answers.push(answer);
        }
    }

    let took: Vec<(WindowId, acacia_core::Entity)> = answers
        .iter()
        .filter_map(|answer| Some((answer.window, answer.focus_took?)))
        .collect();
    focus::settle::settle_owners(world, &order, &took);

    let mut topology_changed = false;
    for answer in &answers {
        for key in &answer.osk_keys {
            osk::invoke_key(world, answer.window, key);
            topology_changed = true;
        }
        if answer.cancel_unconsumed && osk::cancel_active(world, answer.window) {
            topology_changed = true;
        }
    }
    for answer in &answers {
        if let Some((target_canvas, target_element, purpose)) = answer.osk_open {
            osk::open_for_field(world, answer.window, target_canvas, target_element, purpose);
            topology_changed = true;
        }
    }
    topology_changed |= osk::follow_game_text_input(world);
    let order = if topology_changed {
        acacia_ui_mount::systems::mount::routing_order(world)
    } else {
        order
    };
    if !pending_text_edits.is_empty() {
        apply_pending_text_edits(world, &order, &pending_text_edits);
    }

    let still_held: Vec<(WindowId, &[UIPointerId])> = answers
        .iter()
        .map(|answer| (answer.window, answer.held.as_slice()))
        .collect();
    capture::release_spent(world, &still_held);

    if answers.iter().any(|answer| answer.hover_stale)
        && let Some(demand) = world.get_resource::<acacia_app::FrameDemand>()
    {
        demand.request_frame();
    }

    let active_windows: Vec<WindowId> = order.iter().map(|(window, _)| *window).collect();
    if let Some(cursors) = world.get_resource_mut::<window::UIReportedCursors>() {
        cursors.retain_windows(&active_windows);
        for answer in &answers {
            cursors.set(answer.window, answer.owns_pointer, answer.cursor_request.clone());
        }
    }

    for answer in &answers {
        text_edit::sync_window_text_input(
            world,
            answer.window,
            answer.any_focused_input,
            answer.candidate_area,
            answer.text_input_purpose,
        );
    }

    let claims = build_window_claims(world, &order);
    apply_claims_and_cursors(world, &claims);

    // After routing, so an activation's dialog is asked for in its own frame.
    file::serve_dialogs(world);
    request_tooltip_frame(world, world.get_resource::<acacia_app::Time>().as_deref());
    acacia_ui_mount::systems::selection_actions::flush_world(world);
    ui_event_dispatch_system(world);
}

/// Refreshes [`UIWindowContextClaim`] context claims (focus, text input, modal
/// state) after `Update`/`LateUpdate` layout, popups, or script focus updates,
/// while preserving each window's settled hover cursor request.
pub fn publish_ui_context_claims(world: &mut World) {
    flush_forgotten_gesture_nodes(world);
    let order = acacia_ui_mount::systems::mount::routing_order(world);
    let claims = build_window_claims(world, &order);
    apply_claims_and_cursors(world, &claims);
}

fn flush_forgotten_gesture_nodes(world: &mut World) {
    let mut forgotten: Vec<(u64, Vec<u32>)> = Vec::new();
    if let Some(store) = world.get_resource_mut::<UIDocumentStore>() {
        for (&entity, state) in store.iter_mut() {
            if !state.forgotten_gesture_nodes.is_empty() {
                let nodes = std::mem::take(&mut state.forgotten_gesture_nodes)
                    .into_iter()
                    .map(Entity::index)
                    .collect();
                forgotten.push((canvas_key(entity), nodes));
            }
        }
    }
    if forgotten.is_empty() {
        return;
    }
    if let Some(input) = world.get_resource::<Input>() {
        if let Ok(mut rec) = InputState::of(&input).gestures.lock() {
            for (key, nodes) in forgotten {
                rec.forget_nodes(key, &nodes);
            }
        }
    } else if let Some(fallback) = world.get_resource_mut::<FallbackUIInputState>() {
        for (key, nodes) in forgotten {
            fallback.gestures.forget_nodes(key, &nodes);
        }
    }
}

fn apply_claims_and_cursors(world: &mut World, claims: &[UIWindowContextClaim]) {
    let custom_images = world
        .get_resource::<PointerCapabilities>()
        .is_some_and(|caps| caps.custom_images);
    let Some(mut input) = world.remove_resource::<Input>() else {
        return;
    };
    let state = InputState::of_mut(&mut input);
    state.apply_ui_context_claims(claims);
    if let Some(cursor) = world.get_resource_mut::<acacia_input::CursorState>() {
        state.resolve_window_cursors(cursor, custom_images);
    }
    world.insert_resource(input);
}

pub(crate) fn build_window_claims(world: &World, order: &[(WindowId, Vec<Entity>)]) -> Vec<UIWindowContextClaim> {
    let Some(store) = world.get_resource::<UIDocumentStore>() else {
        return Vec::new();
    };
    let views = UIWorldViews::new(world);
    let cursors = world.get_resource::<window::UIReportedCursors>();
    let osk_res = world.get_resource::<osk::UIOnScreenKeyboard>();
    order
        .iter()
        .map(|(window, canvases)| {
            let popups = popup::stack(world, &store, canvases);
            let modal_active = popups.has_modal() || osk_res.as_deref().is_some_and(|o| o.is_open_on(*window));
            let answering = navigate::answering_canvas(world, &store, osk_res.as_deref(), canvases)
                .and_then(|canvas| store.get(canvas));
            let focused = answering.is_some_and(|state| {
                state
                    .focused_node
                    .is_some_and(|node| focus::is_focusable(views.tree(state), node))
            });
            let text_input_claimed = store.canvases_iter_for(canvases).any(|state| {
                let view = views.tree(state);
                state.focused_node.is_some_and(|focused| {
                    control_kind(view, focused) == Some(ControlKind::TextInput) && !view.is_disabled(focused)
                })
            });
            let (claims_all_keys, claimed_keys) = focused_key_claims(world, answering);
            let (owns_pointer, cursor_request) = cursors.as_deref().map_or((false, None), |map| map.get(*window));
            UIWindowContextClaim {
                window: window.0,
                focused,
                modal_active,
                text_input_claimed,
                claims_all_keys,
                claimed_keys,
                owns_pointer,
                cursor_request,
                osk_types_for_game: osk_res.as_deref().is_some_and(|osk| osk.types_for_game(*window)),
            }
        })
        .collect()
}

trait StoreCanvasesExt {
    fn canvases_iter_for<'a>(&'a self, canvases: &'a [Entity]) -> impl Iterator<Item = &'a MountedUIInstance>;
}

impl StoreCanvasesExt for UIDocumentStore {
    fn canvases_iter_for<'a>(&'a self, canvases: &'a [Entity]) -> impl Iterator<Item = &'a MountedUIInstance> {
        canvases.iter().filter_map(|&entity| self.get(entity))
    }
}

fn apply_pending_text_edits(
    world: &mut World,
    order: &[(WindowId, Vec<Entity>)],
    edits: &[(WindowId, UITextEditCommand)],
) {
    if !world.resources().contains::<UIDocumentStore>() {
        return;
    }
    with_optional_resource::<acacia_events::EngineEventQueue, _>(world, |world, queue| {
        let mut stream = queue.map(acacia_ui_mount::action_events::UIActionSink::new);
        with_optional_resource::<acacia_window::WindowInputFrames, _>(world, |world, mut input_frames| {
            with_optional_resource::<acacia_window::WindowCommands, _>(world, |world, mut window_commands| {
                for &(window_id, command) in edits {
                    let Some((window, canvases)) = order.iter().find(|(window, _)| *window == window_id) else {
                        continue;
                    };
                    let target = {
                        let Some(store) = world.get_resource::<UIDocumentStore>() else {
                            return;
                        };
                        let views = UIWorldViews::new(world);
                        canvases.iter().copied().find_map(|canvas| {
                            let state = store.get(canvas)?;
                            let focused = state.focused_node?;
                            let view = views.tree(state);
                            (control_kind(view, focused) == Some(ControlKind::TextInput) && !view.is_disabled(focused))
                                .then_some((canvas, focused))
                        })
                    };
                    let Some((canvas, focused)) = target else {
                        continue;
                    };
                    UIDocumentStore::with_instance_mut(world, canvas, |world, state| {
                        field_input::menu_edit(
                            world,
                            state,
                            focused,
                            command,
                            stream.as_mut(),
                            (canvas, *window),
                            input_frames.as_deref_mut(),
                            window_commands.as_deref_mut(),
                        );
                    });
                }
            });
        });
    });
}

fn focused_key_claims(world: &World, answering: Option<&MountedUIInstance>) -> (bool, Vec<String>) {
    let Some(state) = answering else {
        return (false, Vec::new());
    };
    let views = UIWorldViews::new(world);
    let view = views.tree(state);
    let Some(focused) = state.focused_node.filter(|&node| focus::is_focusable(view, node)) else {
        return (false, Vec::new());
    };
    let Some(raw) = view.value(focused, "acacia-key-claims") else {
        return (false, Vec::new());
    };
    let mut all = false;
    let mut keys = Vec::new();
    for token in raw.split_ascii_whitespace() {
        if token == "*" {
            all = true;
        } else {
            keys.push(token.to_owned());
        }
    }
    (all, keys)
}

/// Ask for the frame the earliest waiting tooltip opens on.
fn request_tooltip_frame(world: &World, time: Option<&acacia_app::Time>) {
    let wait = world.get_resource::<UIDocumentStore>().and_then(|store| {
        store
            .iter()
            .filter_map(|(_, state)| {
                let scale = acacia_ui_mount::systems::active_clock_scale(time, state.clock)?;
                let now = acacia_ui_mount::systems::clock_time_secs(time, state.clock);
                popup::tooltip_wait(world, state, now).map(|delay| delay / f64::from(scale))
            })
            .reduce(f64::min)
    });
    let Some(wait) = wait.and_then(|wait| std::time::Duration::try_from_secs_f64(wait).ok()) else {
        return;
    };
    if let Some(demand) = world.get_resource::<acacia_app::FrameDemand>() {
        demand.request_frame_after(wait);
    }
}

/// What one window's routing pass leaves for that window to be told.
pub(super) struct WindowAnswer {
    pub(super) window: WindowId,
    pub(super) held: Vec<UIPointerId>,
    pub(super) any_focused_input: bool,
    pub(super) candidate_area: Option<acacia_core::Rect>,
    pub(super) owns_pointer: bool,
    pub(super) cursor_request: Option<CursorRequest>,
    pub(super) focus_took: Option<Entity>,
    pub(super) hover_stale: bool,
    pub(super) text_input_purpose: TextInputPurpose,
    pub(super) cancel_unconsumed: bool,
    pub(super) osk_keys: Vec<String>,
    pub(super) osk_open: Option<(Entity, Entity, TextInputPurpose)>,
}
