use super::component_icons::{assert_icon, fixture_icon, item};
use super::*;
use acacia_api_desc::EditorIcons;

fn project_target(
    app: &App,
    thread: &SessionThread,
    entity: acacia_core::Entity,
    key: &str,
) -> acacia_ui_api::UiElementId {
    let image = item(
        app,
        entity,
        "component-options",
        key,
        "component-option-icon-image",
    );
    let container = item(
        app,
        entity,
        "component-options",
        key,
        "component-option-icon",
    );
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
        .element_handle("component-options")
        .unwrap();
    app.world
        .resource_mut::<acacia_ui::script::UiPresentationCommands>()
        .set_scroll_offset(view, [0.0, offset]);
    for _ in 0..8 {
        app.update();
    }
}

#[test]
fn component_picker_draws_the_descriptor_editor_icon() {
    let (_temp, mut app, thread, entity) = fixture_icon(EditorIcons::CAMERA, false);
    inspector_chrome::open_picker(&mut app, &thread, entity);
    inspector_chrome::search_picker(&mut app, entity, "Unrelated");
    run_until_idle(&mut app);
    let icon = item(
        &app,
        entity,
        "component-options",
        "Component\nHealth",
        "component-option-icon-default",
    );
    assert_icon(&app, entity, icon, "camera", 12.0);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn component_picker_draws_project_icons_and_releases_them_when_closed() {
    let (_temp, mut app, thread, entity) = fixture_icon("assets/icons/health.png", false);
    inspector_chrome::open_picker(&mut app, &thread, entity);
    inspector_chrome::search_picker(&mut app, entity, "Unrelated");
    run_until_idle(&mut app);
    let image = item(
        &app,
        entity,
        "component-options",
        "Component\nHealth",
        "component-option-icon-image",
    );
    let container = item(
        &app,
        entity,
        "component-options",
        "Component\nHealth",
        "component-option-icon",
    );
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
    let close = menus::point(&app, entity, "component-cancel", None);
    click_at(&mut app, close);
    run_until_idle(&mut app);
    assert!(
        app.world
            .resource::<acacia_editor_ui::thumbnails::EditorThumbnails>()
            .targets
            .iter()
            .all(|target| target.image != image)
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn component_picker_refreshes_project_icon_handles_after_virtual_scrolling() {
    let (_temp, mut app, thread, entity) = fixture_icon("assets/icons/health.png", false);
    thread
        .handle()
        .with_session(|session| {
            let template = session
                .snapshot()
                .component_descriptors
                .into_iter()
                .find(|descriptor| descriptor.name == "Health")
                .unwrap();
            let mut manifest = acacia_api_manifest::DescriptorManifest::new();
            manifest.components = (0..80)
                .map(|index| {
                    let mut descriptor = template.clone();
                    descriptor.name = format!("Icon{index:02}");
                    descriptor.display_name = format!("Scroll Icon {index:02}");
                    descriptor.key =
                        acacia_api_desc::DescriptorKey::new(format!("game.Icon{index:02}"))
                            .unwrap();
                    descriptor.id = acacia_api_desc::DescriptorId::from_key(&descriptor.key);
                    descriptor
                })
                .collect();
            session.set_component_manifest(manifest);
        })
        .unwrap();
    run_until_idle(&mut app);
    inspector_chrome::open_picker(&mut app, &thread, entity);
    inspector_chrome::search_picker(&mut app, entity, "Scroll Icon");
    {
        let store = app.world.resource_mut::<UiDocumentStore>();
        let document = store.get_mut(entity).unwrap();
        let view = document.element_handle("component-options").unwrap();
        document
            .write_style(
                view,
                acacia_ui_style::longhand_id("height").unwrap(),
                &acacia_ui_api::UiPropertyValue::new(
                    acacia_ui_api::UiPropertyValueData::LengthPercentage(
                        acacia_ui_api::UiLengthPercentage::px(60.0),
                    ),
                ),
                &[],
            )
            .unwrap();
    }
    scroll(&mut app, entity, 0.0);
    let original = project_target(&app, &thread, entity, "Component\nIcon00");

    scroll(&mut app, entity, 60.0 * 38.0);
    project_target(&app, &thread, entity, "Component\nIcon60");
    assert!(
        app.world
            .resource::<UiDocumentStore>()
            .get(entity)
            .unwrap()
            .resolve(original)
            .is_err()
    );

    scroll(&mut app, entity, 0.0);
    let restored = project_target(&app, &thread, entity, "Component\nIcon00");
    assert_ne!(restored, original);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
