//! A frame drawn without an update, as a paused editor repaints its Game
//! View at a new size or a window redraws after a resize, paints each canvas
//! laid out for the surface it is drawn on.

use super::*;

const HUD_DOC: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#hud { width: 25%; height: 10px; }
</style></head><body><div id="hud"></div></body></html>"#;

/// How wide the HUD is laid out on the canvas.
fn hud_width(app: &App, canvas: Entity) -> f32 {
    let store = app.world.resource::<UiDocumentStore>();
    let state = store.get(canvas).expect("the canvas mounted");
    let hud = state
        .dom()
        .query_selector("#hud")
        .expect("the document has a HUD");
    state.layout_rect(hud).expect("the HUD is laid out").width
}

#[test]
fn a_frame_drawn_without_an_update_lays_canvases_out_for_the_resized_window() {
    let mut app = App::new();
    app.add_resource(WindowState {
        width: 200,
        height: 200,
        scale_factor: 1.0,
        ..WindowState::default()
    });
    app.add_resource(InputResource::new());
    app.add_plugin(UiPlugin);
    let canvas = app.world.spawn();
    app.world
        .add_component(canvas, overlay_canvas(loaded_ui_document(HUD_DOC)));
    app.run_frame(FrameExecution::UpdateOnly);
    assert_eq!(hud_width(&app, canvas), 50.0);

    {
        let window = app.world.resource_mut::<WindowState>();
        window.width = 400;
        window.height = 100;
        window.resized = true;
    }
    app.run_frame(FrameExecution::RenderOnly);

    let laid_out_for = app
        .world
        .resource::<UiDocumentStore>()
        .get(canvas)
        .expect("the canvas mounted")
        .last_layout_size;
    assert_eq!(
        laid_out_for,
        Some([400.0, 100.0]),
        "the frame painted the canvas laid out for the window before it resized"
    );
    assert_eq!(hud_width(&app, canvas), 100.0);
}
