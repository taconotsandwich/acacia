use super::*;
use acacia_editor::presentation::{
    asset_structure::AssetStructurePanel, inspector::InspectorPanel,
};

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
    let markup = "<html><body><div><label>First</label><label>Second</label></div></body></html>";
    std::fs::write(&source, markup).unwrap();
    thread.handle().with_session(|_| ()).unwrap();
    asset_preview::show(&mut app, "world-hierarchy", "asset-structure");
    let snapshot = thread.handle().read().snapshot;
    let structure = AssetStructurePanel::from_snapshot(&snapshot);
    let panel = InspectorPanel::from_snapshot(&snapshot, &structure);
    assert_eq!(structure.rows.len(), 3);
    let inspector = menus::point(&app, entity, "inspector-fields", None);
    // A wheel line glides for Slint's 180 ms on the app's clock.
    app.world.insert_resource(acacia_app::Time::new());
    let frames = app.world.resource_mut::<acacia_window::WindowInputFrames>();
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
    app.world
        .resource_mut::<acacia_app::Time>()
        .advance_seconds_before_schedule(0.2);
    settle(&mut app);
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(entity).unwrap();
    let tree = document.element_handle("asset-structure").unwrap();
    for index in 0..3 {
        assert!(document
            .collection_item_handle(
                tree,
                &acacia_ui::UiSelectionKey::Text(format!("unidentified:{index}")),
                "structure-row"
            )
            .is_some());
    }
    let view = document.element_handle("inspector-fields").unwrap();
    let records = acacia_ui::presentation_collection(
        document,
        acacia_ui_api::UiCollectionId::from_name("inspector-fields"),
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
            view,
            &acacia_ui::UiSelectionKey::Text(row.stamp.clone()),
            "field-ui-prepare",
        )
        .unwrap_or_else(|| {
            panic!(
                "the imported HTML must offer authoring preparation; present={}, row={}, rect={:?}",
                records
                    .iter()
                    .any(|record| record.key == acacia_ui::UiSelectionKey::Text(row.stamp.clone())),
                panel
                    .rows
                    .iter()
                    .position(|candidate| candidate.stamp == row.stamp)
                    .unwrap(),
                acacia_ui::presentation_element_rect(&app.world, document, view)
            )
        });
    let rect = acacia_ui::presentation_element_rect(&app.world, document, button).unwrap();
    let point = [
        rect.x + rect.width.get() / 2.0,
        rect.y + rect.height.get() / 2.0,
    ];
    drop(store);
    click_at(&mut app, point);
    let prepared = std::fs::read_to_string(&source).unwrap();
    assert_eq!(
        prepared.matches("data-acacia-id=").count(),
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
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(entity).unwrap();
    let tree = document.element_handle("asset-structure").unwrap();
    for row in &panel.rows {
        assert!(
            document
                .collection_item_handle(
                    tree,
                    &acacia_ui::UiSelectionKey::Text(row.id.clone()),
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
