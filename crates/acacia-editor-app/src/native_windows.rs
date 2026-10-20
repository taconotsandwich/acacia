use std::collections::BTreeMap;

use acacia_app::{App, FrameDemand};
use acacia_core::{Entity, Resource};
use acacia_ecs::{Phase, World};
use acacia_editor::dock::controller::{DockLeaf, DockTab, DockWindow};
use acacia_editor_host::{dock_windows::DockSnapshot, session_thread::SessionHandle};
use acacia_editor_ui::dock::{DockAction, DockFrame, EditorDock};
use acacia_scripting_core::PendingScriptFields;
use acacia_ui::{UICanvas, UiDocumentStore};
use acacia_window::{
    WindowCloseRequests, WindowCommands, WindowDescriptor, WindowId, Windows, PRIMARY_WINDOW_ID,
};

mod actions;
mod drag;
#[cfg(test)]
#[path = "tests/native_windows/mod.rs"]
mod tests;

struct FloatingWindow {
    panel: String,
    canvas: Entity,
    confirmed: bool,
}

#[derive(Default)]
struct DockWindows {
    floating: BTreeMap<WindowId, FloatingWindow>,
    previous: Option<DockSnapshot>,
    /// What the last sync read, once it left nothing to retry.
    synced: Option<u64>,
}
impl Resource for DockWindows {}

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
    // A submitted command holds the session thread, an import for seconds;
    // the dock syncs once it ran, and the window keeps drawing meanwhile.
    if handle.submitting() {
        return;
    }
    let mut state = std::mem::take(world.resource_mut::<DockWindows>());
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
        world.resource_mut::<EditorDock>().bounds.remove(&id.0);
    }
    for floating in state.floating.values_mut() {
        floating.confirmed = true;
    }
    // Read before the round trip: a dock change made after this raises the
    // revision again and is synced on the frame that follows.
    let inputs = handle.dock_revision();
    // The UI solves size-only changes from the published tree. The session
    // needs current bounds only when it handles a dock mutation or a drag.
    if requests.is_empty()
        && closed.is_empty()
        && native_closes.is_empty()
        && state.synced.as_ref() == Some(&inputs)
    {
        *world.resource_mut::<DockWindows>() = state;
        return;
    }
    let owners: BTreeMap<_, _> = state
        .floating
        .iter()
        .map(|(id, floating)| (id.0, DockWindow::Floating(floating.panel.clone())))
        .chain([(0, DockWindow::Main)])
        .collect();
    let previous = state.previous.take();
    let result = handle.with_services(move |services| {
        let before = previous.unwrap_or_default();
        let mut save = !closed.is_empty();
        for (_, panel, confirmed) in closed {
            let owner = DockWindow::Floating(panel.clone());
            services.clear_window_input(&owner);
            services.dock().borrow_mut().cancel_panel_drag(&owner);
            if confirmed {
                services.dock().borrow_mut().close_floating_window(&panel);
            } else {
                let error = format!(
                    "Failed to create window for {}.",
                    services.dock().borrow().title_for(&panel)
                );
                services.complete_floating_window(&panel, Err(error));
            }
        }
        for panel in native_closes {
            match services.request_extension_window_close(&panel) {
                Ok(true) => {}
                Ok(false) => {
                    services.dock().borrow_mut().close_floating_window(&panel);
                }
                Err(error) => services.session().borrow_mut().push_console_entry(
                    acacia_editor::state::ConsoleEntry::error(error, "editor windows"),
                ),
            }
            save = true;
        }
        if let Some([x, y, width, height]) = bounds.get(&0).copied() {
            let mut dock = services.dock().borrow_mut();
            dock.set_area_origin(x, y);
            dock.set_area(width, height);
            dock.resolve();
        }
        for mut request in requests {
            let Some(owner) = owners.get(&request.window) else {
                continue;
            };
            actions::translate(&mut request.action, request.window, &windows);
            if let DockAction::Toggle(panel) = &request.action {
                let mounted = services.dock().borrow().is_panel_mounted(panel);
                if mounted {
                    match services.request_extension_window_close(panel) {
                        Ok(true) => {
                            save = true;
                            continue;
                        }
                        Ok(false) => {}
                        Err(error) => {
                            services.session().borrow_mut().push_console_entry(
                                acacia_editor::state::ConsoleEntry::error(error, "editor windows"),
                            );
                            continue;
                        }
                    }
                }
            }
            save |= actions::apply(services, owner, request.action);
        }
        let effects = before.effects(&services.dock().borrow());
        for owner in effects.reset_input {
            services.clear_window_input(&owner);
            services.dock().borrow_mut().cancel_panel_drag(&owner);
        }
        let mut dock = services.dock().borrow_mut();
        dock.resolve();
        if save {
            if let Err(error) = dock.save() {
                services.session().borrow_mut().push_console_entry(
                    acacia_editor::state::ConsoleEntry::error(
                        format!("Failed to save dock layout: {error}"),
                        "dock",
                    ),
                );
            }
        }
        let menu = dock.window_menu_entries();
        let main = DockFrame {
            owner: DockWindow::Main,
            leaves: dock
                .layout()
                .leaves
                .iter()
                .map(|leaf| dock.leaf(leaf))
                .collect(),
            splitters: dock.layout().splitters.clone(),
            menu: menu.clone(),
            drop_rect: drag::preview(&dock),
            avatar: drag::avatar(&dock, main_size),
        };
        let floating = dock
            .floating_panels()
            .into_iter()
            .map(|panel| {
                let title = dock.title_for(&panel);
                (panel, title)
            })
            .collect::<Vec<_>>();
        (
            DockSnapshot::capture(&dock),
            dock.tree().clone(),
            main,
            floating,
        )
    });
    let Some((snapshot, tree, main, floating)) = result else {
        state.synced = None;
        *world.resource_mut::<DockWindows>() = state;
        return;
    };
    state.previous = Some(snapshot);
    let removed: Vec<_> = state
        .floating
        .iter()
        .filter(|(_, window)| !floating.iter().any(|(panel, _)| panel == &window.panel))
        .map(|(id, _)| *id)
        .collect();
    for id in removed {
        let window = state.floating.remove(&id).unwrap();
        world.despawn(window.canvas);
        world.resource_mut::<WindowCloseRequests>().forget(id);
        world.resource_mut::<WindowCommands>().request_close_for(id);
        world.resource_mut::<EditorDock>().bounds.remove(&id.0);
    }
    for (panel, title) in &floating {
        if state.floating.values().any(|window| &window.panel == panel) {
            continue;
        }
        if let Some((id, canvas)) = create_canvas_window(world, title) {
            world.resource_mut::<WindowCloseRequests>().defer(id);
            state.floating.insert(
                id,
                FloatingWindow {
                    panel: panel.clone(),
                    canvas,
                    confirmed: false,
                },
            );
        }
    }
    // A panel whose window could not open yet is tried again next frame.
    let opened = floating
        .iter()
        .all(|(panel, _)| state.floating.values().any(|window| &window.panel == panel));
    state.synced = opened.then_some(inputs);
    let mut frames = BTreeMap::from([(0, main.clone())]);
    for (id, window) in &state.floating {
        let Some(native) = world.resource::<Windows>().get(*id).cloned() else {
            continue;
        };
        let rect = world
            .resource::<EditorDock>()
            .bounds
            .get(&id.0)
            .copied()
            .unwrap_or([
                0.0,
                0.0,
                native.width as f32 / native.scale_factor as f32,
                native.height as f32 / native.scale_factor as f32,
            ]);
        let title = floating
            .iter()
            .find(|(panel, _)| panel == &window.panel)
            .map(|(_, title)| title.clone())
            .unwrap_or_default();
        if native.title != title {
            world
                .resource_mut::<WindowCommands>()
                .set_title_for(*id, title.clone());
        }
        frames.insert(
            id.0,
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
                    selected_panel_known: acacia_editor::panels::descriptor(&window.panel)
                        .is_some(),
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
    let dock = world.resource_mut::<EditorDock>();
    dock.main_tree = Some(tree);
    if dock.frames != frames {
        dock.frames = frames;
        world.resource::<FrameDemand>().request_frame();
    }
    *world.resource_mut::<DockWindows>() = state;
}

/// A floating panel window's logical size when it opens, and the smallest it
/// can be made.
const FLOATING_SIZE: [u32; 2] = [520, 620];
const FLOATING_MIN_SIZE: [u32; 2] = [320, 240];
/// How far a floating panel window opens from the main window, in logical
/// pixels on each axis.
const FLOATING_OFFSET: f64 = 72.0;

/// Opens the native window of a floating panel: at the panel's opening size, a
/// little below and right of the main window, and no smaller than its minimum.
fn open_floating_window(world: &mut World, title: &str) -> WindowId {
    let descriptor = WindowDescriptor {
        title: title.to_string(),
        width: FLOATING_SIZE[0],
        height: FLOATING_SIZE[1],
        decorations: true,
        ..Default::default()
    };
    let windows = world.resource_mut::<Windows>();
    let origin = windows.primary().and_then(|main| {
        let offset = (FLOATING_OFFSET * main.scale_factor).round() as i32;
        main.desktop_origin.map(|[x, y]| [x + offset, y + offset])
    });
    let id = windows.create(&descriptor);
    if let Some(state) = windows.get_mut(id) {
        state.desktop_origin = origin;
    }
    let commands = world.resource_mut::<WindowCommands>();
    commands.create_for(id, descriptor);
    commands.set_min_size_for(id, Some(FLOATING_MIN_SIZE));
    id
}

fn create_canvas_window(world: &mut World, title: &str) -> Option<(WindowId, Entity)> {
    let document = world
        .resource::<UiDocumentStore>()
        .iter()
        .find_map(|(entity, _)| {
            let canvas = world.get_component::<UICanvas>(*entity)?;
            (canvas.target_window == PRIMARY_WINDOW_ID).then(|| canvas.document.clone())
        })?;
    let id = open_floating_window(world, title);
    let entity = world.spawn();
    world.add_component(
        entity,
        UICanvas {
            document,
            mode: acacia_ui::RenderMode::ScreenSpaceOverlay,
            scale_mode: acacia_ui::CanvasScaleMode::ConstantPixelSize,
            target_window: id,
            sort_order: 0,
            target_camera: None,
            world_placement: None,
            reference_resolution: FLOATING_SIZE.map(|side| side as f32),
            screen_match_mode: acacia_ui::CanvasScreenMatchMode::MatchWidthOrHeight,
            match_width_or_height: 0.5,
            pixels_per_unit: 100.0,
            world_size: [1.0, 1.0],
            depth_test: false,
            face_camera: false,
        },
    );
    let mut fields = PendingScriptFields::default();
    fields.insert_authored_fields_with_enabled(
        "acacia_editor_ui::EditorShell".into(),
        acacia_scripting_core::field_tlv::encode_fields(&[]),
        true,
    );
    world.add_component(entity, fields);
    Some((id, entity))
}
