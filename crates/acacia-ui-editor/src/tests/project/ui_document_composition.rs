use super::*;
#[test]
fn ui_document_imported_parameters_edit_reimport_and_undo() {
    let (_temp, mut state, service, asset_id, file) = super::element_edits::project_with_ui_fixture();
    let library = file.with_file_name("card.html");
    let definition = concat!(
        "<acacia-component name=x-card>",
        "<acacia-param name=count type=number></acacia-param>",
        "<label>$count</label></acacia-component>",
    );
    std::fs::write(&library, definition).unwrap();
    let before = concat!(
        "<!doctype html>\n<!-- keep this comment -->\n",
        "<!DOCTYPE html><html><head><link rel='acacia-component' href='card.html'></head><body>\n",
        "<x-card acacia-id='instance' count='3'></x-card>\n",
        "</body></html>\n"
    );
    std::fs::write(&file, before).unwrap();
    refresh_project_assets(&service, &mut state).unwrap();
    state.select_asset(&asset_id);
    let rows =
        crate::presentation::ui_document::ui_document_inspector_rows(&state.snapshot(), &asset_id, "instance", false)
            .unwrap();
    let parameter = rows.rows.iter().find(|row| row.field_key == "attr:count").unwrap();
    assert_eq!(parameter.value, "3");

    let operation = edit_ui_document_element_field_journaled(
        &service,
        &mut state,
        &asset_id,
        "instance",
        &parameter.field_key,
        "7",
    )
    .unwrap();
    let after = before.replace("count='3'", "count='7'");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), after);
    assert!(operation.has_effect());
    assert!(
        edit_ui_document_element_field_journaled(&service, &mut state, &asset_id, "instance", "attr:count", "invalid",)
            .is_err()
    );
    assert_eq!(std::fs::read_to_string(&file).unwrap(), after);
    operation.undo(&service).unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), before);
    operation.redo(&service).unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), after);
    assert_eq!(std::fs::read_to_string(&library).unwrap(), definition);
}
