//! A component section header's icon, drawn before its title as Unity draws
//! a component's icon, and its help button, which opens the component's
//! reference page as Unity's book icon does.

use super::*;
use acacia_editor::presentation::inspector::InspectorRow;
use acacia_editor_ui::{
    platform::{EditorPlatform, PlatformRequest},
    thumbnails::EditorThumbnails,
};
use acacia_ui_api::UiElementId;

const ICON: &str = "assets/icons/health.png";
pub(super) const HELP: &str = "https://docs.example.com/health";

/// A project holding an icon image, with a selected node whose Health
/// component names that icon and a help page.
pub(super) fn header_session(root: &std::path::Path) -> acacia_editor::session::EditorSession {
    crate::initialize_editor_registry();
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
    assert!(
        session
            .attach_component_to_node(&node, "Health")
            .is_success()
    );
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
    acacia_ui_mount::presentation_element_rect(&app.world, store.get(entity).unwrap(), element)
        .unwrap()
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

fn visible(app: &App, entity: acacia_core::Entity, element: UiElementId) -> bool {
    let store = app.world.resource::<UiDocumentStore>();
    acacia_ui_mount::presentation_visible(store.get(entity).unwrap(), element).unwrap()
}

#[test]
fn section_headers_stay_inside_the_fields_list() {
    let (_temp, mut app, thread, entity) = header_fixture();
    run_until_idle(&mut app);
    let fields = app
        .world
        .resource::<UiDocumentStore>()
        .get(entity)
        .unwrap()
        .element_handle("inspector-fields")
        .unwrap();
    let snapshot = app
        .world
        .resource::<acacia_ui_script::UiPresentationSnapshot>();
    assert_eq!(
        snapshot.element(fields).unwrap().scroll_extent_x.get(),
        0.0,
        "section headers must not create a horizontal scrollbar"
    );
    drop(snapshot);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn the_bottom_of_a_section_header_receives_clicks() {
    let (_temp, mut app, thread, entity) = header_fixture();
    {
        let store = app.world.resource_mut::<UiDocumentStore>();
        let document = store.get_mut(entity).unwrap();
        let fields = document.element_handle("inspector-fields").unwrap();
        document
            .write_style(
                fields,
                acacia_ui_style::longhand_id("max-height").unwrap(),
                &acacia_ui_api::UiPropertyValue::new(
                    acacia_ui_api::UiPropertyValueData::LengthPercentage(
                        acacia_ui_api::UiLengthPercentage::px(26.0),
                    ),
                ),
                &[],
            )
            .unwrap();
    }
    run_until_idle(&mut app);
    let (_, header) = headers(&thread);
    let index = fields::panel(&thread)
        .rows
        .iter()
        .position(|row| row.key == header.key)
        .unwrap();
    fields::scroll(&mut app, entity, index as f32 * 26.0);
    let fold = rect(
        &app,
        entity,
        fields::element(&app, entity, &header, "field-fold"),
    );
    click_at(&mut app, [fold.x + 30.0, fold.y + fold.height.get() - 2.0]);
    let (_, after) = headers(&thread);
    assert_ne!(after.collapsed, header.collapsed);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// A component with a help page shows a help button in its section header,
/// beside its other buttons and clear of the title; pressing it asks the
/// platform to open the page and leaves the section as it was.
#[test]
fn a_section_header_opens_its_components_help_page() {
    let (_temp, mut app, thread, entity) = header_fixture();
    let (health, plain) = headers(&thread);
    run_until_idle(&mut app);
    let help = fields::element(&app, entity, &health, "field-help");
    assert!(visible(&app, entity, help), "the Health header offers help");
    let plain_help = fields::element(&app, entity, &plain, "field-help");
    assert!(
        !visible(&app, entity, plain_help),
        "a header without a help page offers none"
    );
    let button = rect(&app, entity, help);
    assert_eq!([button.width.get(), button.height.get()], [22.0, 22.0]);
    let header = rect(
        &app,
        entity,
        fields::element(&app, entity, &health, "field-header"),
    );
    assert!(button.x + button.width.get() <= header.x + header.width.get());
    for id in ["field-menu", "field-section-enabled", "field-fold"] {
        let element = fields::element(&app, entity, &health, id);
        if !visible(&app, entity, element) {
            continue;
        }
        let other = rect(&app, entity, element);
        assert!(
            other.x + other.width.get() <= button.x || button.x + button.width.get() <= other.x,
            "the help button clears {id}"
        );
        if id == "field-menu" {
            assert_eq!(other.y, button.y, "the help button lines up with the menu");
            assert!(button.x < other.x, "the help button leads the menu");
        }
    }
    let collapsed = health.collapsed;
    click_at(
        &mut app,
        [
            button.x + button.width.get() / 2.0,
            button.y + button.height.get() / 2.0,
        ],
    );
    assert!(
        matches!(
            app.world.resource::<EditorPlatform>().requests.as_slice(),
            [PlatformRequest::OpenUrl(url)] if url == HELP
        ),
        "pressing help asks to open the component's page"
    );
    let (health, _) = headers(&thread);
    assert_eq!(
        health.collapsed, collapsed,
        "help leaves the section folded as it was"
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
