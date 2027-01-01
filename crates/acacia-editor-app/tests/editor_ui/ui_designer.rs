use super::*;
use acacia_editor::presentation::asset_structure::AssetStructurePanel;
use acacia_editor_ui::surfaces::EditorSurfaces;
use acacia_ui_mount::UICanvasMount;

fn mounted_designer_canvas(app: &App, host: acacia_core::Entity) -> acacia_core::Entity {
    let surfaces = app.world.resource::<EditorSurfaces>();
    let canvas = surfaces.ui_designer.snapshot.mounted_canvas.unwrap_or_else(|| {
        let store = app.world.resource::<UIDocumentStore>();
        let has_el = store
            .get(host)
            .and_then(|d| d.element_handle(&app.world, "ui-designer-canvas"))
            .is_some();
        panic!(
            "embedded UI designer canvas should be mounted; hooks={}, frontends={}, has_el={}, bridge={:?}",
            acacia_editor_ui::managed_windows::SHELL_WORLD_HOOKS.len(),
            acacia_editor_ui::managed_windows::WINDOW_FRONTENDS.len(),
            has_el,
            surfaces.ui_designer
        )
    });
    let mount = app
        .world
        .get_component::<UICanvasMount>(canvas)
        .expect("designer canvas should carry UICanvasMount");
    assert_eq!(mount.host(), host);
    let store = app.world.resource::<UIDocumentStore>();
    let host_doc = store.get(host).unwrap();
    assert_eq!(
        mount.element(),
        host_doc.element_handle(&app.world, "ui-designer-canvas").unwrap()
    );
    canvas
}

fn designer_element_canvas_rect(app: &App, designer_canvas: acacia_core::Entity, id: &str) -> [f32; 4] {
    let store = app.world.resource::<UIDocumentStore>();
    let doc = store.get(designer_canvas).unwrap();
    let views = acacia_ui_mount::UIWorldViews::new(&app.world);
    let view = views.tree(doc);
    let idx = view
        .pre_order()
        .find(|&entity| view.local_id(entity) == Some(id))
        .unwrap_or_else(|| panic!("missing element '{id}' in designer canvas"));
    let rect = doc.layout_rect(&app.world, idx).expect("element should be laid out");
    [rect.x(), rect.y(), rect.width(), rect.height()]
}

fn host_element_window_rect(app: &App, host: acacia_core::Entity, name: &str) -> [f32; 4] {
    let store = app.world.resource::<UIDocumentStore>();
    let doc = store.get(host).unwrap();
    let el = doc.element_handle(&app.world, name).unwrap();
    let rect = acacia_ui_mount::presentation_element_rect(&app.world, doc, el).unwrap();
    [rect.x, rect.y, rect.width.get(), rect.height.get()]
}

fn canvas_to_window_point(app: &App, host: acacia_core::Entity, canvas_pt: [f32; 2]) -> [f32; 2] {
    let artboard = host_element_window_rect(app, host, "ui-designer-canvas");
    let scale_x = artboard[2] / 960.0;
    let scale_y = artboard[3] / 448.0;
    [
        artboard[0] + canvas_pt[0] * scale_x,
        artboard[1] + canvas_pt[1] * scale_y,
    ]
}

fn drag_window_points(app: &mut App, from: [f32; 2], to: [f32; 2]) {
    pointer_frame(app, from, true);
    let mid = [(from[0] + to[0]) * 0.5, (from[1] + to[1]) * 0.5];
    pointer_frame(app, mid, true);
    pointer_frame(app, to, true);
    pointer_frame(app, to, false);
    run_until_idle(app);
}

