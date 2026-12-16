use acacia_app::plugin::Plugin;
use acacia_app::{App, PlayerSettings, Time};
use acacia_window::{
    CurrentRenderWindow, WindowAccessibility, WindowCommands, WindowDescriptor, WindowEvents, WindowInputFrames,
    WindowState, WindowTheme, Windows,
};

#[cfg(not(target_arch = "wasm32"))]
use crate::event_loop::WinitError;

/// Plugin that registers windowing resources. Does not start the event loop --
/// call [`run_winit`] after building the App.
pub struct WinitPlugin;

impl Plugin for WinitPlugin {
    fn build(&self, app: &mut App) {
        if app.world.get_resource::<PlayerSettings>().is_none() {
            app.add_resource(PlayerSettings::default());
        }
        if app.world.get_resource::<Time>().is_none() {
            app.add_resource(Time::new());
        }
        let config = app.world.resource::<PlayerSettings>().clone();
        app.add_resource(crate::pointer::capabilities());
        let primary_state = WindowState::from_descriptor(&WindowDescriptor {
            title: "Acacia".to_string(),
            width: config.default_width,
            height: config.default_height,
            resizable: config.resizable,
            transparent: config.transparent,
            decorations: config.decorations,
            click_through: config.click_through,
            fit_primary_monitor: config.fit_primary_monitor,
            always_on_top: config.always_on_top,
            fullscreen: config.fullscreen_mode,
            vsync: config.vsync,
            cursor_visible: config.default_cursor_visible,
            cursor_grab: config.default_cursor_lock_mode,
            theme: WindowTheme::System,
        });
        app.add_resource(Windows::from_primary(primary_state.clone()));
        app.add_resource(primary_state);
        app.add_resource(CurrentRenderWindow::default());
        app.add_resource(WindowCommands::default());
        app.add_resource(WindowEvents::default());
        app.add_resource(WindowInputFrames::default());
        app.add_resource(acacia_window::NativeWindowHandles::default());
        if app.world.get_resource::<acacia_window::WindowMenus>().is_none() {
            app.add_resource(acacia_window::WindowMenus::default());
        }
        app.world
            .resource_mut::<acacia_window::WindowMenus>()
            .set_native(cfg!(target_os = "macos"));
        // The UI plugin creates this too when it builds first: whichever gets
        // there owns the exchange, rather than one replacing the other's
        // halfway through a run.
        if app.world.get_resource::<WindowAccessibility>().is_none() {
            app.add_resource(WindowAccessibility::default());
        }
    }
}

/// Takes ownership of `App` and runs the winit event loop. This never returns
/// on most platforms (the process exits when the loop ends).
#[cfg(not(target_arch = "wasm32"))]
pub fn run_winit(app: App) -> Result<(), WinitError> {
    crate::event_loop::runner::run(app)
}
