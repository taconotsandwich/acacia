use super::*;
#[test]
fn edit_ui_document_element_field_journaled_rewrites_markup() {
    let temp = tempfile::tempdir().unwrap();
    write_ui_test_project_manifest(temp.path());
    let mut state = EditorState::default();
    state.set_project("Test", temp.path().display().to_string(), "Project loaded.");
    let service = project_import_service_for_project(temp.path()).unwrap();
    let path = create_ui_document_asset(&service, &mut state, "hud").unwrap();
    let asset_id = state
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == path)
        .unwrap()
        .id
        .clone();
    let file = temp.path().join(&path);

    let operation = edit_ui_document_element_field_journaled(
        &service, &mut state, &asset_id, "button", "text", "Play",
    )
    .unwrap();

    assert!(operation.has_effect());
    let edited = std::fs::read_to_string(&file).unwrap();
    assert!(edited.contains(">Play</button>"));
    assert!(edited.contains("data-acacia-id=\"button\""));

    operation.undo(&service).unwrap();
    assert!(
        std::fs::read_to_string(&file)
            .unwrap()
            .contains(">Click</button>")
    );

    operation.redo(&service).unwrap();
    assert!(
        std::fs::read_to_string(&file)
            .unwrap()
            .contains(">Play</button>")
    );
}

/// A UIDocument authoring fixture that exercises the fidelity gate: a doctype, a
/// comment, an inline `<style>` block, and a small nested tree. Element ops must
/// keep every byte outside their own splice identical.
const UI_ELEMENT_FIXTURE: &str = "<!doctype html>\n<!-- hud authoring fixture -->\n<html>\n  <head>\n    <style>\n      #panel-root { padding: 12px; }\n      .row { display: flex; }\n    </style>\n  </head>\n  <body>\n    <panel data-acacia-id=\"panel-root\" id=\"panel-root\" class=\"root\">\n      <label data-acacia-id=\"title\" class=\"row\">Title</label>\n      <button data-acacia-id=\"start\">Start</button>\n      <button data-acacia-id=\"quit\">Quit</button>\n    </panel>\n  </body>\n</html>\n";

pub(super) fn project_with_ui_fixture() -> (
    tempfile::TempDir,
    EditorState,
    acacia_import::ProjectImportService,
    String,
    PathBuf,
) {
    let temp = tempfile::tempdir().unwrap();
    write_ui_test_project_manifest(temp.path());
    let mut state = EditorState::default();
    state.set_project("Test", temp.path().display().to_string(), "Project loaded.");
    let service = project_import_service_for_project(temp.path()).unwrap();
    let path = create_ui_document_asset(&service, &mut state, "hud").unwrap();
    let file = temp.path().join(&path);
    std::fs::write(&file, UI_ELEMENT_FIXTURE).unwrap();
    refresh_project_assets(&service, &mut state).unwrap();
    let asset_id = state
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == path)
        .unwrap()
        .id
        .clone();
    (temp, state, service, asset_id, file)
}

#[test]
fn move_ui_document_element_journaled_reorders_and_restores_exact_bytes() {
    let (_temp, mut state, service, asset_id, file) = project_with_ui_fixture();
    let before = std::fs::read(&file).unwrap();

    let operation = move_ui_document_element_journaled(
        &service,
        &mut state,
        &asset_id,
        "quit",
        "start",
        InsertPosition::Before,
    )
    .unwrap();
    assert!(operation.has_effect());

    let after = std::fs::read_to_string(&file).unwrap();
    // quit now precedes start, and the prolog + inline style are untouched.
    let quit_at = after.find("data-acacia-id=\"quit\"").unwrap();
    let start_at = after.find("data-acacia-id=\"start\"").unwrap();
    assert!(quit_at < start_at);
    assert!(after.starts_with("<!doctype html>\n<!-- hud authoring fixture -->"));
    assert!(after.contains("#panel-root { padding: 12px; }"));

    operation.undo(&service).unwrap();
    assert_eq!(std::fs::read(&file).unwrap(), before);
    operation.redo(&service).unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), after);
}

