use super::*;

#[test]
fn shutting_down_the_extensions_forgets_the_shown_settings_page() {
    crate::initialize_editor_registry();
    let services = crate::editor_services::fixture::services_for_session(acacia_editor::session::EditorSession::new());
    *services.settings_pages.borrow_mut() = SettingsPages {
        shown: Some(("Project/Physics".to_owned(), Ok(()))),
        live: Some(SettingsPageState {
            path: "Project/Physics".into(),
            document: Some("assets/editor/Physics.html".into()),
            repaints: 3,
            instance: 7,
        }),
    };
    assert_eq!(
        services.settings_page(),
        Some(PresentedSettingsPage {
            path: "Project/Physics".into(),
            instance: 7,
            document: Some("assets/editor/Physics.html".into()),
            repaints: 3,
        })
    );

    services.shutdown_extensions();
    assert_eq!(services.settings_page(), None);
}
