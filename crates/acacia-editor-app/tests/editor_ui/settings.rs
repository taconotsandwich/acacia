use super::*;
use acacia_app::{SettingsFieldDef, SettingsFieldType, SettingsSchema, SettingsScope, SettingsSection};
use acacia_editor::{
    dock::controller::DockState, presentation::inspector::InspectorRow, session::EditorSession,
    settings_fields::SettingsCategory, state::EditorState,
};
use acacia_editor_host::managed_editor::{
    EditorSettingsPageDeclaration, ExtensionProvider, LoadedEditorDeclarations, ManagedEditorDeclarations,
    fixture::{build_fixture_assembly, managed_editor_dir},
    presentation::EditorDeclarationSnapshot,
};
use acacia_editor_ui::authoring::EditorAuthoring;
use acacia_ui_mount::UICanvasMount;

#[path = "settings/failure.rs"]
mod failure;

/// The settings target's section titles, in the order the Inspector lists them.
fn section_titles(thread: &SessionThread) -> Vec<String> {
    fields::panel(thread)
        .rows
        .into_iter()
        .filter(|row| row.editor_kind == "section-header")
        .map(|row| row.group)
        .collect()
}

fn source(app: &App, entity: acacia_core::Entity, name: &str) -> acacia_ui_mount::UIActionSource {
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    let element = document.element_handle(&app.world, name).unwrap();
    acacia_ui_mount::UIActionSource::new(&app.world, document, document.resolve(&app.world, element).unwrap())
}

fn page(path: &str, scope: &str, keywords: &[&str]) -> EditorSettingsPageDeclaration {
    EditorSettingsPageDeclaration {
        path: path.into(),
        scope: scope.into(),
        keywords: keywords.iter().map(|word| word.to_string()).collect(),
    }
}

/// The header row of the section titled `title`.
fn header(thread: &SessionThread, title: &str) -> InspectorRow {
    fields::panel(thread)
        .rows
        .into_iter()
        .find(|row| row.group == title && row.editor_kind == "section-header")
        .unwrap_or_else(|| panic!("no section is titled {title}"))
}

/// Click the title of the header of section `title`, as the user does to
/// open or leave a settings page. The list's horizontal scrollbar runs along
/// its bottom edge and takes the pointer there, so the click lands in the
/// upper part of the title, which a header scrolled to the bottom keeps
/// clear of it.
fn click_header(app: &mut App, thread: &SessionThread, entity: acacia_core::Entity, title: &str) {
    let rows = fields::panel(thread).rows;
    let index = rows
        .iter()
        .position(|row| row.group == title && row.editor_kind == "section-header")
        .unwrap();
    fields::scroll(app, entity, index as f32 * 26.0);
    let title = fields::element(app, entity, &rows[index], "field-fold");
    let rect = {
        let store = app.world.resource::<UIDocumentStore>();
        acacia_ui_mount::presentation_element_rect(&app.world, store.get(entity).unwrap(), title).unwrap()
    };
    click_at(app, [rect.x + rect.width.get() / 2.0, rect.y + rect.height.get() / 4.0]);
}

/// The settings page the Project Settings view shows now.
fn shown_page(thread: &SessionThread) -> Option<String> {
    thread
        .handle()
        .with_session(|session| session.shown_settings_page().map(str::to_owned))
        .unwrap()
}

/// A project-scope `grid` category with one integer field, `size`.
fn grid_category() -> SettingsCategory {
    SettingsCategory::new(
        "grid",
        "Grid",
        SettingsSchema {
            sections: vec![SettingsSection {
                title: "Grid".into(),
                fields: vec![SettingsFieldDef {
                    key: "size".into(),
                    label: "Size".into(),
                    field_type: SettingsFieldType::Int,
                    tooltip: None,
                    range: None,
                    variants: None,
                }],
            }],
        },
    )
}

