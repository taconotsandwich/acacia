use super::*;

/// The fixture package editor's `Preferences/Broken` page fails to build its
/// GUI.
#[test]
fn failed_linked_settings_gui_deactivates_and_reports_once_per_showing() {
    let _turn = managed_session_turn();
    let PagesEditor {
        _dirs,
        mut app,
        thread,
        entity,
        marker,
        ..
    } = pages_editor(true);
    click_header(&mut app, &thread, entity, "Preferences/Broken");
    for _ in 0..3 {
        carry_declarations(&mut app, &thread);
    }
    assert_eq!(drain(&marker), "broken:create\nbroken:deactivate\n");
    assert!(!page_area(&app, entity).0);
    assert_eq!(
        thread
            .handle()
            .read()
            .snapshot
            .console_entries
            .iter()
            .filter(|entry| entry.message.contains("fixture settings GUI failed"))
            .count(),
        1
    );
    click_header(&mut app, &thread, entity, "Project/Acme");
    carry_declarations(&mut app, &thread);
    assert!(page_area(&app, entity).0);
    assert_eq!(drain(&marker), "acme:create 24\n");
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
