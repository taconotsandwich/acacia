//! Menu shortcuts routed as the macOS menu bar routes them: with Command as
//! the primary modifier. The editor driver routes them with Control on every
//! host, so these tests route each chord with Command before the driver's
//! frame reads it.

extern crate acacia_editor_app;
extern crate acacia_editor_ui;

#[path = "../../../../src/tests/editor_driver.rs"]
#[allow(dead_code)]
mod support;

use acacia_app::App;
use acacia_ui_mount::UIDocumentStore;
use acacia_window::{PRIMARY_WINDOW_ID, WindowEvent, WindowEventKind, WindowInputFrames, WindowMenus, Windows};
use support::{fixture, run_until_idle};

fn initialize_editor_registry() {
    acacia_editor_protocol::ensure_editor_registry_with(|registry| {
        acacia_editor_app::register(registry);
        acacia_editor_ui::register(registry);
        acacia_ui_editor::register(registry);
        acacia_rendering_editor::register(registry);
    });
}

/// Press `key` with Command held, routing it as the macOS menu bar does
/// before the frames that read it. Fails unless it is a menu shortcut.
fn command_chord(app: &mut App, key: &str) {
    let input = {
        let frames = app.world.resource_mut::<WindowInputFrames>();
        frames.begin_frame();
        for (control, pressed) in [("MetaLeft", true), (key, true), (key, false), ("MetaLeft", false)] {
            frames.ingest(&WindowEvent {
                id: PRIMARY_WINDOW_ID,
                kind: WindowEventKind::KeyboardInput {
                    control_path: format!("Keyboard/{control}"),
                    pressed,
                },
            });
        }
        frames.get(PRIMARY_WINDOW_ID).unwrap().clone()
    };
    let text_focused = app
        .world
        .resource::<Windows>()
        .get(PRIMARY_WINDOW_ID)
        .is_some_and(|state| state.text_input_enabled);
    assert!(
        app.world
            .resource_mut::<WindowMenus>()
            .route_shortcut(&input, text_focused, true),
        "Cmd+{key} is no menu shortcut"
    );
    run_until_idle(app);
}

fn palette_open(app: &App, entity: acacia_core::Entity) -> bool {
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    let dialog = document
        .resolve(
            &app.world,
            document.element_handle(&app.world, "command-palette-dialog").unwrap(),
        )
        .unwrap();
    let views = acacia_ui_mount::UIWorldViews::new(&app.world);
    views.tree(document).is_open_popup(dialog)
}

#[test]
fn command_k_opens_the_command_palette() {
    let (mut app, thread, entity) = fixture();
    run_until_idle(&mut app);
    assert!(!palette_open(&app, entity));
    command_chord(&mut app, "KeyK");
    assert!(palette_open(&app, entity));
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
