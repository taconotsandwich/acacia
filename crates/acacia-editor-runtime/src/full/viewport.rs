#[cfg(feature = "editor-package-acacia-rendering")]
use acacia_ecs::World;
#[cfg(feature = "editor-package-acacia-rendering")]
use acacia_editor_play::PlayViewport;
#[cfg(feature = "editor-package-acacia-rendering")]
use acacia_render::ScreenSize;
#[cfg(feature = "editor-package-acacia-window")]
use acacia_window::{
    CurrentRenderWindow, WindowCommands, WindowEventKind, WindowEvents, WindowState, Windows,
    PRIMARY_WINDOW_ID,
};

#[cfg(feature = "editor-package-acacia-rendering")]
pub(super) fn apply_to_world(world: &mut World, viewport: PlayViewport, resized: bool) {
    let width = viewport.width.max(1);
    let height = viewport.height.max(1);
    world.insert_resource(ScreenSize { width, height });
    #[cfg(feature = "editor-package-acacia-window")]
    {
        if world.get_resource::<WindowState>().is_none() {
            world.insert_resource(WindowState::default());
        }
        if world.get_resource::<WindowCommands>().is_none() {
            world.insert_resource(WindowCommands::default());
        }
        world.insert_resource(CurrentRenderWindow(PRIMARY_WINDOW_ID));
        if world.get_resource::<Windows>().is_none() {
            let primary = world
                .get_resource::<WindowState>()
                .map(|primary| primary.clone())
                .unwrap_or_default();
            world.insert_resource(Windows::from_primary(primary));
        }
        let focus_changed = {
            let state = world.resource_mut::<WindowState>();
            state.id = PRIMARY_WINDOW_ID;
            state.resized = resized || state.width != width || state.height != height;
            state.width = width;
            state.height = height;
            state.scale_factor = viewport.scale_factor;
            state.minimized = false;
            std::mem::replace(&mut state.focused, viewport.focused) != viewport.focused
        };
        let primary = world.resource::<WindowState>().clone();
        world.resource_mut::<Windows>().sync_primary_state(&primary);
        // Focus reaches the game the way a platform reports it: as the
        // window's own focus event, and as the application's focus folded
        // over its windows.
        if focus_changed {
            if world.get_resource::<WindowEvents>().is_none() {
                world.insert_resource(WindowEvents::default());
            }
            world.resource_mut::<WindowEvents>().push(
                PRIMARY_WINDOW_ID,
                WindowEventKind::Focused(viewport.focused),
            );
        }
        let focused = world.resource::<Windows>().any_focused();
        if world
            .get_resource::<acacia_app::ApplicationFocus>()
            .is_none()
        {
            world.insert_resource(acacia_app::ApplicationFocus::default());
        }
        world
            .resource_mut::<acacia_app::ApplicationFocus>()
            .set_focused(focused);
    }
    #[cfg(not(feature = "editor-package-acacia-window"))]
    let _ = resized;
}

#[cfg(feature = "editor-package-acacia-rendering")]
pub(super) fn clear_resize_flag(world: &mut World) {
    #[cfg(feature = "editor-package-acacia-window")]
    {
        if let Some(state) = world.get_resource_mut::<WindowState>() {
            state.resized = false;
        }
        if let Some(windows) = world.get_resource_mut::<Windows>() {
            if let Some(state) = windows.get_mut(PRIMARY_WINDOW_ID) {
                state.resized = false;
            }
        }
    }
    #[cfg(not(feature = "editor-package-acacia-window"))]
    let _ = world;
}
