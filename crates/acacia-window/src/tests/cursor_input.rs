use crate::{WindowCommand, WindowState, PRIMARY_WINDOW_ID};
use acacia_app::{App, CursorLockMode};
use acacia_ecs::Phase;
use acacia_input::provider::PendingInputProviders;
use acacia_input::InputResource;

#[test]
fn window_cursor_report_reaches_raw_mouse_on_the_next_poll() {
    let mut app = App::new();
    app.add_resource(acacia_app::Time::new());
    app.add_resource(InputResource::new());
    app.add_resource(PendingInputProviders::default());
    app.add_resource(acacia_input_core::CursorState::new());
    app.add_resource(WindowState::default());
    app.add_system(Phase::EarlyUpdate, acacia_input::plugin::input_poll);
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
