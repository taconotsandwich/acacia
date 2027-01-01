extern crate acacia_editor_app;
extern crate acacia_editor_ui;
// The package editor whose extensions the tests of linked editor code run.
extern crate acacia_package_editor_fixture;

mod driver;
mod framework;

mod component_icons;
mod component_picker_icons;
mod hierarchy_icons;
mod inspector_actions;
mod inspector_attributes;
mod inspector_chrome;
mod inspector_drafts;
mod inspector_header;
mod inspector_instance_scripts;
mod inspector_redesign;
mod tree_input;

use acacia_app::App;
use acacia_editor_host::{
    project_init::empty_editor,
    session_thread::{SessionHandle, SessionThread},
};
use acacia_ui_mount::{UICanvas, UIDocumentStore};
use acacia_window::{PRIMARY_WINDOW_ID, WindowState, Windows};

#[path = "../../src/tests/editor_driver.rs"]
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

/// [`service_fixture_with`] whose services can run the package editors this
/// binary links, in the editor's process as the shell's services do.
fn linked_service_fixture_with(
    session: acacia_editor::session::EditorSession,
) -> (App, SessionThread, acacia_core::Entity) {
    fixture_from(service_thread_with(
        session,
        acacia_editor::dock::controller::DockState::new(),
        |services| services.with_linked_editors(std::rc::Rc::new(acacia_editor_rs::LinkedEditorSession::default())),
    ))
}

/// The plugin of `acacia-package-editor-fixture`.
const FIXTURE_PLUGIN: &str = "acacia_package_editor_fixture";

/// Load the editor extensions of `project` on `thread`, whose services come
/// from `linked_service_fixture_with`, with the fixture package editor
/// running.
fn install_fixture_editor(thread: &SessionThread, project: &std::path::Path) {
    let project = project.to_owned();
    thread
        .handle()
        .with_services(move |services| {
            acacia_editor_host::editor_services::fixture::install_linked_editors(services, &project, &[FIXTURE_PLUGIN])
        })
        .unwrap();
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
    app.world.resource_scope::<UIDocumentStore, _>(|world, mut store| {
        let document = store.get_mut(entity).unwrap();
        acacia_ui_mount::set_presentation_text(world, document, source.node, value).unwrap();
        let mut queue = world
            .resources()
            .borrow_mut::<acacia_events::EngineEventQueue>()
            .unwrap();
        queue.begin_frame();
        let mut stream = acacia_ui_mount::UIActionSink::new(&mut queue);
        assert!(stream.push_mounted(
            world,
            document,
            entity,
            source.clone(),
            acacia_core::WindowId::PRIMARY,
            acacia_ui_api::UIEventKey::input(acacia_ui_api::UIPropertyId::TEXT),
            acacia_ui_api::UIActionModifiers::NONE,
            acacia_ui_api::UIActionPayload::new(acacia_ui_api::UIActionPayloadData::Value(
                acacia_ui_api::UIValue::Text(value.to_owned())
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
            acacia_core::WindowId::PRIMARY,
            key,
            acacia_ui_api::UIActionModifiers::NONE,
            acacia_ui_api::UIActionPayload::new(acacia_ui_api::UIActionPayloadData::Command(
                acacia_ui_api::UIActionCommand {
                    action: acacia_ui_api::UIActionId::from_name("submit"),
                    argument: None,
                }
            ))
        ));
    }
    while acacia_ui_mount::action_events::dispatch::dispatch_next(&mut app.world).is_some() {}
    run_until_idle(app);
}

mod activity;
mod component_guis;
mod curve_controls;
mod dock;
mod dock_gestures;
mod dock_view;
mod field_drawers;
mod managed_windows;
mod presentation_helpers;
mod session_presentation;
mod window_fixture;

mod profiler;
mod ui_spikes;

mod asset_actions;
mod asset_browser;
mod browser;

mod notifications;

mod context_keys;
mod menu_items;
mod menu_keys;
mod menus;
mod shortcut_precedence;
mod shortcut_scope;

mod projects;

mod authoring;
mod extension_focus;
mod extension_shortcuts;

mod modal;

mod viewport;
mod viewport_chrome;
mod viewport_overlays;

mod asset_preview;

mod ui_designer;

mod ui_documents;

mod structure_editing;

mod tree_drag;

mod asset_drag;

mod hierarchy;
mod hierarchy_rows;

mod pickers;

mod field_focus;
mod fields;
mod settings;

mod command_palette;
mod shell;

mod build;

mod game_input;
mod play_games;
mod play_plans;
mod script_builds;
mod transport;

mod tooltips;

mod press_focus;

mod typing;

mod press_commit;

fn initialize_editor_registry() {
    acacia_editor_protocol::ensure_editor_registry_with(|registry| {
        acacia_editor_app::register(registry);
        acacia_editor_ui::register(registry);
        acacia_ui_editor::register(registry);
        acacia_rendering_editor::register(registry);
    });
}
