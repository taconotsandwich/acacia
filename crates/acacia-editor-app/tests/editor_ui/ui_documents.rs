use super::*;
use acacia_editor::presentation::{asset_structure::AssetStructurePanel, inspector::InspectorPanel};

#[test]
fn imported_html_without_authoring_ids_can_be_inspected_and_prepared() {
    let (_temp, mut app, thread, entity) = asset_preview::project_fixture();
    let snapshot = thread.handle().read().snapshot;
    let asset = snapshot
        .assets
        .iter()
        .find(|asset| asset.id == snapshot.selected_asset_id)
        .unwrap();
    let source = std::path::Path::new(&snapshot.project_path).join(&asset.path);
    let markup = "<!DOCTYPE html><html><body><div><label>First</label><label>Second</label></div></body></html>";
    std::fs::write(&source, markup).unwrap();
    thread.handle().with_session(|_| ()).unwrap();
    asset_preview::show(&mut app, "world-hierarchy", "asset-structure");
    let snapshot = thread.handle().read().snapshot;
    let structure = AssetStructurePanel::from_snapshot(&snapshot);
    let panel = InspectorPanel::from_snapshot(&snapshot, &structure);
    assert_eq!(structure.rows.len(), 3);
    let inspector = menus::point(&app, entity, "inspector-fields", None);
    // A wheel line glides for Slint's 180 ms on the app's clock.
    app.world
        .insert_resource(acacia_app::engine::TimeState::new().into_time());
    let mut frames = app.world.resource_mut::<acacia_window::WindowInputFrames>();
    frames.begin_frame();
    frames.drive_pointer(PRIMARY_WINDOW_ID, inspector, &[]);
    frames.drive_wheel(
        PRIMARY_WINDOW_ID,
        acacia_window::WindowWheel {
            unit: acacia_window::WindowWheelUnit::Lines,
            phase: acacia_window::WindowWheelPhase::Moved,
            delta: [0.0, -1000.0],
        },
    );
    app.update();
    app.world
        .resource_mut::<acacia_window::WindowInputFrames>()
        .begin_frame();
    acacia_app::engine::TimeState::of_mut(&mut app.world.resource_mut::<acacia_app::Time>())
        .advance_seconds_before_schedule(0.2);
    run_until_idle(&mut app);
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    let tree = document.element_handle(&app.world, "asset-structure").unwrap();
    for index in 0..3 {
        assert!(
            document
                .collection_item_handle(
                    &app.world,
                    tree,
                    &acacia_ui_mount::UISelectionKey::Text(format!("unidentified:{index}")),
                    "structure-row"
                )
                .is_some()
        );
    }
    let view = document.element_handle(&app.world, "inspector-fields").unwrap();
    let records = acacia_ui_mount::presentation_collection(
        document,
        acacia_ui_api::UICollectionId::from_name("inspector-fields"),
    )
    .unwrap();
    assert_eq!(
        records.len(),
        panel.rows.len(),
        "the inspector collection must accept every projected row and the asset band"
    );
    let row = panel
        .rows
        .iter()
        .find(|row| row.editor_kind == "ui-authoring-action-row")
        .unwrap();
    let button = document
        .collection_item_handle(
            &app.world,
            view,
            &acacia_ui_mount::UISelectionKey::Text(row.key.clone()),
            "field-ui-prepare",
        )
        .unwrap_or_else(|| {
            panic!(
                "the imported HTML must offer authoring preparation; present={}, row={}, rect={:?}",
                records
                    .iter()
                    .any(|record| record.key == acacia_ui_mount::UISelectionKey::Text(row.key.clone())),
                panel
                    .rows
                    .iter()
                    .position(|candidate| candidate.key == row.key)
                    .unwrap(),
                acacia_ui_mount::presentation_element_rect(&app.world, document, view)
            )
        });
    let rect = acacia_ui_mount::presentation_element_rect(&app.world, document, button).unwrap();
    let point = [rect.x + rect.width.get() / 2.0, rect.y + rect.height.get() / 2.0];
    drop(store);
    click_at(&mut app, point);
    let prepared = std::fs::read_to_string(&source).unwrap();
    assert_eq!(
        prepared.matches("acacia-id=").count(),
        3,
        "{:?}; button point={point:?}",
        thread
            .handle()
            .read()
            .snapshot
            .console_entries
            .iter()
            .rev()
            .take(3)
            .collect::<Vec<_>>()
    );
    let panel = AssetStructurePanel::from_snapshot(&thread.handle().read().snapshot);
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    let tree = document.element_handle(&app.world, "asset-structure").unwrap();
    for row in &panel.rows {
        assert!(
            document
                .collection_item_handle(
                    &app.world,
                    tree,
                    &acacia_ui_mount::UISelectionKey::Text(row.id.clone()),
                    "structure-row"
                )
                .is_some(),
            "missing {}",
            row.id
        );
    }
    drop(store);
    thread.handle().command(|session| session.undo()).unwrap();
    assert_eq!(std::fs::read_to_string(&source).unwrap(), markup);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// Each element without an id folds on its own. Slint's rows share one
/// expansion key (`asset_structure.slint:300` toggles `row.id`), so one
/// chevron there folds every element without an id.
#[test]
fn elements_without_ids_fold_one_at_a_time() {
    let (_temp, mut app, thread, entity) = asset_preview::project_fixture();
    let snapshot = thread.handle().read().snapshot;
    let asset = snapshot
        .assets
        .iter()
        .find(|asset| asset.id == snapshot.selected_asset_id)
        .unwrap();
    let source = std::path::Path::new(&snapshot.project_path).join(&asset.path);
    let markup =
        "<!DOCTYPE html><html><body><div><div><label>A</label></div><div><label>B</label></div></div></body></html>";
    std::fs::write(&source, markup).unwrap();
    thread.handle().with_session(|_| ()).unwrap();
    asset_preview::show(&mut app, "world-hierarchy", "asset-structure");
    let shown = |app: &App| -> Vec<String> {
        super::activity::rows(app, entity, "structure-rows")
            .into_iter()
            .filter_map(|row| match row.key {
                acacia_ui_mount::UISelectionKey::Text(key) => Some(key),
                _ => None,
            })
            .collect()
    };
    assert_eq!(shown(&app).len(), 5);
    let chevron = {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        document
            .collection_item_handle(
                &app.world,
                document.element_handle(&app.world, "asset-structure").unwrap(),
                &acacia_ui_mount::UISelectionKey::Text("unidentified:1".into()),
                "structure-disclosure",
            )
            .unwrap()
    };
    let point = hierarchy::center(&app, entity, chevron);
    click_at(&mut app, point);
    assert_eq!(
        shown(&app),
        ["unidentified:0", "unidentified:1", "unidentified:3", "unidentified:4"]
    );
    click_at(&mut app, point);
    assert_eq!(shown(&app).len(), 5);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
