use super::component_icons::{assert_icon, fixture_icon, item};
use super::*;
use acacia_api_desc::EditorIcons;

fn project_target(
    app: &App,
    thread: &SessionThread,
    entity: acacia_core::Entity,
    key: &str,
) -> acacia_ui_api::UiElementId {
    let image = item(app, entity, "hierarchy", key, "hierarchy-icon-image");
    let container = item(app, entity, "hierarchy", key, "hierarchy-icon");
    let snapshot = thread.handle().read().snapshot;
    let asset = snapshot
        .assets
        .iter()
        .find(|asset| asset.path == "assets/icons/health.png")
        .unwrap();
    assert!(
        app.world
            .resource::<acacia_editor_ui::thumbnails::EditorThumbnails>()
            .targets
            .iter()
            .any(|target| target.canvas == entity
                && target.image == image
                && target.container == container
                && target.asset == asset.id
                && target.project == snapshot.project_path)
    );
    image
}

fn scroll(app: &mut App, entity: acacia_core::Entity, offset: f32) {
    let view = app
        .world
        .resource::<UiDocumentStore>()
        .get(entity)
        .unwrap()
        .element_handle("hierarchy")
        .unwrap();
    app.world
        .resource_mut::<acacia_ui::script::UiPresentationCommands>()
        .set_scroll_offset(view, [0.0, offset]);
    for _ in 0..8 {
        app.update();
    }
}

#[test]
fn hierarchy_draws_the_main_component_editor_icon() {
    let (_temp, mut app, thread, entity) = fixture_icon(EditorIcons::CAMERA, true);
    run_until_idle(&mut app);
    let selected = thread.handle().read().snapshot.selected_node_id.clone();
    let icon = item(
        &app,
        entity,
        "hierarchy",
        &selected,
        "hierarchy-icon-default",
    );
    assert_icon(&app, entity, icon, "camera", 12.0);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn hierarchy_draws_project_icons_at_the_row_icon_size() {
    let (_temp, mut app, thread, entity) = fixture_icon("assets/icons/health.png", true);
    run_until_idle(&mut app);
    let snapshot = thread.handle().read().snapshot;
    let image = item(
        &app,
        entity,
        "hierarchy",
        &snapshot.selected_node_id,
        "hierarchy-icon-image",
    );
    let container = item(
        &app,
        entity,
        "hierarchy",
        &snapshot.selected_node_id,
        "hierarchy-icon",
    );
    let asset = snapshot
        .assets
        .iter()
        .find(|asset| asset.path == "assets/icons/health.png")
        .unwrap();
    assert!(
        app.world
            .resource::<acacia_editor_ui::thumbnails::EditorThumbnails>()
            .targets
            .iter()
            .any(|target| {
                target.canvas == entity
                    && target.image == image
                    && target.container == container
                    && target.asset == asset.id
                    && target.project == snapshot.project_path
            })
    );
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(entity).unwrap();
    let rect = acacia_ui_mount::presentation_element_rect(&app.world, document, container).unwrap();
    assert_eq!([rect.width.get(), rect.height.get()], [12.0, 12.0]);
    drop(store);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn hierarchy_refreshes_project_icon_handles_after_virtual_scrolling() {
    let (_temp, mut app, thread, entity) = fixture_icon("assets/icons/health.png", true);
    let ids = thread
        .handle()
        .with_session(|session| {
            assert!(session.new_world(None).is_success());
            let ids = (0..80)
                .map(|_| {
                    session.clear_selection();
                    assert!(session.create_node().is_success());
                    let id = session.snapshot().selected_node_id;
                    assert!(session.attach_component_to_node(&id, "Health").is_success());
                    id
                })
                .collect::<Vec<_>>();
            session.clear_selection();
            ids
        })
        .unwrap();
    {
        let store = app.world.resource_mut::<UiDocumentStore>();
        let document = store.get_mut(entity).unwrap();
        let view = document.element_handle("hierarchy").unwrap();
        for property in ["height", "max-height"] {
            document
                .write_style(
                    view,
                    acacia_ui_style::longhand_id(property).unwrap(),
                    &acacia_ui_api::UiPropertyValue::new(
                        acacia_ui_api::UiPropertyValueData::LengthPercentage(
                            acacia_ui_api::UiLengthPercentage::px(60.0),
                        ),
                    ),
                    &[],
                )
                .unwrap();
        }
    }
    scroll(&mut app, entity, 0.0);
    let original = project_target(&app, &thread, entity, &ids[0]);

    scroll(&mut app, entity, 60.0 * 20.0);
    project_target(&app, &thread, entity, &ids[60]);
    assert!(
        app.world
            .resource::<UiDocumentStore>()
            .get(entity)
            .unwrap()
            .resolve(original)
            .is_err()
    );

    scroll(&mut app, entity, 0.0);
    let restored = project_target(&app, &thread, entity, &ids[0]);
    assert_ne!(restored, original);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