#[test]
fn settings_page_appears_under_its_path_and_search_matches_keywords() {
    let (mut app, thread, entity) = service_fixture();
    thread
        .handle()
        .with_services(|services| {
            services
                .install_extensions(LoadedEditorDeclarations::from_provider(
                    ManagedEditorDeclarations {
                        settings_pages: vec![
                            page("Project/Acme", "project", &["anvil", "rocket"]),
                            page("Preferences/Grid", "user", &["snap"]),
                        ],
                        ..Default::default()
                    },
                    ExtensionProvider::Linked,
                ))
                .unwrap()
        })
        .unwrap();
    thread
        .handle()
        .with_session(|session| assert!(session.select_project_settings().is_success()))
        .unwrap();
    run_until_idle(&mut app);
    let titles = section_titles(&thread);
    assert!(titles.len() > 2, "the settings categories stay: {titles:?}");
    assert_eq!(
        titles[titles.len() - 2..],
        ["Preferences/Grid", "Project/Acme"],
        "each page is listed under its path, after the categories"
    );
    let acme = header(&thread, "Project/Acme");
    assert_eq!(
        menu_items::row_text(&app, entity, "inspector-fields", &acme.key, "section-title"),
        "Project/Acme"
    );

    assert!(
        header(&thread, "Project/Acme").collapsed && header(&thread, "Preferences/Grid").collapsed,
        "no page is open until it is selected"
    );
    assert_eq!(shown_page(&thread), None);

    // Clicking a page's header selects it, and only one page is open.
    click_header(&mut app, &thread, entity, "Project/Acme");
    assert!(!header(&thread, "Project/Acme").collapsed);
    assert_eq!(shown_page(&thread).as_deref(), Some("Project/Acme"));
    click_header(&mut app, &thread, entity, "Preferences/Grid");
    assert!(header(&thread, "Project/Acme").collapsed);
    assert!(!header(&thread, "Preferences/Grid").collapsed);
    assert_eq!(shown_page(&thread).as_deref(), Some("Preferences/Grid"));

    let search = source(&app, entity, "settings-search");
    type_field(&mut app, entity, &search, "ANVIL");
    assert_eq!(
        section_titles(&thread),
        ["Project/Acme"],
        "a keyword finds its page alone, ignoring case"
    );
    assert_eq!(
        shown_page(&thread),
        None,
        "a search that hides the selected page leaves it"
    );
    type_field(&mut app, entity, &search, "preferences/");
    assert_eq!(section_titles(&thread), ["Preferences/Grid"]);
    assert_eq!(
        shown_page(&thread).as_deref(),
        Some("Preferences/Grid"),
        "the path finds the selected page, which shows again"
    );
    type_field(&mut app, entity, &search, "no such setting");
    assert!(section_titles(&thread).is_empty());
    assert_eq!(shown_page(&thread), None);
    // Escape empties the search, and every section shows again.
    finish_field(
        &mut app,
        entity,
        search,
        acacia_ui_api::UIEventId::Submit.at(acacia_ui_api::UIEventPhase::Cancel),
    );
    assert_eq!(section_titles(&thread), titles);
    assert_eq!(shown_page(&thread).as_deref(), Some("Preferences/Grid"));
    click_header(&mut app, &thread, entity, "Preferences/Grid");
    assert_eq!(shown_page(&thread), None, "clicking the open page's header leaves it");
    assert!(
        thread
            .handle()
            .read()
            .snapshot
            .presentation
            .inspector
            .settings_search
            .is_empty()
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn user_scope_settings_save_outside_the_project() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("project");
    EditorSession::create_project(&root, None).unwrap();
    let (_, mut session) = acacia_editor_host::project_init::open_project(&root).unwrap();
    session.set_settings_categories(vec![grid_category().with_scope(SettingsScope::User)]);
    let paths = acacia_paths::AcaciaPaths::from_root(temp.path().join("user"));
    let (mut app, thread, entity) = service_fixture_in(session, DockState::with_paths(paths.clone()));
    thread
        .handle()
        .with_session(|session| assert!(session.select_project_settings().is_success()))
        .unwrap();
    run_until_idle(&mut app);
    let row = || {
        fields::panel(&thread)
            .rows
            .into_iter()
            .find(|row| row.field_key == "grid/size")
            .unwrap()
    };
    let field = fields::element(&app, entity, &row(), "field-value");
    let field = {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        acacia_ui_mount::UIActionSource::new(&app.world, document, document.resolve(&app.world, field).unwrap())
    };
    type_field(&mut app, entity, &field, "24");
    submit_field(&mut app, entity, field);

    let saved = paths.project_settings_dir(&root).join("grid.acaciadata");
    assert_eq!(
        SettingsScope::User.file(&root, Some(&paths), "grid"),
        Some(saved.clone()),
        "the runtime and the editor resolve the same user settings file"
    );
    assert!(saved.is_file(), "the user's settings are saved at {saved:?}");
    assert!(!saved.starts_with(&root));
    assert!(
        !root.join("settings").join("user").exists(),
        "nothing user-scoped is written into the project"
    );
    assert_eq!(row().value, "24", "the page reads its saved value back");
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

const ACME_DOCUMENT: &str = "assets/editor/Acme.html";

/// The project's editor plugin: the Acme page builds a GUI that reads and
/// sets the grid size, the other page builds one with no document, and each
/// page callback and the unload hook leave a line in the marker file `MARKER`.
const PAGES: &str = include_str!("settings/pages.cs");

/// The Acme page's document: one cyan fill with an Apply button and the size.
const ACME_MARKUP: &str = include_str!("settings/Acme.html");

/// An editor on a project whose C# editor plugin declares two settings pages,
/// or that runs the fixture package editor, whose pages are their twins.
struct PagesEditor {
    _dirs: [tempfile::TempDir; 2],
    project: std::path::PathBuf,
    app: App,
    thread: SessionThread,
    entity: acacia_core::Entity,
    /// The file the pages log their callbacks to.
    marker: std::path::PathBuf,
    /// The C# plugin's assembly; `None` runs the fixture package editor.
    assembly: Option<std::path::PathBuf>,
}

/// The pages' editor with the plugin loaded, the grid size saved as 24 and
/// the Inspector on Project Settings.
fn pages_editor(linked: bool) -> PagesEditor {
    crate::initialize_editor_registry();
    let project = tempfile::tempdir().unwrap();
    std::fs::write(
        project.path().join("acacia.toml"),
        "[project]\nname = \"pages\"\nversion = \"0.1.0\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = [\"acacia-ui\"]\n",
    )
    .unwrap();
    std::fs::create_dir_all(project.path().join("assets/editor")).unwrap();
    std::fs::write(project.path().join(ACME_DOCUMENT), ACME_MARKUP).unwrap();
    let worker = std::path::PathBuf::from(
        std::env::var_os("ACACIA_IMPORT_FIXTURE_WORKER_PATH")
            .expect("the editor UI recipe supplies the fixture worker"),
    );
    let imports = acacia_import::ProjectImportService::open_with_worker(
        project.path(),
        acacia_asset::RuntimeRole::Client,
        &acacia_asset::ImportTarget::editor(),
        &worker,
    )
    .unwrap();
    imports.import_all().unwrap();
    imports.shutdown().unwrap();
    let build = tempfile::tempdir().unwrap();
    let (marker, assembly) = if linked {
        (project.path().join("pages.log"), None)
    } else {
        let marker = build.path().join("pages.log");
        let source = PAGES.replace("MARKER", &serde_json::to_string(marker.to_str().unwrap()).unwrap());
        let assembly = build_fixture_assembly(&managed_editor_dir(), build.path(), &[("Pages.cs", &source)]);
        (marker, Some(assembly))
    };
    let mut editor = EditorState::default();
    editor.set_project("Pages", project.path().display().to_string(), "Loaded");
    let mut session = EditorSession::from_state(editor);
    session.set_settings_categories(vec![grid_category()]);
    assert!(session.set_project_setting("grid/size", "24").is_success());
    let (mut app, thread, entity) = if linked {
        linked_service_fixture_with(session)
    } else {
        service_fixture_with(session)
    };
    reload(&thread, project.path(), assembly.as_deref());
    thread
        .handle()
        .with_session(|session| assert!(session.select_project_settings().is_success()))
        .unwrap();
    carry_declarations(&mut app, &thread);
    PagesEditor {
        project: project.path().to_path_buf(),
        _dirs: [project, build],
        app,
        thread,
        entity,
        marker,
        assembly,
    }
}

/// Load the C# plugin's `assembly`, or without one the fixture package
/// editor, on `thread`.
fn reload(thread: &SessionThread, project: &std::path::Path, assembly: Option<&std::path::Path>) {
    let Some(assembly) = assembly.map(std::path::Path::to_path_buf) else {
        install_fixture_editor(thread, project);
        return;
    };
    thread
        .handle()
        .with_services(move |services| {
            services
                .reload_extensions(Some(&assembly))
                .map(|_| ())
                .map_err(|error| error.to_string())
        })
        .unwrap()
        .unwrap();
}

/// Hand the shell the session's declarations, as the app does with each
/// session frame; this driver has no app.
fn carry_declarations(app: &mut App, thread: &SessionThread) {
    let declarations = thread
        .handle()
        .with_services(|services| EditorDeclarationSnapshot::from_services(services))
        .unwrap();
    app.world.resource_mut::<EditorAuthoring>().declarations = declarations;
    run_until_idle(app);
}

/// What the pages logged since the last call.
fn drain(marker: &std::path::Path) -> String {
    let logged = std::fs::read_to_string(marker).unwrap_or_default();
    std::fs::write(marker, "").unwrap();
    logged
}

/// Whether the shell shows the settings page area, and where its content is.
fn page_area(app: &App, entity: acacia_core::Entity) -> (bool, acacia_ui_api::UIElementRect) {
    let store = app.world.resource::<UIDocumentStore>();
    let shell = store.get(entity).unwrap();
    let area = shell.element_handle(&app.world, "settings-page").unwrap();
    let content = shell.element_handle(&app.world, "settings-page-content").unwrap();
    (
        !acacia_ui_mount::presentation_hidden(&app.world, shell, area).unwrap(),
        acacia_ui_mount::presentation_element_rect(&app.world, shell, content).unwrap(),
    )
}

/// The canvas presenting the Acme document, if any.
fn acme_canvas(app: &App) -> Option<acacia_core::Entity> {
    app.world
        .resource::<UIDocumentStore>()
        .iter()
        .find(|(_, document)| document.element_handle(&app.world, "acme-apply").is_some())
        .map(|(canvas, _)| *canvas)
}

/// The centre of `element` of the Acme document.
fn acme_point(app: &App, canvas: acacia_core::Entity, element: &str) -> [f32; 2] {
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(canvas).unwrap();
    let rect = acacia_ui_mount::presentation_element_rect(
        &app.world,
        document,
        document.element_handle(&app.world, element).unwrap(),
    )
    .unwrap();
    [rect.x + rect.width.get() / 2.0, rect.y + rect.height.get() / 2.0]
}

fn grid_size(thread: &SessionThread) -> String {
    fields::panel(thread)
        .rows
        .into_iter()
        .find(|row| row.field_key == "grid/size")
        .unwrap()
        .value
}

/// Selecting a page builds its GUI, mounted in the page area under the
/// Inspector's sections, and the GUI edits the settings through the same
/// undoable, saved sections the Inspector shows. Selecting another page, the
/// Inspector leaving Project Settings, a reload and the end of the session
/// each deactivate the page first.
#[test]
fn settings_page_gui_builds_when_selected_and_deactivates_when_left() {
    settings_gui(false);
}

#[test]
fn linked_settings_page_gui_builds_when_selected_and_deactivates_when_left() {
    settings_gui(true);
}

fn settings_gui(linked: bool) {
    let _turn = managed_session_turn();
    let PagesEditor {
        _dirs,
        project,
        mut app,
        thread,
        entity,
        marker,
        assembly,
    } = pages_editor(linked);
    let titles = section_titles(&thread);
    assert_eq!(titles[titles.len() - 2..], ["Preferences/Other", "Project/Acme"]);
    assert_eq!(drain(&marker), "", "listing the pages runs none of their code");
    assert!(!page_area(&app, entity).0, "no page is shown yet");

    click_header(&mut app, &thread, entity, "Project/Acme");
    carry_declarations(&mut app, &thread);
    assert_eq!(
        drain(&marker),
        "acme:create 24\n",
        "selecting the page builds its GUI, which reads the saved size"
    );
    let shown = app
        .world
        .resource::<EditorAuthoring>()
        .declarations
        .settings_page
        .clone()
        .expect("the declarations carry the shown page");
    assert_eq!(shown.path, "Project/Acme");
    assert_eq!(shown.document.as_deref(), Some(ACME_DOCUMENT));
    let (visible, content) = page_area(&app, entity);
    assert!(visible, "the page area shows");
    assert!(content.width.get() > 0.0 && content.height.get() > 0.0, "{content:?}");
    let canvas = acme_canvas(&app).unwrap_or_else(|| panic!("no canvas presents {ACME_DOCUMENT}"));
    {
        let store = app.world.resource::<UIDocumentStore>();
        let shell = store.get(entity).unwrap();
        assert_eq!(
            app.world.get_component::<UICanvasMount>(canvas).as_deref(),
            Some(&UICanvasMount::new(
                entity,
                shell.element_handle(&app.world, "settings-page-content").unwrap(),
            )),
            "the page's document is mounted in the page area"
        );
    }
    let apply = acme_point(&app, canvas, "acme-apply");
    assert!(
        apply[0] > content.x
            && apply[1] > content.y
            && apply[0] < content.x + content.width.get()
            && apply[1] < content.y + content.height.get(),
        "the page lies in its area: {apply:?} in {content:?}"
    );

    click_at(&mut app, apply);
    carry_declarations(&mut app, &thread);
    {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(canvas).unwrap();
        assert_eq!(
            acacia_ui_mount::presentation_text(
                &app.world,
                document,
                document.element_handle(&app.world, "acme-size").unwrap(),
            )
            .unwrap(),
            "32",
            "the page reads back what it set"
        );
    }
    assert_eq!(
        grid_size(&thread),
        "32",
        "the Inspector's grid section reads the edit from its settings file"
    );
    assert!(
        acacia_app::SettingsScope::Project
            .file(&project, None, "grid")
            .is_some_and(|file| file.is_file())
    );
    assert!(thread.handle().command(|session| session.undo()).unwrap().is_success());
    assert_eq!(grid_size(&thread), "24", "the edit is undoable");

    click_header(&mut app, &thread, entity, "Preferences/Other");
    carry_declarations(&mut app, &thread);
    assert_eq!(
        drain(&marker),
        "acme:deactivate\nother:create\n",
        "selecting another page deactivates the first, then builds the other"
    );
    assert!(page_area(&app, entity).0);
    assert_eq!(
        acme_canvas(&app),
        None,
        "the left page's document is no longer presented"
    );

    assert!(
        thread
            .handle()
            .command(|session| session.new_world(None))
            .unwrap()
            .is_success()
    );
    assert!(
        thread
            .handle()
            .command(|session| session.create_node())
            .unwrap()
            .is_success()
    );
    carry_declarations(&mut app, &thread);
    assert_eq!(
        drain(&marker),
        "other:deactivate\n",
        "the Inspector leaving Project Settings deactivates the page"
    );
    assert!(!page_area(&app, entity).0);
    thread
        .handle()
        .with_session(|session| assert!(session.select_project_settings().is_success()))
        .unwrap();
    carry_declarations(&mut app, &thread);
    assert_eq!(drain(&marker), "other:create\n", "coming back shows it again");
    assert!(page_area(&app, entity).0);

    reload(&thread, &project, assembly.as_deref());
    assert_eq!(
        drain(&marker),
        "other:deactivate\nunloading\nother:create\n",
        "a reload deactivates the page before the code unloads, then builds it anew"
    );

    app.shutdown().unwrap();
    thread.stop().unwrap();
    assert_eq!(
        drain(&marker),
        "other:deactivate\nunloading\n",
        "the end of the session deactivates the page before the code unloads"
    );
}
