extern crate acacia_editor_app;
extern crate acacia_editor_ui;

#[path = "editor/driver.rs"]
mod driver;
#[path = "editor/framework.rs"]
mod framework;

#[path = "editor/component_icons.rs"]
mod component_icons;
#[path = "editor/component_picker_icons.rs"]
mod component_picker_icons;
#[path = "editor/hierarchy_icons.rs"]
mod hierarchy_icons;
#[path = "editor/inspector_actions.rs"]
mod inspector_actions;
#[path = "editor/inspector_attributes.rs"]
mod inspector_attributes;
#[path = "editor/inspector_chrome.rs"]
mod inspector_chrome;
#[path = "editor/inspector_drafts.rs"]
mod inspector_drafts;
#[path = "editor/inspector_header.rs"]
mod inspector_header;
#[path = "editor/inspector_instance_scripts.rs"]
mod inspector_instance_scripts;
#[path = "editor/inspector_redesign.rs"]
mod inspector_redesign;
#[path = "editor/tree_input.rs"]
mod tree_input;

use acacia_app::App;
use acacia_editor_host::{
    project_init::empty_editor,
    session_thread::{SessionHandle, SessionThread},
};
use acacia_ui_mount::{UICanvas, UIDocumentStore};
use acacia_window::{PRIMARY_WINDOW_ID, WindowState, Windows};

#[path = "../../../../src/tests/editor_driver.rs"]
#[allow(dead_code)]
mod support;
use support::*;

/// The primary modifier of the keys the editor reads itself, such as Select
/// All in a text field or a row click that adds to the selection: Command on
/// macOS and Control elsewhere. Menu shortcuts take Control on every host,
/// as the driver routes them.
const PRIMARY_MODIFIER: &str = if cfg!(target_os = "macos") {
    "MetaLeft"
} else {
    "ControlLeft"
};

fn pointer_frame(app: &mut App, position: [f32; 2], pressed: bool) {
    let frames = app.world.resource_mut::<acacia_window::WindowInputFrames>();
    frames.begin_frame();
    frames.drive_pointer(PRIMARY_WINDOW_ID, position, if pressed { &["LeftButton"] } else { &[] });
    host_frame(app);
}

fn click_at(app: &mut App, position: [f32; 2]) {
    pointer_frame(app, position, true);
    pointer_frame(app, position, false);
    run_until_idle(app);
}

/// Where paint draws an edge `x` layout pixels into the primary window: on
/// the nearest edge of the window's device pixels, halves up. Layout keeps
/// fractions, and the f32 sums that place two boxes in the window can leave
/// edges that meet a few bits apart; paint puts them on one pixel edge.
fn painted_edge(app: &App, x: f32) -> f32 {
    let scale = app
        .world
        .resource::<Windows>()
        .get(PRIMARY_WINDOW_ID)
        .unwrap()
        .scale_factor as f32;
    (x * scale + 0.5).floor() / scale
}

/// Give the window focus or take it away, as the platform reports either.
fn window_focus(app: &mut App, focused: bool) {
    app.world
        .resource_mut::<acacia_window::WindowInputFrames>()
        .ingest(&acacia_window::WindowEvent {
            id: PRIMARY_WINDOW_ID,
            kind: acacia_window::WindowEventKind::Focused(focused),
        });
}

fn position_source(app: &App, thread: &SessionThread, entity: acacia_core::Entity) -> acacia_ui_mount::UIActionSource {
    let snapshot = thread.handle().read();
    let structure =
        acacia_editor::presentation::asset_structure::AssetStructurePanel::from_snapshot(&snapshot.snapshot);
    let panel = acacia_editor::presentation::inspector::InspectorPanel::from_snapshot(&snapshot.snapshot, &structure);
    let row = panel
        .rows
        .iter()
        .find(|row| row.field_key == "position")
        .unwrap_or_else(|| panic!("position field missing: {:?}", panel.rows));
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    let view = document.element_handle(&app.world, "inspector-fields").unwrap();
    let field = document
        .collection_item_handle(
            &app.world,
            view,
            &acacia_ui_mount::UISelectionKey::Text(row.key.clone()),
            "field-channel-0",
        )
        .unwrap();
    acacia_ui_mount::UIActionSource::new(&app.world, document, document.resolve(&app.world, field).unwrap())
}

fn type_field(app: &mut App, entity: acacia_core::Entity, source: &acacia_ui_mount::UIActionSource, value: &str) {
    app.world.resource_scope::<UIDocumentStore, _>(|world, store| {
        let document = store.get_mut(entity).unwrap();
        acacia_ui_mount::set_presentation_text(world, document, source.element, value).unwrap();
        let mut queue = world
            .resources()
            .borrow_mut::<acacia_events::EngineEventQueue>()
            .unwrap();
        queue.begin_frame();
        let mut stream = acacia_ui_mount::UIActionSink::new(&mut queue);
        let value = stream.push_text(value).unwrap();
        assert!(stream.push_mounted(
            world,
            document,
            entity,
            source.clone(),
            0,
            acacia_ui_api::UIEventKey::input(acacia_ui_api::UIPropertyId::TEXT),
            acacia_ui_api::UIActionModifiers::EMPTY,
            acacia_ui_api::UIActionPayload::new(acacia_ui_api::UIActionPayloadData::Value(
                acacia_ui_api::UIValue::text(value)
            ))
        ));
    });
    while acacia_ui_mount::action_events::dispatch::dispatch_next(&mut app.world).is_some() {}
    run_until_idle(app);
}

