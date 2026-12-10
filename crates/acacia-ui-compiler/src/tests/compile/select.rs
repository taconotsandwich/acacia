use super::*;
#[test]
fn select_compiles_options_into_one_immutable_popup_and_inferrs_selection_bindings() {
    let document = compile(r#"<select id="pick" acacia-bind-selected-key="pick"><option value="a">Alpha</option><option value="b" selected>Beta</option></select><select multiple acacia-bind-selected-keys="picks"><option>A</option></select>"#).unwrap();
    let select = document
        .nodes()
        .iter()
        .find_map(|node| match &node.kind {
            CompiledNodeKind::Element(element) if document.string(element.tag) == "select" => Some(element),
            _ => None,
        })
        .unwrap();
    assert_eq!(select.children.len(), 1);
    let popup = document.element(select.children[0]).unwrap();
    assert_eq!(document.string(popup.tag), "menu");
    assert!(popup.is_select_picker);
    assert_eq!(popup.children.len(), 2);
    assert_eq!(document.bindings().len(), 2);
    let bytes = document.to_bytes();
    assert_eq!(CompiledUiDocument::from_bytes(&bytes).unwrap(), document);
}

#[test]
fn duplicate_static_option_keys_are_rejected_before_mount() {
    let errors = compile(r#"<select><option value="a">A</option><option value="a">B</option></select>"#).unwrap_err();
    assert!(
        kinds(&errors)
            .iter()
            .any(|kind| matches!(kind, UiCompileErrorKind::InvalidSelectOptions { .. }))
    );
}

#[test]
fn a_select_keeps_a_leading_button_as_its_own_child_after_the_picker() {
    let document = compile(concat!(
        r#"<select><button id="face"><selectedcontent></selectedcontent></button>"#,
        r#"<option>A</option><option>B</option></select>"#,
    ))
    .unwrap();
    let tag_of = |id: CompiledNodeId| document.string(document.element(id).unwrap().tag);
    let select = document
        .nodes()
        .iter()
        .find_map(|node| match &node.kind {
            CompiledNodeKind::Element(element) if document.string(element.tag) == "select" => Some(element),
            _ => None,
        })
        .unwrap();
    assert_eq!(select.children.len(), 2);
    let picker = document.element(select.children[0]).unwrap();
    assert!(picker.is_select_picker);
    assert_eq!(
        picker.children.iter().map(|&id| tag_of(id)).collect::<Vec<_>>(),
        ["option", "option"]
    );
    let button = document.element(select.children[1]).unwrap();
    assert_eq!(tag_of(select.children[1]), "button");
    assert_eq!(
        button.children.iter().map(|&id| tag_of(id)).collect::<Vec<_>>(),
        ["selectedcontent"]
    );
    assert!(select.children[0].index() < select.children[1].index());

    let errors = compile(r#"<select><option>A</option><button>late</button></select>"#).unwrap_err();
    assert!(
        kinds(&errors)
            .iter()
            .any(|kind| matches!(kind, UiCompileErrorKind::InvalidSelectOptions { .. })),
        "only a button in front of the options is the select's own"
    );
}
