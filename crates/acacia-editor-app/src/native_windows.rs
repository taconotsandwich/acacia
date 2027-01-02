use acacia_ui_mount::engine::UICanvasDocumentHandle;
use std::collections::BTreeMap;

use acacia_app::{App, FrameDemand, SortLayer, SortOrder};
use acacia_core::{Entity, Resource, Vector2, WindowId};
use acacia_ecs::{Phase, World};
use acacia_editor::dock::controller::{DockLeaf, DockTab, DockWindow};
use acacia_editor_host::{dock_windows::DockSnapshot, session_thread::SessionHandle};
use acacia_editor_ui::dock::{DockAction, DockFrame, EditorDock};
use acacia_script_fields::PendingScriptFields;
use acacia_ui_mount::{UICanvas, UIDocumentStore};
use acacia_window::engine::{LogicalSizes, physical_size, track_logical_sizes};
use acacia_window::{PRIMARY_WINDOW_ID, WindowCloseRequests, WindowCommands, WindowDescriptor, Windows};

mod actions;
mod drag;
mod presentation;
mod sync_session;
#[cfg(test)]
#[path = "tests/native_windows/mod.rs"]
mod tests;

struct FloatingWindow {
    panel: String,
    canvas: Entity,
    confirmed: bool,
    sizes: LogicalSizes,
}

#[derive(Default)]
struct DockWindows {
    floating: BTreeMap<WindowId, FloatingWindow>,
    previous: Option<DockSnapshot>,
    /// What the last sync read, once it left nothing to retry.
    synced: Option<u64>,
    pending: Option<PendingSync>,
}
impl Resource for DockWindows {}

struct PendingSync {
    inputs: u64,
    reply: std::sync::Mutex<std::sync::mpsc::Receiver<sync_session::DockProjection>>,
}

pub fn install(app: &mut App) {
    if app.world.get_resource::<WindowCloseRequests>().is_none() {
        app.add_resource(WindowCloseRequests::default());
    }
    app.add_resource(EditorDock::default());
    app.add_resource(DockWindows::default());
    app.add_exclusive_system(Phase::LateUpdate, sync);
}

fn sync(world: &mut World) {
    let handle = world.resource::<SessionHandle>().clone();
    let mut state = std::mem::take(&mut *world.resource_mut::<DockWindows>());
    if let Some(mut pending) = state.pending.take() {
        let result = pending
            .reply
            .get_mut()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .try_recv();
        match result {
            Ok(result) => {
                apply_projection(world, &mut state, pending.inputs, result);
                // Native creation commands run after this update. The next
                // update may confirm them and collect input that arrived meanwhile.
                world.resource::<FrameDemand>().request_frame();
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => state.pending = Some(pending),
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                state.synced = Some(handle.dock_revision());
            }
        }
        *world.resource_mut::<DockWindows>() = state;
        return;
    }
    if handle.submitting() {
        *world.resource_mut::<DockWindows>() = state;
        return;
    }
    let requests = std::mem::take(&mut world.resource_mut::<EditorDock>().requests);
    let bounds = world.resource::<EditorDock>().bounds.clone();
    let windows = world.resource::<Windows>().states.clone();
    let mut native_closes = Vec::new();
    for (id, floating) in &state.floating {
        if world.resource_mut::<WindowCloseRequests>().take(*id) {
            native_closes.push(floating.panel.clone());
        }
    }
    let main_size = windows
        .get(&PRIMARY_WINDOW_ID)
        .map(|window| {
            let scale = window.scale_factor as f32;
            [window.width as f32 / scale, window.height as f32 / scale]
        })
        .unwrap_or_default();
    let closed: Vec<_> = state
        .floating
        .iter()
        .filter(|(id, _)| !windows.contains_key(id))
        .map(|(id, floating)| (*id, floating.panel.clone(), floating.confirmed))
        .collect();
    for (id, _, _) in &closed {
        world.resource_mut::<WindowCloseRequests>().forget(*id);
        if let Some(floating) = state.floating.remove(id) {
            world.despawn(floating.canvas);
        }
        world.resource_mut::<EditorDock>().bounds.remove(&id.value());
    }
    for floating in state.floating.values_mut() {
        floating.confirmed = true;
    }
    // Read before the round trip: a dock change made after this raises the
    // revision again and is synced on the frame that follows.
    let inputs = handle.dock_revision();
    // The UI solves size-only changes from the published tree. The session
    // needs current bounds only when it handles a dock mutation or a drag.
    if requests.is_empty() && closed.is_empty() && native_closes.is_empty() && state.synced.as_ref() == Some(&inputs) {
        *world.resource_mut::<DockWindows>() = state;
        return;
    }
    let owners: BTreeMap<_, _> = state
        .floating
        .iter()
        .map(|(id, floating)| (id.value(), DockWindow::Floating(floating.panel.clone())))
        .chain([(0, DockWindow::Main)])
        .collect();
    let previous = state.previous.take();
    let input = sync_session::SyncInput {
        previous,
        closed,
        native_closes,
        bounds,
        owners,
        windows,
        requests,
        main_size,
    };
    state.pending = handle
        .request_services(
            move |services| input.project(services),
            world.resource::<FrameDemand>().waker(),
        )
        .map(|reply| PendingSync {
            inputs,
            reply: std::sync::Mutex::new(reply),
        });
    if state.pending.is_none() {
        // A closed session cannot service a retry. Its completion wake must
        // not turn an idle frontend into an endless request loop.
        state.synced = Some(inputs);
    }
    *world.resource_mut::<DockWindows>() = state;
}