fn submit_field(app: &mut App, entity: acacia_core::Entity, source: acacia_ui_mount::UIActionSource) {
    finish_field(
        app,
        entity,
        source,
        acacia_ui_api::UIEventId::Submit.at(acacia_ui_api::UIEventPhase::End),
    );
}

fn finish_field(
    app: &mut App,
    entity: acacia_core::Entity,
    source: acacia_ui_mount::UIActionSource,
    key: acacia_ui_api::UIEventKey,
) {
    {
        let store = app.world.resources().borrow::<UIDocumentStore>().unwrap();
        let document = store.get(entity).unwrap();
        let mut queue = app
            .world
            .resources()
            .borrow_mut::<acacia_events::EngineEventQueue>()
            .unwrap();
        queue.begin_frame();
        let mut stream = acacia_ui_mount::UIActionSink::new(&mut queue);
        assert!(stream.push_mounted(
            &app.world,
            document,
            entity,
            source,
            0,
            key,
            acacia_ui_api::UIActionModifiers::EMPTY,
            acacia_ui_api::UIActionPayload::new(acacia_ui_api::UIActionPayloadData::Command(
                acacia_ui_api::UIActionCommand {
                    action: acacia_ui_api::UIActionId::from_name("submit"),
                    argument: acacia_ui_api::UIOptionValue::none()
                }
            ))
        ));
    }
    while acacia_ui_mount::action_events::dispatch::dispatch_next(&mut app.world).is_some() {}
    run_until_idle(app);
}

#[path = "editor/activity.rs"]
mod activity;
#[path = "editor/component_guis.rs"]
mod component_guis;
#[path = "editor/curve_controls.rs"]
mod curve_controls;
#[path = "editor/dock.rs"]
mod dock;
#[path = "editor/dock_gestures.rs"]
mod dock_gestures;
#[path = "editor/dock_view.rs"]
mod dock_view;
#[path = "editor/field_drawers.rs"]
mod field_drawers;
#[path = "editor/managed_windows.rs"]
mod managed_windows;
#[path = "editor/presentation_helpers.rs"]
mod presentation_helpers;
#[path = "editor/session_presentation.rs"]
mod session_presentation;
#[path = "editor/window_fixture.rs"]
mod window_fixture;

#[path = "editor/profiler.rs"]
mod profiler;
#[path = "editor/ui_spikes.rs"]
mod ui_spikes;

#[path = "editor/asset_actions.rs"]
mod asset_actions;
#[path = "editor/asset_browser.rs"]
mod asset_browser;
#[path = "editor/browser.rs"]
mod browser;

#[path = "editor/notifications.rs"]
mod notifications;

#[path = "editor/context_keys.rs"]
mod context_keys;
#[path = "editor/menu_items.rs"]
mod menu_items;
#[path = "editor/menu_keys.rs"]
mod menu_keys;
#[path = "editor/menus.rs"]
mod menus;
#[path = "editor/shortcut_precedence.rs"]
mod shortcut_precedence;
#[path = "editor/shortcut_scope.rs"]
mod shortcut_scope;

#[path = "editor/projects.rs"]
mod projects;

#[path = "editor/authoring.rs"]
mod authoring;
#[path = "editor/extension_focus.rs"]
mod extension_focus;
#[path = "editor/extension_shortcuts.rs"]
mod extension_shortcuts;

#[path = "editor/modal.rs"]
mod modal;

#[path = "editor/rust_plugins.rs"]
mod rust_plugins;
#[path = "editor/viewport.rs"]
mod viewport;
#[path = "editor/viewport_chrome.rs"]
mod viewport_chrome;
#[path = "editor/viewport_overlays.rs"]
mod viewport_overlays;

#[path = "editor/asset_preview.rs"]
mod asset_preview;

#[path = "editor/ui_designer.rs"]
mod ui_designer;

#[path = "editor/ui_documents.rs"]
mod ui_documents;

#[path = "editor/structure_editing.rs"]
mod structure_editing;

#[path = "editor/tree_drag.rs"]
mod tree_drag;

#[path = "editor/asset_drag.rs"]
mod asset_drag;

#[path = "editor/hierarchy.rs"]
mod hierarchy;
#[path = "editor/hierarchy_rows.rs"]
mod hierarchy_rows;

#[path = "editor/pickers.rs"]
mod pickers;

#[path = "editor/field_focus.rs"]
mod field_focus;
#[path = "editor/fields.rs"]
mod fields;
#[path = "editor/settings.rs"]
mod settings;

#[path = "editor/command_palette.rs"]
mod command_palette;
#[path = "editor/shell.rs"]
mod shell;

#[path = "editor/build.rs"]
mod build;

#[path = "editor/game_input.rs"]
mod game_input;
#[path = "editor/transport.rs"]
mod transport;

#[path = "editor/tooltips.rs"]
mod tooltips;

#[path = "editor/press_focus.rs"]
mod press_focus;

#[path = "editor/typing.rs"]
mod typing;

#[path = "editor/press_commit.rs"]
mod press_commit;

fn initialize_editor_registry() {
    acacia_editor_protocol::ensure_editor_registry_with(|registry| {
        acacia_editor_app::register(registry);
        acacia_editor_ui::register(registry);
        acacia_ui_editor::register(registry);
        acacia_rendering_editor::register(registry);
    });
}
