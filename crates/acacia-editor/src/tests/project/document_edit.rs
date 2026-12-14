use super::*;

fn edited(text: &str, path: &str, op: DocumentEditOp) -> String {
    let mut document = text.parse::<DocumentMut>().unwrap();
    apply_document_edit(&mut document, path, &op).unwrap();
    document.to_string()
}

fn table(key: &str, value: &str) -> acacia_binary::Value {
    acacia_binary::Value::Table(
        [(key.to_string(), acacia_binary::Value::String(value.to_string()))]
            .into_iter()
            .collect(),
    )
}

#[test]
fn a_missing_array_of_tables_is_written_as_sections() {
    let text = edited(
        "name = \"mix\"\n",
        "sends",
        DocumentEditOp::Set(acacia_binary::Value::Array(vec![table("source", "Music")])),
    );
    assert_eq!(text, "name = \"mix\"\n\n[[sends]]\nsource = \"Music\"\n");
}

#[test]
fn an_empty_table_goes_in_as_a_section_and_its_lists_under_it() {
    let empty = || acacia_binary::Value::Table(Default::default());
    let text = edited("name = \"mix\"\n", "bindings", DocumentEditOp::Set(empty()));
    assert_eq!(text, "name = \"mix\"\n\n[bindings]\n");
    let text = edited(
        &text,
        "bindings.parameters",
        DocumentEditOp::Set(acacia_binary::Value::Array(vec![table("name", "Level")])),
    );
    assert_eq!(
        text,
        "name = \"mix\"\n\n[bindings]\n\n[[bindings.parameters]]\nname = \"Level\"\n"
    );
}

#[test]
fn a_missing_array_of_values_stays_inline() {
    let text = edited(
        "name = \"mix\"\n",
        "tags",
        DocumentEditOp::Set(acacia_binary::Value::Array(vec![acacia_binary::Value::String(
            "loud".to_string(),
        )])),
    );
    assert_eq!(text, "name = \"mix\"\ntags = [\"loud\"]\n");
}

#[test]
fn an_empty_list_can_replace_sections_and_takes_its_next_table_as_one() {
    let text = edited(
        "[[buses]]\nname = \"Music\"\n",
        "buses",
        DocumentEditOp::Set(acacia_binary::Value::Array(Vec::new())),
    );
    assert_eq!(text.trim(), "buses = []");
    let text = edited(
        &text,
        "buses",
        DocumentEditOp::Insert {
            index: 0,
            value: table("name", "Voice"),
        },
    );
    assert_eq!(text.trim(), "[[buses]]\nname = \"Voice\"");
}

#[test]
fn the_absent_value_removes_a_key_wherever_it_is_written() {
    let absent = || DocumentEditOp::Set(absent_settings_value());
    let text = "# Kept.\nvca = \"Group\"\nside = { key = \"Music\", ratio = 4 }\n\n[[buses]]\nname = \"Music\"\nvca = \"Group\"\n";
    let removed = edited(text, "vca", absent());
    assert!(!removed.contains("\nvca = \"Group\"\nside"), "{removed}");
    let removed = edited(text, "side.key", absent());
    assert!(removed.contains("side = { ratio = 4 }"), "{removed}");
    let removed = edited(text, "buses[0].vca", absent());
    assert!(removed.ends_with("name = \"Music\"\n"), "{removed}");
    assert_eq!(edited(text, "missing", absent()), text);
}

#[test]
fn a_non_empty_array_of_tables_replaces_sections_as_sections() {
    let text = edited(
        "[[buses]]\nname = \"Music\"\n",
        "buses",
        DocumentEditOp::Set(acacia_binary::Value::Array(vec![table("name", "Voice")])),
    );
    assert_eq!(text.trim(), "[[buses]]\nname = \"Voice\"");
}
