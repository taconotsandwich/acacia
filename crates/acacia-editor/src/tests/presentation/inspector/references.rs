use super::*;

#[test]
fn entity_row_resolves_name_and_carries_raw_value() {
    let nodes = [node("node-1", "Camera", None, 0), node("node-2", "Light", None, 1)].map(std::sync::Arc::new);
    let field = ref_field("node", "node-2");
    let row = inspector_row(&field, &options(&[], &nodes));

    assert_eq!(row.value.as_str(), "Light");
    assert_eq!(row.raw_value.as_str(), "node-2");
}

#[test]
fn entity_row_marks_dangling_reference() {
    let nodes = [std::sync::Arc::new(node("node-1", "Camera", None, 0))];
    let field = ref_field("node", "ghost-id");
    let row = inspector_row(&field, &options(&[], &nodes));

    assert!(
        row.value.as_str().starts_with("missing:"),
        "dangling node id should surface as a missing marker, got {:?}",
        row.value.as_str()
    );
    assert_eq!(row.raw_value.as_str(), "ghost-id");
}
