use super::*;
use acacia_editor::{presentation::asset_structure::AssetStructurePanel, session::EditorSession};
use acacia_editor_ui::{
    dock::EditorDock,
    surfaces::{EditorSurfaces, SurfaceKind},
};
use acacia_ui_editor::session::UiEditing;

pub(super) fn project_fixture() -> (tempfile::TempDir, App, SessionThread, acacia_core::Entity) {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("preview");
    let thread = SessionThread::spawn(move || project_session(&root)).unwrap();
    let (app, thread, entity) = fixture_from(thread);
    (temp, app, thread, entity)
}

/// A project with the UI package enabled and one UI document selected.
pub(super) fn project_session(root: &std::path::Path) -> EditorSession {
    crate::initialize_editor_registry();
    EditorSession::create_project(root, None).unwrap();
    let manifest_path = root.join("acacia.toml");
    let mut manifest = std::fs::read_to_string(&manifest_path)
        .unwrap()
        .parse::<toml_edit::DocumentMut>()
        .unwrap();
    manifest["engine"]["packages"]["enabled"]
        .as_array_mut()
        .unwrap()
        .push("acacia-ui");
    std::fs::write(manifest_path, manifest.to_string()).unwrap();
    let (_, mut session) = acacia_editor_host::project_init::open_project(root).unwrap();
    let (result, path) = session.create_ui_document("Panel");
    assert!(result.is_success(), "{result:?}");
    let path = path.unwrap();
    let asset = session
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == path)
        .unwrap()
        .id
        .clone();
    assert!(session.select_asset(&asset).is_success());
    let (result, _) = session.insert_ui_document_template(&asset, "", "panel");
    assert!(result.is_success(), "{result:?}");
    session
}

