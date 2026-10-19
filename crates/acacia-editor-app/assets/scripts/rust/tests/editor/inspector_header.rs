//! A component section header's icon, drawn before its title as Unity draws
//! a component's icon.

use super::*;
use acacia_editor::presentation::inspector::InspectorRow;
use acacia_editor_ui::thumbnails::EditorThumbnails;
use acacia_ui_api::UiElementId;

const ICON: &str = "assets/icons/health.png";
pub(super) const HELP: &str = "https://docs.example.com/health";

/// A project holding an icon image, with a selected node whose Health
/// component names that icon and a help page.
fn header_session(root: &std::path::Path) -> acacia_editor::session::EditorSession {
    use acacia_api_desc::{
        ComponentCategory, ComponentClassification, ComponentDimension, DescriptorKey, FieldType,
    };
    acacia_editor::session::EditorSession::create_project(root, None).unwrap();
    std::fs::create_dir_all(root.join("assets/icons")).unwrap();
    std::fs::write(
        root.join(ICON),
        include_bytes!("../../../../ui/icons/flag.png"),
    )
    .unwrap();
    let (_, mut session) = acacia_editor_host::project_init::open_project(root).unwrap();
    let mut descriptor = acacia_api_desc::component_descriptor!(
        DescriptorKey::new("acacia.test.Health").unwrap(),
        "Health",
        "Health",
        ComponentCategory::Custom("test".into()),
        ComponentClassification::authoring(),
        ComponentDimension::Any,
    );
    descriptor.fields.push(acacia_api_desc::field_descriptor!(
        "amount",
        "amount",
        FieldType::I64
    ));
    descriptor.icon = Some(ICON.into());
    descriptor.help_url = Some(HELP.into());
    let mut manifest = acacia_api_manifest::DescriptorManifest::new();
    manifest.components.push(descriptor);
    session.set_component_manifest(manifest);
    assert!(session.new_world(None).is_success());
    assert!(session.create_node().is_success());
    let node = session.snapshot().selected_node_id;
    assert!(session
        .attach_component_to_node(&node, "Health")
        .is_success());
    session
}

pub(super) fn header_fixture() -> (tempfile::TempDir, App, SessionThread, acacia_core::Entity) {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("headers");
    let thread = SessionThread::spawn(move || header_session(&root)).unwrap();
    let (app, thread, entity) = fixture_from(thread);
    (temp, app, thread, entity)
}

/// The Health section's header, and the first header with no icon of its own.
pub(super) fn headers(thread: &SessionThread) -> (InspectorRow, InspectorRow) {
    let rows = fields::panel(thread).rows;
    let header = |icon: bool| {
        rows.iter()
            .find(|row| row.editor_kind == "section-header" && row.icon_path.is_empty() != icon)
            .unwrap_or_else(|| panic!("no section header with icon {icon}: {rows:?}"))
            .clone()
    };
    (header(true), header(false))
}

fn hidden(app: &App, entity: acacia_core::Entity, element: UiElementId) -> bool {
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(entity).unwrap();
    document
        .style(document.resolve(element).unwrap())
        .visibility
        == acacia_ui_style::Visibility::Hidden
}

fn rect(
    app: &App,
    entity: acacia_core::Entity,
    element: UiElementId,
) -> acacia_ui_api::UiElementRect {
    let store = app.world.resource::<UiDocumentStore>();
    acacia_ui::presentation_element_rect(&app.world, store.get(entity).unwrap(), element).unwrap()
}

/// A component's icon is a project image the thumbnail pipeline draws in its
/// section header, before the title; a section without one, and one whose
/// image has not arrived yet, shows the default icon there.
#[test]
fn a_section_header_draws_its_components_icon_or_the_default() {
    let (_temp, mut app, thread, entity) = header_fixture();
    let snapshot = thread.handle().read().snapshot;
    let asset = snapshot
        .assets
        .iter()
        .find(|asset| asset.path == ICON)
        .expect("the icon is a project asset")
        .id
        .clone();
    let (health, plain) = headers(&thread);
    assert_eq!(health.component, "Health");
    run_until_idle(&mut app);
    let icon = fields::element(&app, entity, &health, "field-icon");
    let image = fields::element(&app, entity, &health, "field-icon-image");
    let targets = app.world.resource::<EditorThumbnails>().targets.clone();
    assert!(
        targets.iter().any(|target| target.canvas == entity
            && target.image == image
            && target.container == icon
            && target.asset == asset
            && target.project == snapshot.project_path),
        "the Health header asks for its icon's image"
    );
    let plain_image = fields::element(&app, entity, &plain, "field-icon-image");
    assert!(
        targets.iter().all(|target| target.image != plain_image),
        "a header without an icon asks for no image"
    );
    for row in [&health, &plain] {
        let default = fields::element(&app, entity, row, "field-icon-default");
        let image = fields::element(&app, entity, row, "field-icon-image");
        assert!(!hidden(&app, entity, default), "{}", row.group);
        assert!(hidden(&app, entity, image), "{}", row.group);
        let shown = rect(
            &app,
            entity,
            fields::element(&app, entity, row, "field-icon"),
        );
        let header = rect(
            &app,
            entity,
            fields::element(&app, entity, row, "field-header"),
        );
        let title = rect(
            &app,
            entity,
            fields::element(&app, entity, row, "field-title"),
        );
        assert_eq!([shown.width.get(), shown.height.get()], [16.0, 16.0]);
        assert!(
            (shown.y + 8.0 - (header.y + header.height.get() / 2.0)).abs() < 1.0,
            "the icon is centred in the header"
        );
        assert!(
            shown.x + shown.width.get() < title.x,
            "the icon sits before the title"
        );
    }
    // The image the pipeline attaches takes the default's place.
    app.world
        .resource_mut::<UiDocumentStore>()
        .get_mut(entity)
        .unwrap()
        .write_class(icon, "has-thumbnail", true)
        .unwrap();
    run_until_idle(&mut app);
    let default = fields::element(&app, entity, &health, "field-icon-default");
    assert!(hidden(&app, entity, default));
    assert!(!hidden(&app, entity, image));
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
