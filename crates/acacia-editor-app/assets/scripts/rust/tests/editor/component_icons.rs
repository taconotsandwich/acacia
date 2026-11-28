use super::*;
use acacia_api_desc::EditorIcons;
use acacia_ui_api::UiElementId;

pub(super) fn fixture_icon(
    icon: &'static str,
    attached: bool,
) -> (tempfile::TempDir, App, SessionThread, acacia_core::Entity) {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("icons");
    let thread = SessionThread::spawn(move || {
        let mut session = inspector_header::header_session(&root);
        let mut manifest = acacia_api_manifest::DescriptorManifest::new();
        manifest.components = session.snapshot().component_descriptors;
        let health = manifest
            .components
            .iter_mut()
            .find(|descriptor| descriptor.name == "Health")
            .unwrap();
        health.icon = Some(icon.into());
        health.display_name = "Unrelated title".into();
        session.set_component_manifest(manifest);
        if !attached {
            let node = session.snapshot().selected_node_id;
            assert!(
                session
                    .remove_component_from_node(&node, "Health")
                    .is_success()
            );
        }
        session
    })
    .unwrap();
    let (app, thread, entity) = fixture_from(thread);
    (temp, app, thread, entity)
}

pub(super) fn item(
    app: &App,
    entity: acacia_core::Entity,
    view: &str,
    key: &str,
    local: &str,
) -> UiElementId {
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(entity).unwrap();
    document
        .collection_item_handle(
            document.element_handle(view).unwrap(),
            &acacia_ui_mount::UiSelectionKey::Text(key.into()),
            local,
        )
        .unwrap_or_else(|| panic!("missing icon element {view}/{key}/{local}"))
}

pub(super) fn assert_icon(
    app: &App,
    entity: acacia_core::Entity,
    element: UiElementId,
    name: &str,
    size: f32,
) {
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(entity).unwrap();
    let node = document.resolve(element).unwrap();
    assert!(
        document
            .view()
            .classes(node)
            .iter()
            .any(|class| class == name)
    );
    assert_ne!(
        document.style(node).background_image,
        acacia_ui_style::BackgroundImage::None
    );
    let rect = acacia_ui_mount::presentation_element_rect(&app.world, document, element).unwrap();
    assert_eq!([rect.width.get(), rect.height.get()], [size, size]);
}

#[test]
fn inspector_draws_the_descriptor_editor_icon() {
    let (_temp, mut app, thread, entity) = fixture_icon(EditorIcons::CAMERA, true);
    let rows = fields::panel(&thread).rows;
    let health = rows
        .iter()
        .find(|row| row.editor_kind == "section-header" && row.component == "Health")
        .unwrap();
    assert_eq!(health.icon_path, EditorIcons::CAMERA);
    run_until_idle(&mut app);
    let icon = item(
        &app,
        entity,
        "inspector-fields",
        &health.key,
        "field-icon-default",
    );
    assert_icon(&app, entity, icon, "camera", 16.0);
    assert!(
        app.world
            .resource::<acacia_editor_ui::thumbnails::EditorThumbnails>()
            .targets
            .iter()
            .all(|target| target.image
                != item(
                    &app,
                    entity,
                    "inspector-fields",
                    &health.key,
                    "field-icon-image"
                ))
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
