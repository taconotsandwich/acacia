use super::*;
#[test]
fn select_compiles_options_into_a_picker_popup_and_infers_selection_bindings() {
    let document = compile(r#"<select id="pick" acacia-bind-selected-key="pick"><option value="a">Alpha</option><option value="b" selected>Beta</option></select><select multiple acacia-bind-selected-keys="picks"><option>A</option></select>"#).unwrap();
    let select = document
        .nodes
        .iter()
        .find_map(|node| match &node.kind {
            UINodeKind::Element(element) if element.tag == "select" => Some(element),
            _ => None,
        })
        .unwrap();
    assert_eq!(select.children.len(), 1);
    let popup = document.element(select.children[0]).unwrap();
    assert_eq!(popup.tag, "menu");
    assert!(popup.is_select_picker);
    assert_eq!(popup.children.len(), 2);
    assert_eq!(document.bindings.len(), 2);
    let bytes = document.to_node_bytes().unwrap();
    assert_eq!(UINodeDocument::from_node_bytes(&bytes).unwrap().1, document);
}

#[test]
fn duplicate_static_option_keys_are_rejected_before_mount() {
    let errors = compile(r#"<select><option value="a">A</option><option value="a">B</option></select>"#).unwrap_err();
    assert!(
        kinds(&errors)
            .iter()
            .any(|kind| matches!(kind, UICompileErrorKind::InvalidSelectOptions { .. }))
    );
}

#[test]
fn a_select_keeps_a_leading_button_as_its_own_child_after_the_picker() {
    let document = compile(concat!(
        r#"<select><button id="face"><selectedcontent></selectedcontent></button>"#,
        r#"<option>A</option><option>B</option></select>"#,
    ))
    .unwrap();
    let tag_of = |id: Uuid| document.element(id).unwrap().tag.as_str();
    let select = document
        .nodes
        .iter()
        .find_map(|node| match &node.kind {
            UINodeKind::Element(element) if element.tag == "select" => Some(element),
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
    let picker_pos = document.nodes.iter().position(|n| n.id == select.children[0]).unwrap();
    let button_pos = document.nodes.iter().position(|n| n.id == select.children[1]).unwrap();
    assert!(picker_pos < button_pos);

    let errors = compile(r#"<select><option>A</option><button>late</button></select>"#).unwrap_err();
    assert!(
        kinds(&errors)
            .iter()
            .any(|kind| matches!(kind, UICompileErrorKind::InvalidSelectOptions { .. })),
        "only a button in front of the options is the select's own"
    );
}

#[test]
fn select_accepts_optgroup_children_and_collection_backed_optgroups() {
    let document = compile(concat!(
        r#"<html><head><template name="choice">"#,
        r#"<option acacia-item-key="$key" acacia-bind-text="$item.label"></option>"#,
        r#"</template></head><body><select id="pick">"#,
        r#"<optgroup label="Static"><option>Alpha</option><option value="b">Beta</option></optgroup>"#,
        r#"<optgroup id="dyn" label="Dynamic" acacia-items="choices" acacia-item-template="choice">"#,
        r#"</optgroup></select></body></html>"#,
    ))
    .unwrap();
    let select = document
        .nodes
        .iter()
        .find_map(|node| match &node.kind {
            UINodeKind::Element(element) if element.tag == "select" => Some(element),
            _ => None,
        })
        .unwrap();
    let popup = document.element(select.children[0]).unwrap();
    assert!(popup.is_select_picker);
    assert_eq!(popup.children.len(), 2);
    let first_group = document.element(popup.children[0]).unwrap();
    assert_eq!(first_group.tag, "optgroup");
    assert_eq!(first_group.children.len(), 2);
    let first_opt = document.element(first_group.children[0]).unwrap();
    assert!(
        first_opt
            .attributes
            .iter()
            .any(|(name, value)| name == "value" && value == "Alpha")
    );
    assert_eq!(document.collection_views.len(), 1);
    assert_eq!(document.collection_views[0].element, popup.children[1]);

    let dup = compile(
        r#"<select><option value="a">A</option><optgroup label="G"><option value="a">B</option></optgroup></select>"#,
    )
    .unwrap_err();
    assert!(
        kinds(&dup)
            .iter()
            .any(|kind| matches!(kind, UICompileErrorKind::InvalidSelectOptions { .. }))
    );

    let bad_child = compile(r#"<select><optgroup label="G"><div>nope</div></optgroup></select>"#).unwrap_err();
    assert!(
        kinds(&bad_child)
            .iter()
            .any(|kind| matches!(kind, UICompileErrorKind::InvalidSelectOptions { .. }))
    );

    let bad_template = compile(concat!(
        r#"<html><head><template name="row"><div acacia-item-key="$key"></div></template></head><body>"#,
        r#"<select><optgroup acacia-items="choices" acacia-item-template="row"></optgroup></select></body></html>"#,
    ))
    .unwrap_err();
    assert!(
        kinds(&bad_template)
            .iter()
            .any(|kind| matches!(kind, UICompileErrorKind::InvalidSelectOptions { .. }))
    );
}