fn apply_projection(world: &mut World, state: &mut DockWindows, inputs: u64, result: sync_session::DockProjection) {
    let sync_session::DockProjection {
        snapshot,
        tree,
        main_min_sizes,
        main,
        floating,
    } = result;
    state.previous = Some(snapshot);
    let removed: Vec<_> = state
        .floating
        .iter()
        .filter(|(_, window)| !floating.iter().any(|info| info.panel == window.panel))
        .map(|(id, _)| *id)
        .collect();
    for id in removed {
        let window = state.floating.remove(&id).unwrap();
        world.despawn(window.canvas);
        world.resource_mut::<WindowCloseRequests>().forget(id);
        world.resource_mut::<WindowCommands>().request_close_for(id);
        world.resource_mut::<EditorDock>().bounds.remove(&id.value());
    }
    for info in &floating {
        if state.floating.values().any(|window| window.panel == info.panel) {
            continue;
        }
        let sizes = floating_logical_sizes(info.min_size, info.max_size);
        if let Some((id, canvas)) = create_canvas_window(world, &info.title, info.min_size, info.max_size) {
            world.resource_mut::<WindowCloseRequests>().defer(id);
            state.floating.insert(
                id,
                FloatingWindow {
                    panel: info.panel.clone(),
                    canvas,
                    confirmed: false,
                    sizes,
                },
            );
        }
    }
    // A panel whose window could not open yet is tried again next frame.
    let opened = floating
        .iter()
        .all(|info| state.floating.values().any(|window| window.panel == info.panel));
    state.synced = opened.then_some(inputs);
    let mut frames = BTreeMap::from([(0, main.clone())]);
    for (id, window) in &mut state.floating {
        let Some(native) = world.resource::<Windows>().get(*id).cloned() else {
            continue;
        };
        let rect = world
            .resource::<EditorDock>()
            .bounds
            .get(&id.value())
            .copied()
            .unwrap_or([
                0.0,
                0.0,
                native.width as f32 / native.scale_factor as f32,
                native.height as f32 / native.scale_factor as f32,
            ]);
        let info = floating.iter().find(|info| info.panel == window.panel);
        let title = info.map(|info| info.title.clone()).unwrap_or_default();
        if native.title != title {
            world.resource_mut::<WindowCommands>().set_title_for(*id, title.clone());
        }
        if let Some(info) = info {
            let next_sizes = floating_logical_sizes(info.min_size, info.max_size);
            if window.sizes != next_sizes {
                window.sizes = next_sizes;
                track_logical_sizes(world, *id, next_sizes);
                let min_phys = physical_size(next_sizes.min, native.scale_factor);
                let mut width = native.width.max(min_phys[0]);
                let mut height = native.height.max(min_phys[1]);
                if let Some(max) = next_sizes.max {
                    let max_phys = physical_size(max, native.scale_factor);
                    width = width.min(max_phys[0]);
                    height = height.min(max_phys[1]);
                }
                if width != native.width || height != native.height {
                    world.resource_mut::<WindowCommands>().set_size_for(*id, width, height);
                }
            }
        }
        frames.insert(
            id.value(),
            DockFrame {
                owner: DockWindow::Floating(window.panel.clone()),
                leaves: vec![DockLeaf {
                    x: 0.0,
                    y: 0.0,
                    w: rect[2],
                    h: rect[3],
                    tabs: vec![DockTab {
                        panel_id: window.panel.clone(),
                        title: title.clone(),
                        short_title: title,
                        active: true,
                    }],
                    selected_panel: window.panel.clone(),
                    selected_panel_known: acacia_editor::panels::descriptor(&window.panel).is_some(),
                    empty: false,
                }],
                splitters: vec![],
                menu: main.menu.clone(),
                drop_rect: None,
                avatar: None,
            },
        );
    }
    // The editor script draws these on the next frame; a layout that changed
    // here, after it ran, asks for that frame.
    let mut dock = world.resource_mut::<EditorDock>();
    dock.main_tree = Some(tree);
    dock.main_min_sizes = main_min_sizes;
    if dock.frames != frames {
        dock.frames = frames;
        dock.bounds.clear();
        world.resource::<FrameDemand>().request_frame();
    }
}

