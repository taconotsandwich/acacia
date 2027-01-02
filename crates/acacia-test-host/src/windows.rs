use acacia_core::WindowId;
use acacia_ecs::World;
#[cfg(feature = "input")]
use acacia_test::{TestWindow, WindowTestAction};
use acacia_window::*;

#[cfg(feature = "input")]
use crate::input::TestInputError;

pub(crate) fn ensure(world: &mut World) {
    if world.get_resource::<Windows>().is_none() {
        let primary = world
            .get_resource::<WindowState>()
            .map(|state| state.clone())
            .unwrap_or_default();
        world.insert_resource(Windows::from_primary(primary));
    }
    if world.get_resource::<WindowEvents>().is_none() {
        world.insert_resource(WindowEvents::default());
    }
    if world.get_resource::<WindowInputFrames>().is_none() {
        world.insert_resource(WindowInputFrames::default());
    }
}

#[cfg(feature = "input")]
pub(crate) fn find(world: &World, selector: &TestWindow) -> Result<Option<WindowId>, String> {
    let matches = |state: &WindowState| {
        !state.close_requested
            && match selector {
                TestWindow::Id(id) => state.id == *id,
                TestWindow::Title(title) => state.title == *title,
                _ => false,
            }
    };
    let ids = match world.get_resource::<Windows>() {
        Some(windows) => windows
            .states
            .values()
            .filter(|state| matches(state))
            .map(|state| state.id)
            .collect::<Vec<_>>(),
        _ => world
            .get_resource::<WindowState>()
            .filter(|state| matches(state))
            .map(|state| state.id)
            .into_iter()
            .collect(),
    };
    match ids.as_slice() {
        [] => Ok(None),
        [id] => Ok(Some(*id)),
        _ => Err(format!("test window {selector:?} is ambiguous; use a window id")),
    }
}

#[cfg(feature = "input")]
pub(crate) fn action(
    world: &mut World,
    selector: &TestWindow,
    action: &WindowTestAction,
) -> Result<Vec<WindowEvent>, TestInputError> {
    let id = find(world, selector).map_err(|_| TestInputError::AmbiguousWindow {
        selector: selector.clone(),
    })?;
    if let WindowTestAction::ExpectOpen { value } = action {
        return if id.is_some() == *value {
            Ok(Vec::new())
        } else {
            Err(TestInputError::WindowOpenMismatch {
                selector: selector.clone(),
                expected: *value,
                actual: id.is_some(),
            })
        };
    }
    let id = id.ok_or_else(|| TestInputError::WindowSelectorNotOpen {
        selector: selector.clone(),
    })?;
    ensure(world);
    let mut events = Vec::new();
    match *action {
        WindowTestAction::Focus { focused } => {
            for state in world.resource_mut::<Windows>().states.values_mut() {
                let next = if state.id == id {
                    focused
                } else if focused {
                    false
                } else {
                    state.focused
                };
                if state.focused != next {
                    state.focused = next;
                    events.push(WindowEvent {
                        id: state.id,
                        kind: WindowEventKind::Focused(next),
                    });
                }
            }
        }
        WindowTestAction::Resize { width, height } => {
            if width == 0 || height == 0 {
                return Err(TestInputError::NonPositiveWindowDimensions { width, height });
            }
            resize(world, id, width, height);
            events.push(WindowEvent {
                id,
                kind: WindowEventKind::Resized { width, height },
            });
        }
        WindowTestAction::Close => {
            let deferred = world
                .get_resource_mut::<WindowCloseRequests>()
                .is_some_and(|mut requests| requests.request(id));
            if !deferred {
                close(world, id);
            }
            events.push(WindowEvent {
                id,
                kind: WindowEventKind::CloseRequested,
            });
        }
        WindowTestAction::ExpectOpen { .. } => unreachable!(),
    }
    sync_primary(world);
    Ok(events)
}

fn resize(world: &mut World, id: WindowId, width: u32, height: u32) {
    if let Some(state) = world.resource_mut::<Windows>().get_mut(id) {
        state.width = width;
        state.height = height;
        state.resized = true;
    }
}

fn sync_primary(world: &mut World) {
    let primary = world.resource::<Windows>().primary().cloned();
    if let Some(primary) = primary {
        world.insert_resource(primary);
    }
    let focused = world
        .resource::<Windows>()
        .states
        .values()
        .any(|state| state.focused && !state.close_requested);
    let mut focus = acacia_app::ApplicationFocus::default();
    focus.set_focused(focused);
    world.insert_resource(focus);
}

