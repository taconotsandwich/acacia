use super::*;
use crate::tests::Editor;

#[test]
fn a_document_is_held_to_the_checks_of_its_data_type() {
    crate::initialize_editor_registry();
    let path = "assets/audio/stone.acaciadata";
    let found = diagnose("acacia.audio.audiosurfacematerial", path, "not = [toml");
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].is_error(), "{found:?}");
    assert_eq!(checked_path(), path);

    assert_eq!(diagnose("tests.unchecked", path, "not = [toml"), []);
}

#[test]
fn mixer_settings_that_cannot_be_read_are_an_error_and_not_a_default_mixer() {
    let editor = Editor::new(|route, _| Err(format!("No route '{route}' in this editor")));
    assert!(
        editor.inside(project_bus_names).is_ok(),
        "A project with no mixer settings has the default buses"
    );

    std::fs::create_dir_all(editor.project().join(MIXER_SETTINGS_PATH)).unwrap();
    assert!(editor.inside(project_bus_names).is_err());
}