/// A floating panel window's logical size when it opens, and the smallest it
/// can be made.
const FLOATING_SIZE: [u32; 2] = [520, 620];
const FLOATING_MIN_SIZE: [u32; 2] = [320, 240];
/// Cap applied to the unbounded axis when only one axis of `MaxSize` is finite.
const UNBOUNDED_AXIS_MAX_PX: u32 = 16_384;
/// How far a floating panel window opens from the main window, in logical
/// pixels on each axis.
const FLOATING_OFFSET: f64 = 72.0;

fn floating_logical_sizes(min_size: Option<[f32; 2]>, max_size: Option<[Option<f32>; 2]>) -> LogicalSizes {
    let min = match min_size {
        Some([w, h]) => [
            if w.is_finite() && w > 0.0 {
                (w.round() as u32).max(1)
            } else {
                FLOATING_MIN_SIZE[0]
            },
            if h.is_finite() && h > 0.0 {
                (h.round() as u32).max(1)
            } else {
                FLOATING_MIN_SIZE[1]
            },
        ],
        None => FLOATING_MIN_SIZE,
    };
    let max = max_size.and_then(|[w, h]| {
        let w = w
            .filter(|v| v.is_finite() && *v > 0.0)
            .map(|v| (v.round() as u32).max(1));
        let h = h
            .filter(|v| v.is_finite() && *v > 0.0)
            .map(|v| (v.round() as u32).max(1));
        match (w, h) {
            (None, None) => None,
            (Some(w), Some(h)) => Some([w.max(min[0]), h.max(min[1])]),
            (Some(w), None) => Some([w.max(min[0]), UNBOUNDED_AXIS_MAX_PX.max(min[1])]),
            (None, Some(h)) => Some([UNBOUNDED_AXIS_MAX_PX.max(min[0]), h.max(min[1])]),
        }
    });
    LogicalSizes {
        min,
        max,
        opening: None,
    }
}

