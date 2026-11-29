//! The shell's test helpers the Graph panel's 3D animation tests use, and the
//! Animation panel's 3D preview tests beside them.

use acacia_app::App;
use acacia_editor_host::session_thread::SessionThread;
use acacia_editor_ui::dock::EditorDock;
use acacia_graph_editor::session::GraphEditing;
use acacia_ui_api::{UiCollectionFieldId, UiCollectionId};
use acacia_ui_mount::UiDocumentStore;
use acacia_window::{
    PRIMARY_WINDOW_ID, WindowEvent, WindowEventKind, WindowInputFrames, WindowTextEvent,
};

use crate::editor_driver::{host_frame, run_until_idle, service_fixture_with};

/// A project with `packages` enabled whose graph, which `bytes` hold, is open
/// in the Graph panel.
pub(crate) fn project_fixture_packages(
    bytes: &[u8],
    packages: &[&str],
) -> (
    tempfile::TempDir,
    App,
    SessionThread,
    acacia_core::Entity,
    std::path::PathBuf,
) {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("graph");
    acacia_editor::session::EditorSession::create_project(&root, None).unwrap();
    let manifest_path = root.join("acacia.toml");
    let mut manifest: toml::Table =
        toml::from_str(&std::fs::read_to_string(&manifest_path).unwrap()).unwrap();
    let enabled = manifest["engine"]["packages"]["enabled"]
        .as_array_mut()
        .unwrap();
    for package in packages {
        enabled.push(toml::Value::from(*package));
    }
    std::fs::write(&manifest_path, toml::to_string(&manifest).unwrap()).unwrap();
    let (_, mut session) = acacia_editor_host::project_init::open_project(&root).unwrap();
    let source = root.join("assets/graphs/example.acaciadata");
    std::fs::create_dir_all(source.parent().unwrap()).unwrap();
    std::fs::write(&source, bytes).unwrap();
    let registered = session.register_asset("assets/graphs/example.acaciadata");
    assert!(registered.is_success(), "{registered:?}");
    let asset = session
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/graphs/example.acaciadata")
        .unwrap()
        .id
        .clone();
    assert!(session.select_asset(&asset).is_success());
    assert!(session.graphs().graph_snapshot().is_some());
    session
        .graphs_mut()
        .set_graph_viewport([-200.0, -200.0], 1.0);
    let (mut app, thread, entity) = service_fixture_with(session);
    show(&mut app, "viewport", "graph");
    run_until_idle(&mut app);
    (temp, app, thread, entity, source)
}

/// Select `panel` in the dock leaf that shows `old`.
pub(crate) fn show(app: &mut App, old: &str, panel: &str) {
    let frame = app
        .world
        .resource_mut::<EditorDock>()
        .frames
        .get_mut(&0)
        .unwrap();
    let leaf = frame
        .leaves
        .iter_mut()
        .find(|leaf| leaf.selected_panel == old)
        .unwrap();
    leaf.selected_panel = panel.into();
    run_until_idle(app);
}

pub(crate) fn pointer_frame(app: &mut App, position: [f32; 2], pressed: bool) {
    let frames = app.world.resource_mut::<WindowInputFrames>();
    frames.begin_frame();
    frames.drive_pointer(
        PRIMARY_WINDOW_ID,
        position,
        if pressed { &["LeftButton"] } else { &[] },
    );
    host_frame(app);
}

pub(crate) fn click_at(app: &mut App, position: [f32; 2]) {
    pointer_frame(app, position, true);
    pointer_frame(app, position, false);
    run_until_idle(app);
}

/// Click a field, select what it holds and type `value` over it.
pub(crate) fn type_at(app: &mut App, position: [f32; 2], value: &str) {
    click_at(app, position);
    viewport::keys(app, &[("End", true), ("End", false)]);
    viewport::keys(
        app,
        &[
            ("ShiftLeft", true),
            ("Home", true),
            ("Home", false),
            ("ShiftLeft", false),
        ],
    );
    let frames = app.world.resource_mut::<WindowInputFrames>();
    frames.begin_frame();
    frames.ingest(&WindowEvent {
        id: PRIMARY_WINDOW_ID,
        kind: WindowEventKind::Text(WindowTextEvent::Committed(value.into())),
    });
    app.update();
    app.world.resource_mut::<WindowInputFrames>().begin_frame();
    run_until_idle(app);
}

pub(crate) fn undo(thread: &SessionThread) {
    thread.handle().command(|session| session.undo()).unwrap();
}

pub(crate) fn item(
    app: &App,
    entity: acacia_core::Entity,
    collection: &str,
    key: &str,
    local: &str,
) -> acacia_ui_api::UiElementId {
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(entity).unwrap();
    document
        .collection_item_handle(
            document.element_handle(collection).unwrap(),
            &acacia_ui_mount::UiSelectionKey::Text(key.into()),
            local,
        )
        .unwrap()
}

pub(crate) fn rect(
    app: &App,
    entity: acacia_core::Entity,
    element: acacia_ui_api::UiElementId,
) -> [f32; 4] {
    let store = app.world.resource::<UiDocumentStore>();
    let rect =
        acacia_ui_mount::presentation_element_rect(&app.world, store.get(entity).unwrap(), element)
            .unwrap();
    [rect.x, rect.y, rect.width.get(), rect.height.get()]
}

pub(crate) fn center(
    app: &App,
    entity: acacia_core::Entity,
    element: acacia_ui_api::UiElementId,
) -> [f32; 2] {
    let bounds = rect(app, entity, element);
    [bounds[0] + bounds[2] / 2.0, bounds[1] + bounds[3] / 2.0]
}

/// Whether the field picker is open.
pub(crate) fn is_open(app: &App, entity: acacia_core::Entity) -> bool {
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(entity).unwrap();
    document.view().is_open_popup(
        document
            .resolve(document.element_handle("field-picker-popup").unwrap())
            .unwrap(),
    )
}

pub(crate) fn rows(
    app: &App,
    canvas: acacia_core::Entity,
    name: &str,
) -> Vec<acacia_ui_mount::UiCollectionRecord> {
    let store = app.world.resource::<UiDocumentStore>();
    acacia_ui_mount::presentation_collection(
        store.get(canvas).unwrap(),
        UiCollectionId::from_name(name),
    )
    .unwrap()
}

/// The text a row of `group` shows in `field`.
pub(crate) fn row_text(
    app: &App,
    entity: acacia_core::Entity,
    group: &str,
    key: &str,
    field: &str,
) -> String {
    let rows = rows(app, entity, group);
    let row = rows
        .iter()
        .find(|row| row.key == acacia_ui_mount::UiSelectionKey::Text(key.into()))
        .unwrap_or_else(|| panic!("{group} has no row {key}"));
    match row.field(UiCollectionFieldId::from_name(field)) {
        Some(acacia_ui_mount::UiBindingValue::Text(text)) => text.clone(),
        other => panic!("{group} row {key} field {field}: {other:?}"),
    }
}

pub(crate) mod viewport {
    use super::*;

    pub(crate) fn keys(app: &mut App, edges: &[(&str, bool)]) {
        let frames = app.world.resource_mut::<WindowInputFrames>();
        frames.begin_frame();
        for (key, pressed) in edges {
            frames.ingest(&WindowEvent {
                id: PRIMARY_WINDOW_ID,
                kind: WindowEventKind::KeyboardInput {
                    control_path: format!("Keyboard/{key}"),
                    pressed: *pressed,
                },
            });
        }
        run_until_idle(app);
    }
}
