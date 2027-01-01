//! After an update an on-demand host is asked for the windows whose canvases
//! the update changed, and for no other.

use super::*;
use acacia_app::FrameUpdateMode;
use acacia_core::WindowId;
use acacia_window::Windows;

const SECOND: WindowId = acacia_core::engine::window_id_from_raw(1);
const NONE: [u64; 0] = [];
const PANEL_DOC: &str = r#"<!DOCTYPE html><html><head><style>
#panel { width: 40px; height: 20px; background-color: #ff0000; }
</style></head><body><div id="panel"></div></body></html>"#;

/// An app that draws in `render` mode, with a canvas on each of two windows.
fn two_window_app(render: FrameRenderMode) -> (App, [Entity; 2]) {
    let mut app = App::new();
    let window = |id| WindowState {
        id,
        width: 200,
        height: 200,
        scale_factor: 1.0,
        ..WindowState::default()
    };
    let mut windows = Windows::from_primary(window(PRIMARY_WINDOW_ID));
    windows.insert(window(SECOND));
    app.add_resource(windows);
    app.add_resource(window(PRIMARY_WINDOW_ID));
    app.add_resource(FrameDemand::new(FrameUpdateMode::OnDemand, render));
    app.add_plugin(UIPlugin);
    let canvases = [PRIMARY_WINDOW_ID, SECOND].map(|window| {
        let canvas = app.world.spawn();
        let shown = overlay_canvas(loaded_ui_document(PANEL_DOC)).with_target_window(window);
        app.world.add_component(canvas, shown);
        canvas
    });
    (app, canvases)
}

/// The windows one update asks for. They are drawn then.
fn asked_for(app: &mut App) -> Vec<u64> {
    app.run_frame(FrameExecution::UpdateOnly);
    let asked = app.world.resource::<FrameDemand>().take_window_renders();
    app.run_frame(FrameExecution::RenderOnly);
    asked.into_iter().collect()
}

/// Run frames until one asks for no window.
fn settle(app: &mut App) {
    assert!((0..4).any(|_| asked_for(app).is_empty()), "the canvases never settle");
}

#[test]
fn an_update_asks_for_the_windows_whose_canvases_it_changed() {
    let (mut app, [_, second]) = two_window_app(FrameRenderMode::OnDemand);
    assert_eq!(asked_for(&mut app), [0, 1], "both canvases are new");
    settle(&mut app);
    assert_eq!(asked_for(&mut app), NONE, "nothing changed");

    app.world.despawn(second);
    assert_eq!(asked_for(&mut app), [1], "the canvas left the second window");
    assert_eq!(asked_for(&mut app), NONE);
}

#[test]
fn a_change_the_host_has_not_drawn_is_asked_for_again() {
    let (mut app, [_, second]) = two_window_app(FrameRenderMode::OnDemand);
    settle(&mut app);
    app.world.despawn(second);

    for _ in 0..2 {
        app.run_frame(FrameExecution::UpdateOnly);
        let asked = app.world.resource::<FrameDemand>().take_window_renders();
        assert_eq!(asked.into_iter().collect::<Vec<_>>(), [SECOND.value()]);
    }
}

#[test]
fn a_host_that_draws_every_frame_is_asked_for_no_window() {
    let (mut app, _) = two_window_app(FrameRenderMode::Continuous);

    assert_eq!(asked_for(&mut app), NONE);
}
