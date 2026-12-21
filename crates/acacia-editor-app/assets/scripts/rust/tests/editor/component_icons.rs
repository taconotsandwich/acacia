use super::*;
use acacia_api_desc::EditorIcons;
use acacia_ui_api::UIElementId;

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
            assert!(session.remove_component_from_node(&node, "Health").is_success());
        }
        session
    })
    .unwrap();
    let (app, thread, entity) = fixture_from(thread);
    (temp, app, thread, entity)
}

pub(super) fn item(app: &App, entity: acacia_core::Entity, view: &str, key: &str, local: &str) -> UIElementId {
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    document
        .collection_item_handle(
            &app.world,
            document.element_handle(&app.world, view).unwrap(),
            &acacia_ui_mount::UISelectionKey::Text(key.into()),
            local,
        )
        .unwrap_or_else(|| panic!("missing icon element {view}/{key}/{local}"))
}

pub(super) fn assert_icon(app: &App, entity: acacia_core::Entity, element: UIElementId, name: &str, size: f32) {
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    let node = document.resolve(&app.world, element).unwrap();
    let views = acacia_ui_mount::UIWorldViews::new(&app.world);
    let view = views.tree(document);
    assert!(view.classes(node).iter().any(|class| class == name));
    assert_ne!(
        view.style(node)
            .background_image
            .first()
            .unwrap_or(&acacia_ui_style::BackgroundImage::None),
        &acacia_ui_style::BackgroundImage::None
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
    let icon = item(&app, entity, "inspector-fields", &health.key, "field-icon-default");
    assert_icon(&app, entity, icon, "camera", 16.0);
    assert!(
        app.world
            .resource::<acacia_editor_ui::thumbnails::EditorThumbnails>()
            .targets
            .iter()
            .all(|target| target.image != item(&app, entity, "inspector-fields", &health.key, "field-icon-image"))
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
