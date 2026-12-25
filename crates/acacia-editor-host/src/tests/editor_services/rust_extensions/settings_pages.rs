use super::*;

/// The fixture's `Fixture/Live Settings` page loads `LiveSettings.html` and
/// asks for one repaint.
#[test]
fn shown_settings_page_reads_live_snapshot_from_provider() {
    let fixture = Fixture::new(&[]);
    let services = fixture.services();
    fixture.install(&services);

    services
        .dock()
        .borrow_mut()
        .open_or_select_panel(acacia_editor::panels::INSPECTOR);
    {
        let mut session = services.session().borrow_mut();
        session.select_project_settings();
        session.toggle_section_fold("settings-page:Fixture/Live Settings");
    }

    services.sync_settings_page();
    let page = services.settings_page().expect("live settings page must populate");
    assert_eq!(page.path, "Fixture/Live Settings");
    assert_eq!(page.document.as_deref(), Some("assets/editor/LiveSettings.html"));
    assert_eq!(page.repaints, 1);
    services.shutdown_extensions();
}
