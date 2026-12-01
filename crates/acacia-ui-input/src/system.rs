use super::routing::route_window;
use super::*;

/// Routes every window's frame from [`UiInputPort`] through the canvases
/// mounted on it, publishes context & cursor ownership reports back onto
/// [`UiInputPort`], and runs UI accessibility requests.
pub fn ui_input_system(world: &mut World) {
    acacia_ui_mount::systems::selection_actions::flush_world(world);
    if world.get_resource::<UiPointerCapture>().is_none() {
        world.insert_resource(UiPointerCapture::new());
    }
    if world.get_resource::<window::UiCursorPictures>().is_none() {
        world.insert_resource(window::UiCursorPictures::default());
    }
    if world.get_resource::<window::UiReportedCursors>().is_none() {
        world.insert_resource(window::UiReportedCursors::default());
    }
    capture::release_stale(world);
    focus::settle::settle(world);

    let mut port = world.remove_resource::<UiInputPort>().unwrap_or_default();
    if let Some(store) = world.get_resource_mut::<UiDocumentStore>() {
        for (&entity, state) in store.iter_mut() {
            if !state.forgotten_gesture_nodes.is_empty() {
                let forgotten = std::mem::take(&mut state.forgotten_gesture_nodes);
                port.queue_forget_nodes(canvas_key(entity), forgotten);
            }
        }
    }
    port.flush_forgotten_nodes();
    let frames = std::mem::take(&mut port.frames);

    let frame_context = ui_frame_context(world);
    let order = acacia_ui_mount::systems::mount::routing_order(world);
    let mut answers: Vec<WindowAnswer> = Vec::new();
    {
        let time = world.get_resource::<acacia_app::Time>();
        for (window, canvases) in &order {
            let Some(frame) = frames.iter().find(|frame| frame.window == window.0) else {
                continue;
            };
            if let Some(answer) = route_window(
                world,
                &frame_context,
                *window,
                canvases,
                time.as_deref(),
                frame,
                &mut port,
            ) {
                answers.push(answer);
            }
        }
    }
    drop(frame_context);

    let took: Vec<(WindowId, acacia_core::Entity)> = answers
        .iter()
        .filter_map(|answer| Some((answer.window, answer.focus_took?)))
        .collect();
    focus::settle::settle_owners(world, &order, &took);

    let still_held: Vec<(WindowId, &[UiPointerId])> = answers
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
    if let Some(cursors) = world.get_resource_mut::<window::UiReportedCursors>() {
        cursors.retain_windows(&active_windows);
        for answer in &answers {
            cursors.set(answer.window, answer.owns_pointer, answer.cursor_request.clone());
        }
    }

    for answer in &answers {
        text_edit::sync_window_text_input(world, answer.window, answer.any_focused_input, answer.candidate_area);
    }

    let reports = build_window_reports(world, &order);
    port.submit_reports(reports);
    world.insert_resource(port);

    request_tooltip_frame(world, world.get_resource::<acacia_app::Time>().as_deref());
    acacia_ui_mount::systems::selection_actions::flush_world(world);
}

/// Refreshes [`UiWindowReport`] context claims (focus, text input, modal state)
/// after `Update`/`LateUpdate` layout, popups, or script focus updates, while
/// preserving each window's settled hover cursor request.
pub fn publish_ui_context_claims(world: &mut World) {
    let order = acacia_ui_mount::systems::mount::routing_order(world);
    let reports = build_window_reports(world, &order);
    if let Some(port) = world.get_resource_mut::<UiInputPort>() {
        port.submit_reports(reports);
    }
}

fn build_window_reports(world: &World, order: &[(WindowId, Vec<acacia_core::Entity>)]) -> Vec<UiWindowReport> {
    let Some(store) = world.get_resource::<UiDocumentStore>() else {
        return Vec::new();
    };
    let cursors = world.get_resource::<window::UiReportedCursors>();
    order
        .iter()
        .map(|(window, canvases)| {
            let popups = popup::stack(&store, canvases);
            let modal_active = popups.has_modal();
            let answering = navigate::answering_canvas(&store, canvases).and_then(|canvas| store.get(canvas));
            let focused = answering.is_some_and(|state| {
                state
                    .focused_node
                    .is_some_and(|node| focus::is_focusable(state.view(), node))
            });
            let text_input_claimed = store.canvases_iter_for(canvases).any(|state| {
                state.focused_node.is_some_and(|focused| {
                    control_kind(state.view(), focused) == Some(ControlKind::TextInput) && !state.is_disabled(focused)
                })
            });
            let (claims_all_keys, claimed_keys) = focused_key_claims(answering);
            let (owns_pointer, cursor_request) = cursors.as_deref().map_or((false, None), |map| map.get(*window));
            UiWindowReport {
                window: window.0,
                focused,
                modal_active,
                text_input_claimed,
                claims_all_keys,
                claimed_keys,
                owns_pointer,
                cursor_request,
            }
        })
        .collect()
}

trait StoreCanvasesExt {
    fn canvases_iter_for<'a>(
        &'a self,
        canvases: &'a [acacia_core::Entity],
    ) -> impl Iterator<Item = &'a MountedUiInstance>;
}

impl StoreCanvasesExt for UiDocumentStore {
    fn canvases_iter_for<'a>(
        &'a self,
        canvases: &'a [acacia_core::Entity],
    ) -> impl Iterator<Item = &'a MountedUiInstance> {
        canvases.iter().filter_map(|&entity| self.get(entity))
    }
}

fn focused_key_claims(answering: Option<&MountedUiInstance>) -> (bool, Vec<String>) {
    let Some(state) = answering else {
        return (false, Vec::new());
    };
    let view = state.view();
    let Some(focused) = state.focused_node.filter(|&node| focus::is_focusable(view, node)) else {
        return (false, Vec::new());
    };
    let Some(raw) = view.value(focused, "key-claims") else {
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
    let wait = world.get_resource::<UiDocumentStore>().and_then(|store| {
        store
            .iter()
            .filter_map(|(_, state)| {
                let scale = acacia_ui_mount::systems::active_clock_scale(time, state.clock)?;
                let now = acacia_ui_mount::systems::clock_time_secs(time, state.clock);
                popup::tooltip_wait(state, now).map(|delay| delay / f64::from(scale))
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
    pub(super) held: Vec<UiPointerId>,
    pub(super) any_focused_input: bool,
    pub(super) candidate_area: Option<acacia_core::Rect>,
    pub(super) owns_pointer: bool,
    pub(super) cursor_request: Option<UiCursorRequest>,
    pub(super) focus_took: Option<acacia_core::Entity>,
    pub(super) hover_stale: bool,
}
