use acacia_app::plugin::Plugin;
use acacia_app::{App, PlayerSettings, Time};
use acacia_window::{
    CurrentRenderWindow, WindowAccessibility, WindowCommands, WindowEvents, WindowInputFrames, WindowState,
    WindowTheme, Windows,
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
            app.add_resource(acacia_app::engine::TimeState::new().into_time());
        }
        let config = app.world.resource::<PlayerSettings>().clone();
        app.add_resource(crate::pointer::capabilities());
        let primary_state = WindowState::from_descriptor(&acacia_window::engine::player_window_descriptor(
            &config,
            "Acacia".to_string(),
            WindowTheme::System,
        ));
        app.add_resource(Windows::from_primary(primary_state.clone()));
        app.add_resource(primary_state);
        app.add_resource(CurrentRenderWindow::default());
        app.add_resource(WindowCommands::default());
        app.add_resource(WindowEvents::default());
        app.add_resource(WindowInputFrames::default());
        if app
            .world
            .get_resource::<acacia_window::engine::PendingOpenFiles>()
            .is_none()
        {
            app.add_resource(acacia_window::engine::PendingOpenFiles::default());
        }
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
        if app.world.get_resource::<acacia_window::WindowFileDialogs>().is_none() {
            app.add_resource(acacia_window::WindowFileDialogs::default());
        }
    }
}

/// Takes ownership of `App` and runs the winit event loop. This never returns
/// on most platforms (the process exits when the loop ends).
#[cfg(not(target_arch = "wasm32"))]
pub fn run_winit(app: App) -> Result<(), WinitError> {
    crate::event_loop::runner::run(app)
}