fn close(world: &mut World, id: WindowId) {
    if id.is_primary() {
        if let Some(state) = world.resource_mut::<Windows>().get_mut(id) {
            state.close_requested = true;
        }
        if let Some(exit) = world.get_resource::<acacia_app::AppExit>() {
            exit.request();
        }
    } else {
        world.resource_mut::<Windows>().remove(id);
    }
    if let Some(mut frames) = world.get_resource_mut::<WindowInputFrames>() {
        frames.remove(id);
    }
    if let Some(mut requests) = world.get_resource_mut::<WindowCloseRequests>() {
        requests.forget(id);
    }
}

#[cfg(feature = "application")]
pub(crate) fn apply_commands(world: &mut World) {
    if world.get_resource::<Windows>().is_none()
        && world.get_resource::<WindowState>().is_none()
        && world.get_resource::<WindowCommands>().is_none()
    {
        return;
    }
    ensure(world);
    for state in world.resource_mut::<Windows>().states.values_mut() {
        state.resized = false;
    }
    let commands = world
        .get_resource_mut::<WindowCommands>()
        .map(|mut commands| std::mem::take(&mut commands.queue))
        .unwrap_or_default();
    for command in commands {
        match command {
            WindowCommand::Create { id, descriptor } => {
                if !world.resource::<Windows>().contains(id) {
                    world
                        .resource_mut::<Windows>()
                        .insert(WindowState::from_descriptor_for(id, &descriptor));
                }
            }
            WindowCommand::RequestClose { id } => close(world, id),
            WindowCommand::SetSize { id, width, height } => {
                resize(world, id, width, height);
                world
                    .resource_mut::<WindowEvents>()
                    .push(id, WindowEventKind::Resized { width, height });
            }
            WindowCommand::SetTitle { id, title } => update(world, id, |state| state.title = title),
            // The host stands for a platform that does what it is asked: a
            // test that wants monitors reports its own, and the window then
            // reads the monitor and video mode it was given.
            WindowCommand::SetFullscreen { id, mode } => update(world, id, |state| {
                state.fullscreen = mode;
                if mode != acacia_app::WindowMode::Exclusive {
                    state.video_mode = None;
                }
            }),
            WindowCommand::SetMonitor { id, name } => update(world, id, |state| state.monitor = Some(name)),
            WindowCommand::SetVideoMode { id, mode } => update(world, id, |state| {
                state.fullscreen = acacia_app::WindowMode::Exclusive;
                state.video_mode = Some(mode);
            }),
            WindowCommand::SetResizable { id, resizable } => update(world, id, |state| state.resizable = resizable),
            WindowCommand::SetPresentMode { id, mode } => update(world, id, |state| state.present_mode = mode),
            WindowCommand::SetCursorVisible { id, visible } => {
                update(world, id, |state| state.cursor_visible = visible)
            }
            WindowCommand::SetCursorGrab { id, mode } => update(world, id, |state| state.cursor_grab = mode),
            WindowCommand::SetCursorIcon { id, icon } => update(world, id, |state| {
                state.cursor_icon = icon;
                state.cursor_image = None;
            }),
            WindowCommand::SetCursorImage { id, image } => update(world, id, |state| {
                state.cursor_icon = CursorIcon::Default;
                state.cursor_image = Some(image);
            }),
            WindowCommand::SetTextInputPurpose { id, purpose } => {
                update(world, id, |state| state.text_input_purpose = purpose)
            }
            WindowCommand::SetTextInputEnabled { id, enabled } => {
                update(world, id, |state| state.text_input_enabled = enabled)
            }
            WindowCommand::SetImeCandidateArea { id, area } => {
                update(world, id, |state| state.ime_candidate_area = area)
            }
            WindowCommand::ReadClipboardText { id, request }
            | WindowCommand::WriteClipboardText { id, request, .. } => {
                world.resource_mut::<WindowEvents>().push(
                    id,
                    WindowEventKind::Clipboard(WindowClipboardResult {
                        request,
                        outcome: WindowClipboardOutcome::Unavailable,
                    }),
                );
            }
            WindowCommand::SetTheme { id, theme } => update(world, id, |state| state.theme = theme),
            // These are native chrome requests, outside the controlled host's presentation.
            WindowCommand::SetMinSize { .. }
            | WindowCommand::SetMaxSize { .. }
            | WindowCommand::SetPosition { .. }
            | WindowCommand::SetMaximized { .. }
            | WindowCommand::SetDocumentEdited { .. }
            | WindowCommand::SetKeepScreenAwake { .. }
            | WindowCommand::SetAllowedOrientations { .. }
            | WindowCommand::SetIcon { .. }
            | WindowCommand::RequestAttention { .. }
            | WindowCommand::Focus { .. } => {}
        }
    }
    sync_primary(world);
}

#[cfg(feature = "application")]
fn update(world: &mut World, id: WindowId, change: impl FnOnce(&mut WindowState)) {
    if let Some(state) = world.resource_mut::<Windows>().get_mut(id) {
        change(state);
    }
}