pub(super) fn show(app: &mut App, old: &str, panel: &str) {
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

#[test]
fn structure_selection_drives_the_inspector_and_preview_modes_use_session_state() {
    let (_temp, mut app, thread, entity) = project_fixture();
    show(&mut app, "world-hierarchy", "asset-structure");
    show(&mut app, "viewport", "asset-preview");
    let panel = AssetStructurePanel::from_snapshot(&thread.handle().read().snapshot);
    assert!(!panel.rows.is_empty());
    let row = panel
        .rows
        .iter()
        .find(|row| !row.id.is_empty() && row.id != panel.selected_id)
        .unwrap();
    let point = {
        let store = app.world.resource::<UiDocumentStore>();
        let document = store.get(entity).unwrap();
        let tree = document.element_handle("asset-structure").unwrap();
        let item = document
            .collection_item_handle(
                tree,
                &acacia_ui_mount::UiSelectionKey::Text(row.id.clone()),
                "structure-row",
            )
            .unwrap();
        let rect = acacia_ui_mount::presentation_element_rect(&app.world, document, item).unwrap();
        [
            rect.x + rect.width.get() / 2.0,
            rect.y + rect.height.get() / 2.0,
        ]
    };
    click_at(&mut app, point);
    let snapshot = thread.handle().read().snapshot;
    assert_eq!(snapshot.presentation.structure_selection.element_id, row.id);
    assert_eq!(
        snapshot
            .presentation
            .inspector
            .asset_detail
            .selection
            .element_id,
        row.id
    );
    // Slint's mode row is four buttons, one per preview mode.
    let mode = menus::point(&app, entity, "preview-mode-overlay", None);
    click_at(&mut app, mode);
    assert_eq!(
        thread.handle().read().snapshot.presentation.ui_preview_mode,
        acacia_editor::presentation::preview::UiDocumentPreviewMode::Overlay
    );
    {
        let store = app.world.resource::<UiDocumentStore>();
        let document = store.get(entity).unwrap();
        for (mode, class) in [("document", ""), ("overlay", "active")] {
            assert_eq!(
                acacia_ui_mount::presentation_binding(
                    document,
                    acacia_ui_api::UiBindingId::from_name(&format!("preview-mode-{mode}")),
                )
                .unwrap(),
                Some(acacia_ui_mount::UiBindingValue::Text(class.into())),
                "the active mode's button is marked"
            );
        }
    }
    assert!(
        app.world
            .resource::<EditorSurfaces>()
            .targets
            .iter()
            .any(|target| target.kind == SurfaceKind::AssetPreview)
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn preview_zoom_keeps_render_resolution_stable_and_resets_for_a_new_asset() {
    let (_temp, mut app, thread, entity) = project_fixture();
    show(&mut app, "viewport", "asset-preview");
    let target = *app
        .world
        .resource::<EditorSurfaces>()
        .targets
        .iter()
        .find(|target| target.kind == SurfaceKind::AssetPreview)
        .unwrap();
    let zoom = menus::point(&app, entity, "preview-zoom-in", None);
    click_at(&mut app, zoom);
    let (width, height) = {
        let store = app.world.resource::<UiDocumentStore>();
        let document = store.get(entity).unwrap();
        let reset = document.element_handle("preview-scale").unwrap();
        assert_eq!(
            acacia_ui_mount::presentation_text(document, reset).unwrap(),
            "112%"
        );
        let surface = document.element_handle("asset-preview-surface").unwrap();
        let rect =
            acacia_ui_mount::presentation_element_rect(&app.world, document, surface).unwrap();
        (rect.width.get(), rect.height.get())
    };
    assert!(width > target.width && height > target.height);
    let current = *app
        .world
        .resource::<EditorSurfaces>()
        .targets
        .iter()
        .find(|target| target.kind == SurfaceKind::AssetPreview)
        .unwrap();
    assert_eq!(
        (current.width, current.height),
        (target.width, target.height)
    );
    thread
        .handle()
        .with_session(|session| {
            let (result, path) = session.create_ui_document("Second");
            assert!(result.is_success(), "{result:?}");
            let asset = session
                .snapshot()
                .assets
                .iter()
                .find(|asset| Some(&asset.path) == path.as_ref())
                .unwrap()
                .id
                .clone();
            assert!(session.select_asset(&asset).is_success());
        })
        .unwrap();
    run_until_idle(&mut app);
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(entity).unwrap();
    assert_eq!(
        acacia_ui_mount::presentation_text(
            document,
            document.element_handle("preview-scale").unwrap()
        )
        .unwrap(),
        "100%"
    );
    drop(store);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn preview_wheel_zoom_is_owned_by_the_hovered_window() {
    let (_temp, mut app, thread, entity) = project_fixture();
    show(&mut app, "viewport", "asset-preview");
    let point = menus::point(&app, entity, "asset-preview-input", None);
    pointer_frame(&mut app, point, false);
    run_until_idle(&mut app);
    let wheel = |app: &mut App, window| {
        let frames = app.world.resource_mut::<acacia_window::WindowInputFrames>();
        frames.begin_frame();
        frames.ingest(&acacia_window::WindowEvent {
            id: window,
            kind: acacia_window::WindowEventKind::PointerWheel {
                pointer: acacia_window::WindowPointerId::MOUSE,
                kind: acacia_window::WindowPointerKind::Mouse,
                unit: acacia_window::WindowWheelUnit::Lines,
                phase: acacia_window::WindowWheelPhase::Moved,
                delta_x: 0.0,
                delta_y: 1.0,
            },
        });
        app.update();
        app.world
            .resource_mut::<acacia_window::WindowInputFrames>()
            .begin_frame();
        run_until_idle(app);
    };
    let scale = |app: &App| {
        let store = app.world.resource::<UiDocumentStore>();
        let document = store.get(entity).unwrap();
        acacia_ui_mount::presentation_text(
            document,
            document.element_handle("preview-scale").unwrap(),
        )
        .unwrap()
    };
    wheel(&mut app, acacia_window::WindowId(9));
    assert_eq!(scale(&app), "100%");
    // A line up zooms in a step, the way Slint's preview takes a wheel.
    wheel(&mut app, PRIMARY_WINDOW_ID);
    assert_eq!(scale(&app), "112%");
    pointer_frame(&mut app, [1.0, 1.0], false);
    run_until_idle(&mut app);
    wheel(&mut app, PRIMARY_WINDOW_ID);
    assert_eq!(scale(&app), "112%");
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn stylesheet_preview_displays_read_only_source_without_a_render_surface() {
    let (temp, mut app, thread, entity) = project_fixture();
    let stylesheet = temp.path().join("preview/assets/ui/preview.css");
    let source = "button { color: #123456; }\n";
    std::fs::write(&stylesheet, source).unwrap();
    thread
        .handle()
        .with_session(|session| {
            let result = session.register_asset("assets/ui/preview.css");
            assert!(result.is_success(), "{result:?}");
            let result = session.refresh_assets();
            assert!(result.is_success(), "{result:?}");
            let asset = session
                .snapshot()
                .assets
                .iter()
                .find(|asset| asset.path == "assets/ui/preview.css")
                .unwrap()
                .id
                .clone();
            assert!(session.select_asset(&asset).is_success());
        })
        .unwrap();
    show(&mut app, "viewport", "asset-preview");
    let field = menus::point(&app, entity, "preview-source", None);
    click_at(&mut app, field);
    viewport::keys(
        &mut app,
        &[
            ("KeyA", true),
            ("KeyA", false),
            ("Backspace", true),
            ("Backspace", false),
        ],
    );
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(entity).unwrap();
    let field = document.element_handle("preview-source").unwrap();
    assert_eq!(
        acacia_ui_mount::presentation_text(document, field).unwrap(),
        source
    );
    assert_eq!(std::fs::read_to_string(&stylesheet).unwrap(), source);
    assert!(
        !app.world
            .resource::<EditorSurfaces>()
            .targets
            .iter()
            .any(|target| matches!(
                target.kind,
                SurfaceKind::AssetPreview | SurfaceKind::AssetOverlay
            ))
    );
    drop(store);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
