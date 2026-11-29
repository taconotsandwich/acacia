use super::*;
use acacia_editor_ui::platform::{EditorPlatform, PlatformRequest};

fn begin(app: &mut App, entity: acacia_core::Entity) {
    menus::open(app, entity, "menu-file");
    let point = menus::point(app, entity, "menu-file", Some("new-project"));
    click_at(app, point);
}

fn name_source(app: &App, entity: acacia_core::Entity) -> acacia_ui_mount::UiActionSource {
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(entity).unwrap();
    let field = document.element_handle("new-project-name").unwrap();
    acacia_ui_mount::UiActionSource::new(document, document.resolve(field).unwrap())
}

fn type_name(app: &mut App, entity: acacia_core::Entity, value: &str) {
    let source = name_source(app, entity);
    type_field(app, entity, &source, value);
}

fn open(app: &App) -> bool {
    app.world.resource::<EditorPlatform>().new_project.open
}

/// Slint's scrim cancels on a click and the panel swallows one
/// (`new_project_dialog.slint` 22-41), nothing handles Escape, and Enter in
/// the name field creates (`accepted`, 70-73).
#[test]
fn the_scrim_cancels_the_panel_keeps_and_enter_creates() {
    let (mut app, thread, entity) = fixture();
    begin(&mut app, entity);
    let panel = asset_browser::rect(&app, entity, "new-project-dialog", None);
    click_at(&mut app, [panel.x + 8.0, panel.y + 8.0]);
    assert!(open(&app), "a click on the panel keeps it");
    viewport::keys(&mut app, &[("Escape", true), ("Escape", false)]);
    assert!(open(&app), "Escape keeps it");
    let scrim = asset_browser::rect(&app, entity, "new-project-backdrop", None);
    assert_eq!(scrim.y, 40.0, "the scrim leaves the menu bar");
    click_at(&mut app, [scrim.x + 8.0, scrim.y + 8.0]);
    assert!(!open(&app), "a click on the scrim cancels");
    assert!(app.world.resource::<EditorPlatform>().requests.is_empty());
    begin(&mut app, entity);
    type_name(&mut app, entity, "entered");
    let source = name_source(&app, entity);
    submit_field(&mut app, entity, source);
    let platform = app.world.resource::<EditorPlatform>();
    assert!(
        matches!(platform.requests.as_slice(), [PlatformRequest::CreateProject(draft)] if draft.name == "entered")
    );
    drop(platform);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// Slint's error row exists only while there is an error and grows the
/// dialog by its 12 px gap and one 14.52 px line (`new_project_dialog.slint`
/// 131-140); typing clears it. Layout snaps edges to whole pixels, so the
/// growth lands within a pixel of that.
#[test]
fn the_error_row_shows_only_with_an_error() {
    let (mut app, thread, entity) = fixture();
    begin(&mut app, entity);
    let error = |app: &App| {
        let store = app.world.resource::<UiDocumentStore>();
        let document = store.get(entity).unwrap();
        acacia_ui_mount::presentation_visible(
            document,
            document.element_handle("new-project-error").unwrap(),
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
        (height(&app) - fresh - 26.52).abs() <= 1.0,
        "one line and a 12 px gap: {} against {fresh}",
        height(&app)
    );
    type_name(&mut app, entity, "a");
    assert!(
        app.world
            .resource::<EditorPlatform>()
            .new_project
            .error
            .is_empty()
    );
    assert!(!error(&app));
    assert_eq!(height(&app), fresh);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn new_project_cancel_discards_the_form_without_changing_the_document() {
    let (mut app, thread, entity) = fixture();
    thread
        .handle()
        .command(|session| session.new_world(None))
        .unwrap();
    thread
        .handle()
        .command(|session| session.create_node())
        .unwrap();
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
    assert!(
        app.world
            .resource::<EditorPlatform>()
            .new_project
            .name
            .is_empty()
    );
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