#[test]
fn embedded_canvas_mounts_linked_css_selects_elements_and_isolates_child_input() {
    let (temp, mut app, thread, host) = asset_preview::project_fixture();
    let snapshot = thread.handle().read().snapshot;
    let asset = snapshot
        .assets
        .iter()
        .find(|entry| entry.id == snapshot.selected_asset_id)
        .unwrap()
        .clone();
    let doc_file = temp.path().join("preview").join(&asset.path);
    let css_file = doc_file.parent().unwrap().join("designer.css");
    std::fs::write(&css_file, "#button { width: 148px; height: 46px; }\n").unwrap();
    let markup = std::fs::read_to_string(&doc_file).unwrap().replace(
        "<head>",
        "<head>\n    <link rel=\"stylesheet\" href=\"designer.css\" />",
    );
    std::fs::write(&doc_file, markup).unwrap();
    thread
        .handle()
        .with_session(|session| {
            assert!(session.register_asset("assets/ui/designer.css").is_success());
            assert!(session.refresh_assets().is_success());
            assert!(session.select_asset_structure_row("panel-root").is_success());
        })
        .unwrap();

    asset_preview::show(&mut app, "viewport", "asset-preview");
    let designer_canvas = mounted_designer_canvas(&app, host);

    let btn_canvas_rect = designer_element_canvas_rect(&app, designer_canvas, "button");
    assert!((btn_canvas_rect[2] - 148.0).abs() < 0.5, "{btn_canvas_rect:?}");
    assert!((btn_canvas_rect[3] - 46.0).abs() < 0.5, "{btn_canvas_rect:?}");

    let btn_center = canvas_to_window_point(
        &app,
        host,
        [
            btn_canvas_rect[0] + btn_canvas_rect[2] * 0.5,
            btn_canvas_rect[1] + btn_canvas_rect[3] * 0.5,
        ],
    );
    click_at(&mut app, btn_center);

    let snap = thread.handle().read().snapshot;
    assert_eq!(snap.presentation.structure_selection.element_id, "button");
    assert_eq!(snap.presentation.inspector.asset_detail.selection.element_id, "button");

    // Selection overlay aligns with projected canvas element bounds.
    let sel_win = host_element_window_rect(&app, host, "ui-designer-selection");
    let expected_tl = canvas_to_window_point(&app, host, [btn_canvas_rect[0], btn_canvas_rect[1]]);
    let expected_br = canvas_to_window_point(
        &app,
        host,
        [
            btn_canvas_rect[0] + btn_canvas_rect[2],
            btn_canvas_rect[1] + btn_canvas_rect[3],
        ],
    );
    assert!(
        (sel_win[0] - expected_tl[0]).abs() < 1.5,
        "{sel_win:?} vs {expected_tl:?}"
    );
    assert!(
        (sel_win[1] - expected_tl[1]).abs() < 1.5,
        "{sel_win:?} vs {expected_tl:?}"
    );
    assert!(
        (sel_win[2] - (expected_br[0] - expected_tl[0])).abs() < 1.5,
        "{sel_win:?}"
    );
    assert!(
        (sel_win[3] - (expected_br[1] - expected_tl[1])).abs() < 1.5,
        "{sel_win:?}"
    );

    // Clicking the designed <button> must never fire UI actions on the embedded child canvas.
    use acacia_ui_mount::UIActionQueueExt;
    let received_child_actions = app
        .world
        .resource::<acacia_events::EngineEventQueue>()
        .ui_actions()
        .into_iter()
        .any(|record| record.canvas == designer_canvas);
    assert!(!received_child_actions, "child canvas must not receive pointer actions");

    // Clicking empty background outside the artboard (and clear of dock splitters) clears selection.
    // The fit leaves spare room on one axis only: beside the artboard when the
    // preview is wider than the document's aspect, above and below it otherwise.
    // The click lands in the middle of that margin and of the other axis, off
    // the artboard and away from the splitter bands at the panel's edges.
    let preview_rect = host_element_window_rect(&app, host, "asset-preview-input");
    let artboard = host_element_window_rect(&app, host, "ui-designer-canvas");
    let side_margin = artboard[0] - preview_rect[0];
    let top_margin = artboard[1] - preview_rect[1];
    let blank = if side_margin >= top_margin {
        [
            preview_rect[0] + side_margin * 0.5,
            preview_rect[1] + preview_rect[3] * 0.5,
        ]
    } else {
        [
            preview_rect[0] + preview_rect[2] * 0.5,
            preview_rect[1] + top_margin * 0.5,
        ]
    };
    click_at(&mut app, blank);
    let sel_after_clear = thread
        .handle()
        .read()
        .snapshot
        .presentation
        .structure_selection
        .element_id
        .clone();
    assert!(
        sel_after_clear.is_empty(),
        "expected cleared selection, got {sel_after_clear:?}; preview_rect={preview_rect:?}, artboard={artboard:?}"
    );

    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn dragging_move_and_resize_rewrites_html_remounts_and_supports_undo_redo() {
    let (temp, mut app, thread, host) = asset_preview::project_fixture();
    let snapshot = thread.handle().read().snapshot;
    let asset = snapshot
        .assets
        .iter()
        .find(|entry| entry.id == snapshot.selected_asset_id)
        .unwrap()
        .clone();
    let doc_file = temp.path().join("preview").join(&asset.path);
    let seeded_markup = r#"<!DOCTYPE html><html>
  <head>
    <style>
      #panel-root { width: 400px; height: 300px; padding: 12px; }
      #button { width: 120px; height: 40px; }
    </style>
  </head>
  <body>
    <div acacia-id="panel-root" id="panel-root" class="root">
      <button acacia-id="button" id="button">Click</button>
    </div>
  </body>
</html>
"#;
    std::fs::write(&doc_file, seeded_markup).unwrap();
    thread
        .handle()
        .with_session(|session| {
            assert!(session.refresh_assets().is_success());
            assert!(session.select_asset_structure_row("button").is_success());
        })
        .unwrap();

    asset_preview::show(&mut app, "viewport", "asset-preview");
    let designer_canvas = mounted_designer_canvas(&app, host);
    let initial_rect = designer_element_canvas_rect(&app, designer_canvas, "button");
    let artboard = host_element_window_rect(&app, host, "ui-designer-canvas");
    let scale = artboard[2] / 960.0;

    // Drag button center by (+60, +40) canvas pixels into open space.
    let start_center = canvas_to_window_point(
        &app,
        host,
        [
            initial_rect[0] + initial_rect[2] * 0.5,
            initial_rect[1] + initial_rect[3] * 0.5,
        ],
    );
    drag_window_points(
        &mut app,
        start_center,
        [start_center[0] + 60.0 * scale, start_center[1] + 40.0 * scale],
    );

    let after_move_html = std::fs::read_to_string(&doc_file).unwrap();
    assert!(after_move_html.contains("position: relative;"), "{after_move_html}");
    assert!(after_move_html.contains("left: 60px;"), "{after_move_html}");
    assert!(after_move_html.contains("top: 40px;"), "{after_move_html}");

    let designer_canvas = mounted_designer_canvas(&app, host);
    let moved_rect = designer_element_canvas_rect(&app, designer_canvas, "button");
    assert!((moved_rect[0] - (initial_rect[0] + 60.0)).abs() < 1.5, "{moved_rect:?}");
    assert!((moved_rect[1] - (initial_rect[1] + 40.0)).abs() < 1.5, "{moved_rect:?}");

    // Drag SE resize handle of `button` by (+36, +20) canvas pixels.
    let se_win = canvas_to_window_point(
        &app,
        host,
        [moved_rect[0] + moved_rect[2], moved_rect[1] + moved_rect[3]],
    );
    drag_window_points(&mut app, se_win, [se_win[0] + 36.0 * scale, se_win[1] + 20.0 * scale]);

    let after_resize_html = std::fs::read_to_string(&doc_file).unwrap();
    assert!(after_resize_html.contains("width: 156px;"), "{after_resize_html}");
    assert!(after_resize_html.contains("height: 60px;"), "{after_resize_html}");
    let resized_rect = designer_element_canvas_rect(&app, designer_canvas, "button");
    assert!((resized_rect[2] - 156.0).abs() < 1.5, "{resized_rect:?}");
    assert!((resized_rect[3] - 60.0).abs() < 1.5, "{resized_rect:?}");

    // Single Undo reverts resize cleanly in both source and mounted canvas.
    thread
        .handle()
        .with_session(|session| assert!(session.undo().is_success()))
        .unwrap();
    run_until_idle(&mut app);
    assert_eq!(std::fs::read_to_string(&doc_file).unwrap(), after_move_html);
    let reverted_resize_rect = designer_element_canvas_rect(&app, designer_canvas, "button");
    assert!(
        (reverted_resize_rect[2] - 120.0).abs() < 1.5,
        "{reverted_resize_rect:?}"
    );
    assert!((reverted_resize_rect[3] - 40.0).abs() < 1.5, "{reverted_resize_rect:?}");

    // Second Undo reverts move completely back to initial markup.
    thread
        .handle()
        .with_session(|session| assert!(session.undo().is_success()))
        .unwrap();
    run_until_idle(&mut app);
    assert_eq!(std::fs::read_to_string(&doc_file).unwrap(), seeded_markup);
    let reverted_move_rect = designer_element_canvas_rect(&app, designer_canvas, "button");
    assert!((reverted_move_rect[0] - initial_rect[0]).abs() < 1.5);
    assert!((reverted_move_rect[1] - initial_rect[1]).abs() < 1.5);

    // Redo restores the move cleanly.
    thread
        .handle()
        .with_session(|session| assert!(session.redo().is_success()))
        .unwrap();
    run_until_idle(&mut app);
    assert_eq!(std::fs::read_to_string(&doc_file).unwrap(), after_move_html);

    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn dragging_flow_sibling_reorders_html_and_preview_with_undo() {
    let (temp, mut app, thread, host) = asset_preview::project_fixture();
    let snapshot = thread.handle().read().snapshot;
    let asset = snapshot
        .assets
        .iter()
        .find(|entry| entry.id == snapshot.selected_asset_id)
        .unwrap()
        .clone();
    let doc_file = temp.path().join("preview").join(&asset.path);
    let initial_markup = std::fs::read_to_string(&doc_file).unwrap();

    thread
        .handle()
        .with_session(|session| assert!(session.select_asset_structure_row("button").is_success()))
        .unwrap();
    asset_preview::show(&mut app, "viewport", "asset-preview");
    let designer_canvas = mounted_designer_canvas(&app, host);
    let title_rect = designer_element_canvas_rect(&app, designer_canvas, "title");
    let btn_rect = designer_element_canvas_rect(&app, designer_canvas, "button");
    assert!(title_rect[1] < btn_rect[1]);

    // Drag `button` onto top edge of `title` -> reorders `button` before `title`.
    let from = canvas_to_window_point(&app, host, [btn_rect[0] + 10.0, btn_rect[1] + 5.0]);
    let to = canvas_to_window_point(&app, host, [title_rect[0] + 10.0, title_rect[1] + 2.0]);
    drag_window_points(&mut app, from, to);

    let reordered = std::fs::read_to_string(&doc_file).unwrap();
    let btn_pos = reordered.find("acacia-id=\"button\"").unwrap();
    let title_pos = reordered.find("acacia-id=\"title\"").unwrap();
    assert!(btn_pos < title_pos, "{reordered}");

    let structure = AssetStructurePanel::from_snapshot(&thread.handle().read().snapshot);
    let row_btn = structure.rows.iter().position(|row| row.id == "button").unwrap();
    let row_title = structure.rows.iter().position(|row| row.id == "title").unwrap();
    assert!(row_btn < row_title);

    let new_title_rect = designer_element_canvas_rect(&app, designer_canvas, "title");
    let new_btn_rect = designer_element_canvas_rect(&app, designer_canvas, "button");
    assert!(new_btn_rect[1] < new_title_rect[1]);

    // Undo restores original HTML & preview order.
    thread
        .handle()
        .with_session(|session| assert!(session.undo().is_success()))
        .unwrap();
    run_until_idle(&mut app);
    assert_eq!(std::fs::read_to_string(&doc_file).unwrap(), initial_markup);

    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn switching_preview_modes_unmounts_and_remounts_embedded_designer() {
    let (_temp, mut app, thread, host) = asset_preview::project_fixture();
    asset_preview::show(&mut app, "viewport", "asset-preview");
    assert!(
        app.world
            .resource::<EditorSurfaces>()
            .ui_designer
            .snapshot
            .mounted_canvas
            .is_some()
    );

    let overlay_btn = menus::point(&app, host, "preview-mode-overlay", None);
    click_at(&mut app, overlay_btn);
    assert!(
        app.world
            .resource::<EditorSurfaces>()
            .ui_designer
            .snapshot
            .mounted_canvas
            .is_none()
    );

    let document_btn = menus::point(&app, host, "preview-mode-document", None);
    click_at(&mut app, document_btn);
    let remounted = mounted_designer_canvas(&app, host);
    assert!(app.world.is_alive(remounted));

    app.shutdown().unwrap();
    thread.stop().unwrap();
}
