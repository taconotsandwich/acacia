use super::*;
use acacia_editor::{presentation::asset_structure::AssetStructurePanel, session::EditorSession};
use acacia_editor_ui::{
    dock::EditorDock,
    surfaces::{EditorSurfaces, SurfaceKind},
};
use acacia_ui_editor::session::UIEditing;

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
    let manifest_path = acacia_project::manifest::find_project_manifest(std::path::Path::new(&root)).unwrap();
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
    let mut editor_dock = app.world.resource_mut::<EditorDock>();
    let frame = editor_dock.frames.get_mut(&0).unwrap();
    let leaf = frame.leaves.iter_mut().find(|leaf| leaf.selected_panel == old).unwrap();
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
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        let tree = document.element_handle(&app.world, "asset-structure").unwrap();
        let item = document
            .collection_item_handle(
                &app.world,
                tree,
                &acacia_ui_mount::UISelectionKey::Text(row.id.clone()),
                "structure-row",
            )
            .unwrap();
        let rect = acacia_ui_mount::presentation_element_rect(&app.world, document, item).unwrap();
        [rect.x + rect.width.get() / 2.0, rect.y + rect.height.get() / 2.0]
    };
    click_at(&mut app, point);
    let snapshot = thread.handle().read().snapshot;
    assert_eq!(snapshot.presentation.structure_selection.element_id, row.id);
    assert_eq!(
        snapshot.presentation.inspector.asset_detail.selection.element_id,
        row.id
    );
    // Slint's mode row is four buttons, one per preview mode.
    let mode = menus::point(&app, entity, "preview-mode-overlay", None);
    click_at(&mut app, mode);
    assert_eq!(
        thread.handle().read().snapshot.presentation.ui_preview_mode,
        acacia_editor::presentation::preview::UIDocumentPreviewMode::Overlay
    );
    {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        for (mode, checked) in [("document", false), ("overlay", true)] {
            assert_eq!(
                acacia_ui_mount::presentation_binding(
                    document,
                    acacia_ui_api::UIBindingId::from_name(&format!("preview-mode-{mode}")),
                )
                .unwrap(),
                Some(acacia_ui_mount::UIBindingValue::boolean(checked)),
                "the active mode's radio is checked"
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
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        let reset = document.element_handle(&app.world, "preview-scale").unwrap();
        assert_eq!(
            acacia_ui_mount::presentation_text(&app.world, document, reset).unwrap(),
            "112%"
        );
        let surface = document.element_handle(&app.world, "asset-preview-surface").unwrap();
        let rect = acacia_ui_mount::presentation_element_rect(&app.world, document, surface).unwrap();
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
    assert_eq!((current.width, current.height), (target.width, target.height));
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
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    assert_eq!(
        acacia_ui_mount::presentation_text(
            &app.world,
            document,
            document.element_handle(&app.world, "preview-scale").unwrap(),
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
        let mut frames = app.world.resource_mut::<acacia_window::WindowInputFrames>();
        frames.begin_frame();
        frames.ingest(&acacia_window::WindowEvent {
            id: window,
            kind: acacia_window::WindowEventKind::PointerWheel {
                pointer: acacia_window::PointerId::MOUSE,
                kind: acacia_window::PointerKind::Mouse,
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
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        acacia_ui_mount::presentation_text(
            &app.world,
            document,
            document.element_handle(&app.world, "preview-scale").unwrap(),
        )
        .unwrap()
    };
    wheel(&mut app, acacia_core::engine::window_id_from_raw(9));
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
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    let field = document.element_handle(&app.world, "preview-source").unwrap();
    assert_eq!(
        acacia_ui_mount::presentation_text(&app.world, document, field).unwrap(),
        source
    );
    assert_eq!(std::fs::read_to_string(&stylesheet).unwrap(), source);
    assert!(
        !app.world
            .resource::<EditorSurfaces>()
            .targets
            .iter()
            .any(|target| matches!(target.kind, SurfaceKind::AssetPreview | SurfaceKind::AssetOverlay))
    );
    drop(store);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn sprite_preview_drag_edits_border_and_pivot_undoably() {
    use acacia_editor_host::sprite_preview::parse_sprite_preview_guides;

    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("sprite-preview");
    let root_for_thread = root.clone();
    let thread = SessionThread::spawn(move || {
        crate::initialize_editor_registry();
        EditorSession::create_project(&root_for_thread, None).unwrap();
        let manifest_path =
            acacia_project::manifest::find_project_manifest(std::path::Path::new(&root_for_thread)).unwrap();
        let mut manifest = std::fs::read_to_string(&manifest_path)
            .unwrap()
            .parse::<toml_edit::DocumentMut>()
            .unwrap();
        manifest["engine"]["packages"]["enabled"]
            .as_array_mut()
            .unwrap()
            .push("acacia-rendering");
        std::fs::write(&manifest_path, manifest.to_string()).unwrap();

        let tex_dir = root_for_thread.join("assets/textures");
        std::fs::create_dir_all(&tex_dir).unwrap();
        let img = image::RgbaImage::from_pixel(64, 64, image::Rgba([80, 120, 180, 255]));
        img.save(tex_dir.join("panel.png")).unwrap();

        let (_, mut session) = acacia_editor_host::project_init::open_project(&root_for_thread).unwrap();
        let asset_id = session
            .snapshot()
            .assets
            .iter()
            .find(|asset| asset.path == "assets/textures/panel.png")
            .expect("imported png asset")
            .id
            .clone();
        let kind_result = session.set_asset_field(&asset_id, "/asset_kind", "sprite");
        assert!(kind_result.is_success(), "{kind_result:?}");
        assert!(session.select_asset(&asset_id).is_success());
        session
    })
    .unwrap();
    let (mut app, thread, entity) = fixture_from(thread);
    show(&mut app, "viewport", "asset-preview");

    let input_rect = {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        let handle = document.element_handle(&app.world, "asset-preview-input").unwrap();
        acacia_ui_mount::presentation_element_rect(&app.world, document, handle).unwrap()
    };
    let rw = input_rect.width.get();
    let rh = input_rect.height.get();
    let fit = (rw / 64.0).min(rh / 64.0);
    let drawn = 64.0 * fit;
    let ox = input_rect.x + (rw - drawn) / 2.0;
    let oy = input_rect.y + (rh - drawn) / 2.0;

    let read_guides = || {
        let snap = thread.handle().read().snapshot;
        let asset = snap
            .assets
            .iter()
            .find(|asset| asset.path == "assets/textures/panel.png")
            .unwrap();
        parse_sprite_preview_guides(asset).expect("sprite preview guides")
    };
    assert_eq!(read_guides().border, [0.0, 0.0, 0.0, 0.0]);
    assert_eq!(read_guides().pivot, [0.5, 0.5]);

    // Drag left 9-slice border inward from 0 px to 12 px.
    let border_start = [ox + 1.0, oy + drawn * 0.25];
    let border_end = [ox + 12.0 * fit, oy + drawn * 0.25];
    pointer_frame(&mut app, border_start, true);
    pointer_frame(&mut app, border_end, true);
    pointer_frame(&mut app, border_end, false);
    run_until_idle(&mut app);
    assert_eq!(read_guides().border, [12.0, 0.0, 0.0, 0.0]);

    assert!(thread.handle().command(|s| s.undo()).unwrap().is_success());
    run_until_idle(&mut app);
    assert_eq!(read_guides().border, [0.0, 0.0, 0.0, 0.0]);

    // Drag pivot from center (0.5, 0.5) to top-left quadrant (0.25, 0.75).
    let pivot_start = [ox + drawn * 0.5, oy + drawn * 0.5];
    let pivot_end = [ox + drawn * 0.25, oy + drawn * 0.25];
    pointer_frame(&mut app, pivot_start, true);
    pointer_frame(&mut app, pivot_end, true);
    pointer_frame(&mut app, pivot_end, false);
    run_until_idle(&mut app);
    let moved_pivot = read_guides().pivot;
    assert!((moved_pivot[0] - 0.25).abs() < 0.02, "pivot={moved_pivot:?}");
    assert!((moved_pivot[1] - 0.75).abs() < 0.02, "pivot={moved_pivot:?}");

    assert!(thread.handle().command(|s| s.undo()).unwrap().is_success());
    run_until_idle(&mut app);
    assert_eq!(read_guides().pivot, [0.5, 0.5]);

    app.shutdown().unwrap();
    thread.stop().unwrap();
}