fn floating_opening_size(sizes: LogicalSizes) -> [u32; 2] {
    let mut width = FLOATING_SIZE[0].max(sizes.min[0]);
    let mut height = FLOATING_SIZE[1].max(sizes.min[1]);
    if let Some([max_w, max_h]) = sizes.max {
        width = width.min(max_w);
        height = height.min(max_h);
    }
    [width, height]
}

/// Opens the native window of a floating panel: at the panel's opening size
/// and a little below and right of the main window, both at the scale of the
/// main window, the one the panel opens beside, and clamped to its minimum and
/// maximum at whatever scale the panel's own window has.
fn open_floating_window(
    world: &mut World,
    title: &str,
    min_size: Option<[f32; 2]>,
    max_size: Option<[Option<f32>; 2]>,
) -> WindowId {
    let sizes = floating_logical_sizes(min_size, max_size);
    let opening = floating_opening_size(sizes);
    let mut windows = world.resource_mut::<Windows>();
    let scale = windows.primary().map_or(1.0, |main| main.scale_factor);
    let [width, height] = physical_size(opening, scale);
    let descriptor = WindowDescriptor {
        title: title.to_string(),
        size: acacia_window::WindowSize::new(width, height),
        decorations: true,
        theme: acacia_window::WindowTheme::Dark,
        ..Default::default()
    };
    let origin = windows.primary().and_then(|main| {
        let offset = (FLOATING_OFFSET * scale).round() as i32;
        main.desktop_origin.map(|[x, y]| [x + offset, y + offset])
    });
    let id = windows.create(&descriptor);
    if let Some(state) = windows.get_mut(id) {
        state.desktop_origin = origin;
        // The scale the window was sized at, until the platform gives its own.
        state.scale_factor = scale;
    }
    world.resource_mut::<WindowCommands>().create_for(id, descriptor);
    track_logical_sizes(world, id, sizes);
    id
}

pub(crate) fn create_canvas_window(
    world: &mut World,
    title: &str,
    min_size: Option<[f32; 2]>,
    max_size: Option<[Option<f32>; 2]>,
) -> Option<(WindowId, Entity)> {
    let document = world.resource::<UIDocumentStore>().iter().find_map(|(entity, _)| {
        let canvas = world.get_component::<UICanvas>(*entity)?;
        (canvas.target_window() == PRIMARY_WINDOW_ID).then(|| canvas.document_id_handle().clone())
    })?;
    let opening = floating_opening_size(floating_logical_sizes(min_size, max_size));
    let id = open_floating_window(world, title, min_size, max_size);
    let entity = world.spawn();
    world.add_component(
        entity,
        UICanvas::default()
            .with_document_id_handle(document)
            .with_mode(acacia_ui_mount::RenderMode::ScreenSpaceOverlay)
            .with_scale_mode(acacia_ui_mount::CanvasScaleMode::ConstantPixelSize)
            .with_target_window(id)
            .with_sort_layer(SortLayer::new(1))
            .with_sort_order(SortOrder::new(0))
            .with_reference_resolution(Vector2::from_array(opening.map(|side| side as f32)))
            .with_screen_match_mode(acacia_ui_mount::CanvasScreenMatchMode::MatchWidthOrHeight)
            .with_match_width_or_height(0.5)
            .with_pixels_per_unit(100.0)
            .with_world_size(Vector2::new(1.0, 1.0))
            .with_depth_test(false)
            .with_face_camera(false),
    );
    let mut fields = PendingScriptFields::default();
    fields.insert_authored_fields_with_enabled(
        "acacia_editor_ui::EditorShell".into(),
        acacia_binary::binary_value::encode_table(&acacia_binary::Table::new()).expect("an empty table always encodes"),
        true,
    );
    world.add_component(entity, fields);
    presentation::defer(world, id);
    Some((id, entity))
}
