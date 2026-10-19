use super::*;
use acacia_app::{
    SettingsFieldDef, SettingsFieldType, SettingsSchema, SettingsScope, SettingsSection,
};
use acacia_editor::{
    dock::controller::DockState, session::EditorSession, settings_fields::SettingsCategory,
};
use acacia_editor_host::managed_editor::{
    EditorSettingsPageDeclaration, ExtensionProvider, LoadedEditorDeclarations,
    ManagedEditorDeclarations,
};

/// The settings target's section titles, in the order the Inspector lists them.
fn section_titles(thread: &SessionThread) -> Vec<String> {
    fields::panel(thread)
        .rows
        .into_iter()
        .filter(|row| row.editor_kind == "section-header")
        .map(|row| row.group)
        .collect()
}

fn source(app: &App, entity: acacia_core::Entity, name: &str) -> acacia_ui::UiActionSource {
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(entity).unwrap();
    let element = document.element_handle(name).unwrap();
    acacia_ui::UiActionSource::new(document, document.resolve(element).unwrap())
}

fn page(path: &str, scope: &str, keywords: &[&str]) -> EditorSettingsPageDeclaration {
    EditorSettingsPageDeclaration {
        path: path.into(),
        scope: scope.into(),
        keywords: keywords.iter().map(|word| word.to_string()).collect(),
    }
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
                    ExtensionProvider::Rust,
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
    let header = fields::panel(&thread)
        .rows
        .into_iter()
        .find(|row| row.group == "Project/Acme")
        .unwrap();
    assert_eq!(
        menu_items::row_text(
            &app,
            entity,
            "inspector-fields",
            &header.key,
            "section-title"
        ),
        "Project/Acme"
    );

    let search = source(&app, entity, "settings-search");
    type_field(&mut app, entity, &search, "ANVIL");
    assert_eq!(
        section_titles(&thread),
        ["Project/Acme"],
        "a keyword finds its page alone, ignoring case"
    );
    type_field(&mut app, entity, &search, "preferences/");
    assert_eq!(section_titles(&thread), ["Preferences/Grid"]);
    type_field(&mut app, entity, &search, "no such setting");
    assert!(section_titles(&thread).is_empty());
    // Escape empties the search, and every section shows again.
    finish_field(
        &mut app,
        entity,
        search,
        acacia_ui_api::UiActionKind::Cancel,
    );
    assert_eq!(section_titles(&thread), titles);
    assert!(thread
        .handle()
        .read()
        .snapshot
        .presentation
        .inspector
        .settings_search
        .is_empty());
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn user_scope_settings_save_outside_the_project() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("project");
    EditorSession::create_project(&root, None).unwrap();
    let (_, mut session) = acacia_editor_host::project_init::open_project(&root).unwrap();
    session.set_settings_categories(vec![SettingsCategory::new(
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
    .with_scope(SettingsScope::User)]);
    let paths = acacia_paths::AcaciaPaths::from_root(temp.path().join("user"));
    let (mut app, thread, entity) =
        service_fixture_in(session, DockState::with_paths(paths.clone()));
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
        let store = app.world.resource::<UiDocumentStore>();
        let document = store.get(entity).unwrap();
        acacia_ui::UiActionSource::new(document, document.resolve(field).unwrap())
    };
    type_field(&mut app, entity, &field, "24");
    submit_field(&mut app, entity, field);

    let saved = paths.project_settings_dir(&root).join("grid.acaciadata");
    assert!(
        saved.is_file(),
        "the user's settings are saved at {saved:?}"
    );
    assert!(!saved.starts_with(&root));
    assert!(
        !root.join("settings").join("user").exists(),
        "nothing user-scoped is written into the project"
    );
    assert_eq!(row().value, "24", "the page reads its saved value back");
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
