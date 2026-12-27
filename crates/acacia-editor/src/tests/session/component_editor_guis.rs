use super::{ComponentEditorSection, DrawnField};

#[test]
fn section_ids_are_recognized_and_window_ids_are_not() {
    let editor = ComponentEditorSection {
        node_id: "a".to_string(),
        node_ids: vec!["a".to_string()],
        component_type: "script://GameAssembly/Game.Turret".to_string(),
        field: None,
    };
    let drawer = ComponentEditorSection {
        field: Some(DrawnField {
            path: "Range".to_string(),
            label: "Range".to_string(),
            attribute: "Slider".to_string(),
            arguments: serde_json::Value::Null,
        }),
        ..editor.clone()
    };
    assert!(ComponentEditorSection::is_section_id(&editor.id()));
    assert!(ComponentEditorSection::is_section_id(&drawer.id()));
    assert!(!ComponentEditorSection::is_section_id("fixture.palette"));
    assert!(!ComponentEditorSection::is_section_id(""));
}