#[test]
fn move_ui_document_element_into_own_subtree_is_rejected() {
    let (_temp, mut state, service, asset_id, file) = project_with_ui_fixture();
    let before = std::fs::read(&file).unwrap();

    let error = move_ui_document_element_journaled(
        &service,
        &mut state,
        &asset_id,
        "panel-root",
        "title",
        InsertPosition::Into,
    )
    .unwrap_err();
    assert!(matches!(error, UiAuthoringError::UiDocument(_)));
    // A rejected move leaves the file byte-identical.
    assert_eq!(std::fs::read(&file).unwrap(), before);
}

#[test]
fn delete_ui_document_element_journaled_removes_only_its_line() {
    let (_temp, mut state, service, asset_id, file) = project_with_ui_fixture();
    let before = std::fs::read_to_string(&file).unwrap();

    let operation =
        delete_ui_document_element_journaled(&service, &mut state, &asset_id, "start").unwrap();
    assert!(operation.has_effect());

    let after = std::fs::read_to_string(&file).unwrap();
    let deleted_line = "      <button data-acacia-id=\"start\">Start</button>\n";
    assert_eq!(before.replace(deleted_line, ""), after);

    operation.undo(&service).unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), before);
    operation.redo(&service).unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), after);
}

#[test]
fn duplicate_ui_document_element_journaled_inserts_copy_with_fresh_id() {
    let (_temp, mut state, service, asset_id, file) = project_with_ui_fixture();
    let before = std::fs::read_to_string(&file).unwrap();

    let (operation, new_id) =
        duplicate_ui_document_element_journaled(&service, &mut state, &asset_id, "start").unwrap();
    assert!(operation.has_effect());
    assert_eq!(new_id, "start-copy");

    let after = std::fs::read_to_string(&file).unwrap();
    // The copy sits directly after the original; removing exactly the inserted
    // block restores the file, proving everything else is byte-identical.
    let insertion = "\n      <button data-acacia-id=\"start-copy\">Start</button>";
    assert_eq!(after.replace(insertion, ""), before);
    // Both ids are present exactly once (the original id is not a prefix match).
    assert_eq!(after.matches("data-acacia-id=\"start\"").count(), 1);
    assert_eq!(after.matches("data-acacia-id=\"start-copy\"").count(), 1);

    operation.undo(&service).unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), before);
    operation.redo(&service).unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), after);
}

#[test]
fn rename_ui_document_element_id_journaled_touches_only_the_id_attribute() {
    let (_temp, mut state, service, asset_id, file) = project_with_ui_fixture();
    let before = std::fs::read_to_string(&file).unwrap();

    let operation = rename_ui_document_element_id_journaled(
        &service,
        &mut state,
        &asset_id,
        "panel-root",
        "hud",
    )
    .unwrap();
    assert!(operation.has_effect());

    let after = std::fs::read_to_string(&file).unwrap();
    // Only the standalone `id` attribute changes; `data-acacia-id` is untouched.
    // The leading space makes the pattern match the id attribute alone, never the
    // `data-acacia-id` that ends in the same characters.
    assert_eq!(before.replace(" id=\"panel-root\"", " id=\"hud\""), after);
    assert!(after.contains("data-acacia-id=\"panel-root\" id=\"hud\" class=\"root\""));

    operation.undo(&service).unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), before);
}

#[test]
fn rename_ui_document_element_id_journaled_removes_id_on_empty_value() {
    let (_temp, mut state, service, asset_id, file) = project_with_ui_fixture();

    let operation =
        rename_ui_document_element_id_journaled(&service, &mut state, &asset_id, "panel-root", "")
            .unwrap();
    assert!(operation.has_effect());

    let after = std::fs::read_to_string(&file).unwrap();
    assert!(after.contains("<panel data-acacia-id=\"panel-root\" class=\"root\">"));
    assert!(!after.contains(" id=\"panel-root\""));
}
