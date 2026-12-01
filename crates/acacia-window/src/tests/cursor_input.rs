use crate::{PRIMARY_WINDOW_ID, WindowCommand, WindowState};
use acacia_app::App;
use acacia_core::CursorLockMode;
use acacia_input::provider::PendingInputProviders;
use acacia_input::{InputPlugin, InputResource};

#[test]
fn window_cursor_report_reaches_raw_mouse_on_the_next_poll() {
    let mut app = App::new();
    app.add_resource(acacia_app::Time::new());
    app.add_resource(InputResource::new());
    app.add_resource(PendingInputProviders::default());
    app.add_resource(acacia_input_core::CursorState::new());
    app.add_resource(WindowState::default());
    // The plugin registers the device events the poll writes; the resources
    // above stay, so it creates no gamepad provider.
    app.add_plugin(InputPlugin);
    for (mode, visible, locked) in [
        (CursorLockMode::Locked, false, true),
        (CursorLockMode::Confined, true, true),
        (CursorLockMode::None, true, false),
    ] {
        let state = app.world.resource_mut::<WindowState>();
        state.record_pointer_command(&WindowCommand::SetCursorGrab {
            id: PRIMARY_WINDOW_ID,
            mode,
        });
        state.record_pointer_command(&WindowCommand::SetCursorVisible {
            id: PRIMARY_WINDOW_ID,
            visible,
        });
        crate::report_input_cursor(&mut app.world);
        app.update();
        let mouse = &app.world.resource::<InputResource>().raw_state.mouse;
        assert_eq!(mouse.locked, locked);
        assert_eq!(mouse.visible, visible);
    }
}
