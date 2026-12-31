use super::*;
use acacia_editor_ui::platform::{EditorPlatform, PlatformRequest};

fn begin(app: &mut App, entity: acacia_core::Entity) {
    menus::open(app, entity, "menu-file");
    let point = menus::point(app, entity, "menu-file", Some("new-project"));
    click_at(app, point);
}

fn name_source(app: &App, entity: acacia_core::Entity) -> acacia_ui_mount::UIActionSource {
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    let field = document.element_handle(&app.world, "new-project-name").unwrap();
    acacia_ui_mount::UIActionSource::new(&app.world, document, document.resolve(&app.world, field).unwrap())
}

fn type_name(app: &mut App, entity: acacia_core::Entity, value: &str) {
    let source = name_source(app, entity);
    type_field(app, entity, &source, value);
}

fn open(app: &App) -> bool {
    app.world.resource::<EditorPlatform>().new_project.open
}

/// The scrim and Escape cancel the managed dialog, clicking the panel keeps it,
/// and Enter in the name field creates.
#[test]
fn the_scrim_cancels_the_panel_keeps_and_enter_creates() {
    let (mut app, thread, entity) = fixture();
    begin(&mut app, entity);
    let panel = asset_browser::rect(&app, entity, "new-project-dialog", None);
    assert!(panel.x > 0.0 && panel.y > 0.0, "the modal dialog is centred: {panel:?}");
    click_at(&mut app, [panel.x + 8.0, panel.y + 8.0]);
    assert!(open(&app), "a click on the panel keeps it");
    click_at(&mut app, [(panel.x * 0.5).max(8.0), panel.y + 8.0]);
    assert!(!open(&app), "a click on the backdrop cancels");
    assert!(app.world.resource::<EditorPlatform>().requests.is_empty());
    begin(&mut app, entity);
    assert!(open(&app));
    viewport::keys(&mut app, &[("Escape", true), ("Escape", false)]);
    assert!(!open(&app), "Escape closes the managed dialog");
    assert!(app.world.resource::<EditorPlatform>().requests.is_empty());
    begin(&mut app, entity);
    type_name(&mut app, entity, "entered");
    let source = name_source(&app, entity);
    submit_field(&mut app, entity, source);
    let platform = app.world.resource::<EditorPlatform>();
    assert!(matches!(platform.requests.as_slice(), [PlatformRequest::CreateProject(draft)] if draft.name == "entered"));
    drop(platform);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// The error row exists only while there is an error and grows the dialog by
/// the design's 14 px row gap and one 14.52 px line; typing clears it.
#[test]
fn the_error_row_shows_only_with_an_error() {
    let (mut app, thread, entity) = fixture();
    begin(&mut app, entity);
    let error = |app: &App| {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        !acacia_ui_mount::presentation_hidden(
            &app.world,
            document,
            document.element_handle(&app.world, "new-project-error").unwrap(),
        )
        .unwrap()
    };
    let height = |app: &App| {
        asset_browser::rect(app, entity, "new-project-dialog", None)
            .height
            .get()
    };
    assert!(!error(&app));
    let fresh = height(&app);
    app.world.resource_mut::<EditorPlatform>().new_project.error = "Enter a project name.".into();
    run_until_idle(&mut app);
    assert!(error(&app));
    assert!(
        (height(&app) - fresh - 28.52).abs() <= 1.0,
        "one line and a 14 px gap: {} against {fresh}",
        height(&app)
    );
    type_name(&mut app, entity, "a");
    assert!(app.world.resource::<EditorPlatform>().new_project.error.is_empty());
    assert!(!error(&app));
    assert_eq!(height(&app), fresh);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn new_project_cancel_discards_the_form_without_changing_the_document() {
    let (mut app, thread, entity) = fixture();
    thread.handle().command(|session| session.new_world(None)).unwrap();
    thread.handle().command(|session| session.create_node()).unwrap();
    run_until_idle(&mut app);
    let before = thread.handle().read().snapshot;
    begin(&mut app, entity);
    assert!(app.world.resource::<EditorPlatform>().new_project.open);
    type_name(&mut app, entity, "uncreated-project");
    assert_eq!(
        app.world.resource::<EditorPlatform>().new_project.name,
        "uncreated-project"
    );
    assert!(
        !app.world
            .resource_mut::<acacia_window::WindowMenus>()
            .activate(PRIMARY_WINDOW_ID, "undo", false)
    );
    let cancel = menus::point(&app, entity, "new-project-cancel", None);
    click_at(&mut app, cancel);
    let platform = app.world.resource::<EditorPlatform>();
    assert!(!platform.new_project.open);
    assert!(platform.requests.is_empty());
    drop(platform);
    assert_eq!(thread.handle().read().snapshot.nodes, before.nodes);
    begin(&mut app, entity);
    assert!(app.world.resource::<EditorPlatform>().new_project.name.is_empty());
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn project_confirm_submits_one_draft_and_locks_the_form_until_completion() {
    let (mut app, thread, entity) = fixture();
    begin(&mut app, entity);
    type_name(&mut app, entity, "new-game");
    let confirm = menus::point(&app, entity, "new-project-confirm", None);
    click_at(&mut app, confirm);
    click_at(&mut app, confirm);
    let platform = app.world.resource::<EditorPlatform>();
    assert!(platform.dialog_open);
    assert!(
        matches!(platform.requests.as_slice(), [PlatformRequest::CreateProject(draft)] if draft.name == "new-game")
    );
    drop(platform);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

fn row_text(row: &acacia_ui_mount::UICollectionRecord, field: &str) -> String {
    row.field(acacia_ui_api::UICollectionFieldId::from_name(field))
        .and_then(acacia_ui_mount::UIBindingValue::as_text)
        .unwrap_or_default()
        .to_string()
}

/// Each template card carries its label, its description and the name of its
/// icon, and only the draft's template is marked selected.
#[test]
fn template_cards_publish_their_label_description_and_icon() {
    use acacia_editor_host::new_project::NewProjectTemplate;
    let (mut app, thread, entity) = fixture();
    let template = |id: &str, label: &str, description: &str, icon: &str| NewProjectTemplate {
        id: id.into(),
        label: label.into(),
        description: description.into(),
        icon: icon.into(),
    };
    app.world.resource_mut::<EditorPlatform>().templates = vec![
        template("first", "First", "Does the first thing", "cube"),
        template("second", "Second", "Does the second thing", "squares-2x2"),
    ];
    begin(&mut app, entity);
    app.world.resource_mut::<EditorPlatform>().new_project.template = "second".into();
    type_name(&mut app, entity, "a");
    let rows = activity::rows(&app, entity, "project-templates");
    let cards = rows
        .iter()
        .map(|row| {
            [
                row_text(row, "label"),
                row_text(row, "description"),
                row_text(row, "icon"),
                row_text(row, "class"),
            ]
        })
        .collect::<Vec<_>>();
    assert_eq!(
        cards,
        [
            ["First", "Does the first thing", "cube", ""],
            ["Second", "Does the second thing", "squares-2x2", "selected"],
        ]
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// The footer shows the path the project will be created at and follows the
/// name field.
#[test]
fn the_footer_names_the_path_the_project_will_be_created_at() {
    let (mut app, thread, entity) = fixture();
    begin(&mut app, entity);
    let target = |app: &App| {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        let element = document.element_handle(&app.world, "new-project-target").unwrap();
        acacia_ui_mount::presentation_text(&app.world, document, element).unwrap()
    };
    let location = app.world.resource::<EditorPlatform>().new_project.location.clone();
    assert_eq!(target(&app), location, "no name yet");
    type_name(&mut app, entity, "arena");
    assert_eq!(
        std::path::Path::new(&target(&app)),
        std::path::Path::new(&location).join("arena")
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// A card shows its template's editor icon at 12 px, 6 px before the label.
/// The footer sits 4 px further below the cards than the dialog's row gap,
/// as paint draws them, and holds the path level with the buttons: the
/// path's line is as tall as the buttons, so the two share a middle.
#[test]
fn template_cards_and_the_footer_keep_the_design_spacing() {
    let (mut app, thread, entity) = fixture();
    app.world.resource_mut::<EditorPlatform>().templates = vec![acacia_editor_host::new_project::NewProjectTemplate {
        id: "core".into(),
        label: "Core".into(),
        description: "An empty world".into(),
        icon: "wrench-screwdriver".into(),
    }];
    begin(&mut app, entity);
    let card = |local: &str| {
        let element = component_icons::item(&app, entity, "project-templates", "core", local);
        let store = app.world.resource::<UIDocumentStore>();
        acacia_ui_mount::presentation_element_rect(&app.world, store.get(entity).unwrap(), element).unwrap()
    };
    let icon = component_icons::item(&app, entity, "project-templates", "core", "project-template-icon");
    component_icons::assert_icon(&app, entity, icon, "wrench-screwdriver", 12.0);
    let (icon, label) = (card("project-template-icon"), card("project-template-label"));
    assert_eq!(label.x - icon.x, 18.0, "12 px icon and 6 px gap");
    let rect = |id: &str| asset_browser::rect(&app, entity, id, None);
    let (templates, target, confirm) = (
        rect("project-templates"),
        rect("new-project-target"),
        rect("new-project-confirm"),
    );
    assert_eq!(
        painted_edge(&app, confirm.y) - painted_edge(&app, templates.y + templates.height.get()),
        18.0,
        "14 px row gap and 4 px footer padding"
    );
    let middle = |rect: acacia_ui_api::UIElementRect| rect.y + rect.height.get() / 2.0;
    assert_eq!(middle(target), middle(confirm), "the path is level with the buttons");
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// Each field's label sits 4 px above it, and the Template label 6 px above
/// the cards, as the design spaces them.
#[test]
fn the_dialog_keeps_the_design_label_gaps() {
    let (mut app, thread, entity) = fixture();
    begin(&mut app, entity);
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    let views = acacia_ui_mount::UIWorldViews::new(&app.world);
    let view = views.tree(document);
    let rect =
        |node: acacia_core::Entity| acacia_ui_mount::presentation_element_rect(&app.world, document, node).unwrap();
    let node = |id: &str| {
        document
            .resolve(&app.world, document.element_handle(&app.world, id).unwrap())
            .unwrap()
    };
    let below_label = |control: acacia_core::Entity| {
        let label = rect(view.children(view.parent(control).unwrap())[0]);
        rect(control).y - (label.y + label.height.get())
    };
    let location_row = view.parent(node("new-project-location")).unwrap();
    assert_eq!(
        [
            below_label(node("new-project-name")),
            below_label(location_row),
            below_label(node("project-templates")),
        ],
        [4.0, 4.0, 6.0]
    );
    drop(views);
    drop(store);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// The fields and buttons are the design's 24 px large controls.
#[test]
fn the_dialog_fields_and_buttons_are_24_px_tall() {
    let (mut app, thread, entity) = fixture();
    begin(&mut app, entity);
    let heights = [
        "new-project-name",
        "new-project-location",
        "new-project-browse",
        "new-project-cancel",
        "new-project-confirm",
    ]
    .map(|id| asset_browser::rect(&app, entity, id, None).height.get());
    assert_eq!(heights, [24.0; 5]);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// Create is the design's primary button, drawn at weight 600.
#[test]
fn the_create_button_is_semibold() {
    let (mut app, thread, entity) = fixture();
    begin(&mut app, entity);
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    let confirm = document
        .resolve(
            &app.world,
            document.element_handle(&app.world, "new-project-confirm").unwrap(),
        )
        .unwrap();
    assert_eq!(document.style(&app.world, confirm).font_weight, 600);
    drop(store);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn rename_project_dialog_shows_save_name_reports_errors_and_renames_open_project() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("kept-folder");
    std::fs::create_dir_all(&project_dir).unwrap();
    std::fs::write(
        project_dir.join("lantern.acaprj"),
        "[project]\nsave_name = \"lantern-saves\"\nversion = \"0.1.0\"\n\n[engine.packages]\nenabled = []\n",
    )
    .unwrap();

    let open_dir = project_dir.clone();
    let thread = acacia_editor_host::session_thread::SessionThread::spawn(move || {
        acacia_editor::session::EditorSession::open_project(&open_dir, None)
            .unwrap()
            .0
    })
    .unwrap();
    let (mut app, thread, entity) = fixture_from(thread);
    run_until_idle(&mut app);

    menus::open(&mut app, entity, "menu-file");
    let item = menus::point(&app, entity, "menu-file", Some("rename-project"));
    click_at(&mut app, item);
    assert!(app.world.resource::<EditorPlatform>().rename_project.open);

    let text_of = |app: &App, id: &str| {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        let el = document.element_handle(&app.world, id).unwrap();
        acacia_ui_mount::presentation_text(&app.world, document, el).unwrap()
    };
    let error_visible = |app: &App| {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        !acacia_ui_mount::presentation_hidden(
            &app.world,
            document,
            document.element_handle(&app.world, "rename-project-error").unwrap(),
        )
        .unwrap()
    };

    // Save name is shown before confirming.
    assert!(
        text_of(&app, "rename-project-save-note").contains("lantern-saves"),
        "rename dialog must show the save name before confirming: {}",
        text_of(&app, "rename-project-save-note")
    );
    assert!(!error_visible(&app));

    let rename_source = |app: &App| {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        let field = document.element_handle(&app.world, "rename-project-name").unwrap();
        acacia_ui_mount::UIActionSource::new(&app.world, document, document.resolve(&app.world, field).unwrap())
    };

    // Invalid name shows error inside the dialog without closing.
    let source = rename_source(&app);
    type_field(&mut app, entity, &source, "Invalid Name");
    let confirm = menus::point(&app, entity, "rename-project-confirm", None);
    click_at(&mut app, confirm);
    assert!(app.world.resource::<EditorPlatform>().rename_project.open);
    assert!(error_visible(&app));
    assert!(text_of(&app, "rename-project-error").contains("lowercase"));
    assert!(project_dir.join("lantern.acaprj").is_file());

    // Valid name via Enter renames the open project and updates editor chrome.
    let source = rename_source(&app);
    type_field(&mut app, entity, &source, "beacon");
    assert!(!error_visible(&app));
    let source = rename_source(&app);
    submit_field(&mut app, entity, source);
    run_until_idle(&mut app);

    assert!(!app.world.resource::<EditorPlatform>().rename_project.open);
    assert!(!project_dir.join("lantern.acaprj").exists());
    assert!(project_dir.join("beacon.acaprj").is_file());
    assert!(project_dir.is_dir(), "project folder must never be renamed");
    assert_eq!(text_of(&app, "top-project-name"), "beacon");
    let manifest = acacia_project::manifest::ProjectManifest::load(&project_dir).unwrap();
    assert_eq!(manifest.project.name, "beacon");
    assert_eq!(manifest.project.effective_save_name(), "lantern-saves");

    app.shutdown().unwrap();
    thread.stop().unwrap();
}
