use super::*;
use acacia_app::SettingsScope;

fn user_preferences(f: &Fixture, enabled: bool) -> acacia_paths::AcaciaPaths {
    let paths = acacia_paths::AcaciaPaths::from_root(f.temp.path().join("user"));
    let file = paths
        .project_settings_dir(f.temp.path())
        .join("editor.acaciadata");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, format!("auto_refresh = {enabled}\n")).unwrap();
    f.session.borrow_mut().set_user_paths(Some(paths.clone()));
    paths
}

#[test]
fn auto_refresh_is_default_on_in_the_user_scope_settings_page() {
    crate::initialize_editor_registry();
    let f = Fixture::new();
    let categories = crate::project_init::project_settings_categories();
    let category = categories
        .iter()
        .find(|category| category.key == "editor")
        .expect("editor preferences category");
    assert_eq!(category.scope, SettingsScope::User);
    let paths = acacia_paths::AcaciaPaths::from_root(f.temp.path().join("user"));
    let mut session = f.session.borrow_mut();
    session.set_user_paths(Some(paths.clone()));
    session.set_settings_categories(categories.clone());
    assert_eq!(
        session.project_setting("editor/auto_refresh"),
        Some("true".into())
    );
    session.select_project_settings();
    let snapshot = session.snapshot();
    let row = snapshot
        .inspector_fields
        .iter()
        .find(|field| field.field_key == "editor/auto_refresh")
        .expect("Auto Refresh control");
    assert_eq!(row.name, "Auto Refresh");
    assert_eq!(row.editor_kind, "bool");
    assert!(
        session
            .set_project_setting("editor/auto_refresh", "false")
            .is_success()
    );
    let file = paths
        .project_settings_dir(f.temp.path())
        .join("editor.acaciadata");
    assert!(
        std::fs::read_to_string(file)
            .unwrap()
            .contains("auto_refresh = false")
    );
    assert!(
        !f.temp
            .path()
            .join("settings/user/editor.acaciadata")
            .exists()
    );
    drop(session);
    let mut state = acacia_editor::state::EditorState::default();
    state.set_project("Refresh", f.temp.path().to_str().unwrap(), "Loaded");
    let mut reopened = EditorSession::from_state(state).with_settings_categories(categories);
    reopened.set_user_paths(Some(paths));
    assert_eq!(
        reopened.project_setting("editor/auto_refresh"),
        Some("false".into())
    );
}

#[test]
fn auto_refresh_off_discards_pending_saves_and_starts_no_builds() {
    let mut f = Fixture::new();
    f.save_script();
    user_preferences(&f, false);
    f.tick(QUIET * 2);
    f.save_script();
    f.tick(QUIET * 2);
    assert_eq!(f.builds(), 0);
    user_preferences(&f, true);
    f.tick(QUIET * 2);
    f.tick(QUIET * 2);
    assert_eq!(f.builds(), 0);
    f.save_script();
    f.tick(QUIET);
    assert_eq!(f.builds(), 1);
    f.finish();
}

#[test]
fn manual_build_scripts_still_works_when_auto_refresh_is_off() {
    let mut f = Fixture::new();
    user_preferences(&f, false);
    let start = f
        .background
        .start_script_build(&mut f.session.borrow_mut(), false);
    assert!(start.worker_started);
    assert_eq!(f.builds(), 1);
    f.finish();
    assert_eq!(
        f.session.borrow().jobs()[0].status,
        EditorJobStatus::Succeeded
    );
}

#[test]
fn manual_build_captures_a_rust_save_before_the_next_background_tick() {
    let mut f = Fixture::with_native(true);
    f.save("gameplay/src/lib.rs");
    let start = f
        .background
        .start_script_build(&mut f.session.borrow_mut(), false);
    assert!(start.worker_started);
    f.finish();
    assert_eq!(*f.builder.requests.lock().unwrap(), [true]);
    f.tick(QUIET * 2);
    assert_eq!(f.builds(), 1);
}

#[test]
fn manual_build_brings_editor_plugins_up_to_date_when_auto_refresh_is_off() {
    let mut f = Fixture::with_editor_plugin();
    user_preferences(&f, false);
    f.tick(QUIET * 2);
    assert_eq!(f.builds(), 0);
    let start = f
        .background
        .start_script_build(&mut f.session.borrow_mut(), false);
    assert!(start.worker_started);
    f.finish();
    assert_eq!(*f.builder.requests.lock().unwrap(), [true]);
}
