use super::*;

#[test]
fn script_field_sets_script_flag_on_row() {
    let mut field = ref_field("text", "3");
    field.is_script = true;
    let row = inspector_row(&field, &options(&[], &[]));

    assert!(row.script);
    assert_eq!(row.editor_kind.as_str(), "text");
    assert_eq!(row.value.as_str(), "3");
}

#[test]
fn component_field_leaves_script_flag_clear_on_row() {
    let field = ref_field("text", "3");
    let row = inspector_row(&field, &options(&[], &[]));

    assert!(!row.script);
}

#[test]
fn script_array_header_row_carries_script_flag_for_routing() {
    // The "array-header" row of a script array must keep `script` set so the
    // inspector's add button routes `edit-array` to the script-array path
    // ("script") rather than the component-array path.
    let mut field = ref_field("array-header", "2");
    field.is_script = true;
    field.name = "Scores".to_string();
    field.field_key = "scores".to_string();
    let row = inspector_row(&field, &options(&[], &[]));

    assert!(row.script);
    assert_eq!(row.editor_kind.as_str(), "array-header");
    assert_eq!(row.field_key.as_str(), "scores");
    assert_eq!(row.array_index, -1);
}

#[test]
fn script_array_element_row_carries_script_flag_and_index() {
    // An expanded script array element row keeps `script` set (so its value
    // commit routes to `edit-script-field` via `name[i]`) and carries its
    // index (so the move/remove buttons route to the script-array path).
    let mut field = ref_field("int", "20");
    field.is_script = true;
    field.name = "[1]".to_string();
    field.field_key = "scores[1]".to_string();
    field.array_index = 1;
    let row = inspector_row(&field, &options(&[], &[]));

    assert!(row.script);
    assert_eq!(row.editor_kind.as_str(), "int");
    assert_eq!(row.field_key.as_str(), "scores[1]");
    assert_eq!(row.array_index, 1);
}
