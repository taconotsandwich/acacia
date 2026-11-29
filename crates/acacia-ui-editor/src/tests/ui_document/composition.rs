use crate::ui_document::*;

const LIBRARY: &str = concat!(
    "<ui-component name=card>\n",
    "<ui-param name=count type=number></ui-param>\n",
    "<label data-acacia-id=instance>$count</label>\n",
    "</ui-component>\n"
);
const ENTRY: &str = concat!(
    "<!doctype html>\n<!-- keep the authored entry -->\n",
    "<html><head><link rel='ui-component' href='controls/card.html'></head><body>\n",
    "<panel data-acacia-id='panel'>\n",
    "  <ui-use data-acacia-id='instance' component='card' count='3'></ui-use>\n",
    "</panel>\n</body></html>\n"
);

fn fixture() -> (tempfile::TempDir, std::path::PathBuf) {
    let temp = tempfile::tempdir().unwrap();
    std::fs::create_dir(temp.path().join("controls")).unwrap();
    std::fs::write(temp.path().join("controls/card.html"), LIBRARY).unwrap();
    let entry = temp.path().join("main.html");
    std::fs::write(&entry, ENTRY).unwrap();
    (temp, entry)
}

#[test]
fn imported_parameters_describe_and_validate_the_draft_without_writing() {
    let (temp, entry) = fixture();
    let draft = edit_ui_element_field(Some(&entry), ENTRY, "instance", "attr:count", "7").unwrap();
    assert_eq!(draft, ENTRY.replace("count='3'", "count='7'"));
    let description = describe(Some(&entry), &draft).unwrap();
    assert!(description.compiles(), "{:?}", description.diagnostics());
    let selected = description.element_by_identity("instance").unwrap();
    assert_eq!(selected.tag, "ui-use");
    assert_eq!(selected.range.document, 0);
    let parameter = ui_element_controls(&description, selected.source)
        .into_iter()
        .find(|control| control.field == "attr:count")
        .unwrap();
    assert_eq!(parameter.value, "7");
    assert!(parameter.required);
    assert!(edit_ui_element_field(Some(&entry), &draft, "instance", "attr:count", "bad").is_err());
    assert_eq!(std::fs::read_to_string(&entry).unwrap(), ENTRY);
    assert_eq!(
        std::fs::read_to_string(temp.path().join("controls/card.html")).unwrap(),
        LIBRARY
    );
}

#[test]
fn structural_and_style_edits_resolve_component_imports() {
    let (_temp, entry) = fixture();
    let (inserted, id) =
        insert_ui_element_template(Some(&entry), ENTRY, "panel", "button").unwrap();
    let styled = set_inline_style_property(Some(&entry), &inserted, &id, "width", "20px").unwrap();
    let moved = move_ui_element(
        Some(&entry),
        &styled,
        &id,
        "instance",
        html_spans::InsertPosition::Before,
    )
    .unwrap();
    let (duplicated, _) = duplicate_ui_element(Some(&entry), &moved, "instance").unwrap();
    let renamed = rename_ui_element_html_id(Some(&entry), &duplicated, &id, "other").unwrap();
    let removed = delete_ui_element(Some(&entry), &renamed, &id).unwrap();
    check(Some(&entry), &removed).unwrap();
    assert!(removed.contains("count='3'"));
    let unstamped = ENTRY.replace(" data-acacia-id='instance'", "");
    let (stamped, count) = add_missing_authoring_ids(Some(&entry), &unstamped).unwrap();
    assert_eq!(count, 1);
    check(Some(&entry), &stamped).unwrap();
    assert_eq!(std::fs::read_to_string(&entry).unwrap(), ENTRY);
}

#[test]
fn changed_and_missing_imports_are_rechecked_before_accepting_an_edit() {
    let (temp, entry) = fixture();
    let library = temp.path().join("controls/card.html");
    check(Some(&entry), ENTRY).unwrap();
    std::fs::write(&library, LIBRARY.replace("type=number", "type=boolean")).unwrap();
    assert!(edit_ui_element_field(Some(&entry), ENTRY, "instance", "attr:count", "8").is_err());
    std::fs::remove_file(library).unwrap();
    let error = edit_ui_element_field(Some(&entry), ENTRY, "instance", "attr:count", "8")
        .unwrap_err()
        .to_string();
    assert!(error.contains("controls/card.html"), "{error}");
    assert_eq!(std::fs::read_to_string(&entry).unwrap(), ENTRY);
}

#[test]
fn html_attribute_forms_survive_component_edits_and_id_preparation() {
    let (_temp, entry) = fixture();
    let unquoted = ENTRY.replace("data-acacia-id='instance'", "data-acacia-id=instance");
    let edited =
        edit_ui_element_field(Some(&entry), &unquoted, "instance", "attr:count", "9").unwrap();
    assert_eq!(edited, unquoted.replace("count='3'", "count='9'"));
    let markup =
        "<html><body><input disabled><label data-acacia-id=input>Existing</label></body></html>";
    let (prepared, count) = add_missing_authoring_ids(None, markup).unwrap();
    assert_eq!(count, 1);
    assert_eq!(
        prepared,
        markup.replace(
            "<input disabled>",
            "<input disabled data-acacia-id=\"input-2\">"
        )
    );
}
