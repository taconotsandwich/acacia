use super::*;

#[test]
fn select_compiles_options_into_one_immutable_popup_and_inferrs_selection_bindings() {
    let document = compile(r#"<select id="pick" data-bind-selected-key="pick"><option value="a">Alpha</option><option value="b" selected>Beta</option></select><select multiple data-bind-selected-keys="picks"><option>A</option></select>"#).unwrap();
    let select = document
        .nodes()
        .iter()
        .find_map(|node| match &node.kind {
            CompiledNodeKind::Element(element) if document.string(element.tag) == "select" => {
                Some(element)
            }
            _ => None,
        })
        .unwrap();
    assert_eq!(select.children.len(), 1);
    let popup = document.element(select.children[0]).unwrap();
    assert_eq!(document.string(popup.tag), "context-menu");
    assert_eq!(popup.children.len(), 2);
    assert_eq!(document.bindings().len(), 2);
    let bytes = document.to_bytes();
    assert_eq!(CompiledUiDocument::from_bytes(&bytes).unwrap(), document);
}

#[test]
fn duplicate_static_option_keys_are_rejected_before_mount() {
    let errors =
        compile(r#"<select><option value="a">A</option><option value="a">B</option></select>"#)
            .unwrap_err();
    assert!(
        kinds(&errors)
            .iter()
            .any(|kind| matches!(kind, UiCompileErrorKind::InvalidSelectOptions { .. }))
    );
}
