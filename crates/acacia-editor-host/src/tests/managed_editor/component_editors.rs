use super::*;
use acacia_binary::{Table, Value};
use acacia_core::Aabb3D;
use glam::Vec3;

#[test]
fn hook_requests_carry_the_component_values_as_json() {
    let values = Table::from([
        (
            "Offset".to_owned(),
            Value::Array(vec![Value::Float(1.5), Value::Float(-2.0)]),
        ),
        ("Label".to_owned(), Value::String("turret".into())),
    ]);
    let target = ComponentEditorTarget {
        component_type: "script://GameAssembly/Game.Turret",
        values: &values,
    };
    let request: serde_json::Value =
        serde_json::from_str(&request_json(ComponentEditorHook::Validate { changed: "Offset" }, &target).unwrap())
            .unwrap();
    assert_eq!(
        request,
        serde_json::json!({
            "hook": "validate",
            "componentType": "script://GameAssembly/Game.Turret",
            "changed": "Offset",
            "values": { "Offset": [1.5, -2.0], "Label": "turret" },
        })
    );
    let added: serde_json::Value =
        serde_json::from_str(&request_json(ComponentEditorHook::Added, &target).unwrap()).unwrap();
    assert_eq!(added["hook"], "added");
    assert!(added["changed"].is_null());
}

#[test]
fn replies_become_edits_and_an_optional_refusal() {
    assert_eq!(
        parse_reply(r#"{"edits":[{"path":"Damping","value":"100"}],"refusal":{"message":"Capped.","fixed":true}}"#)
            .unwrap(),
        ComponentEditorOutcome {
            edits: vec![ComponentFieldEdit {
                path: "Damping".into(),
                value: "100".into(),
            }],
            refusal: Some(ComponentEditorRefusal {
                message: "Capped.".into(),
                fixed: true,
            }),
            frame_bounds: None,
        }
    );
    assert_eq!(
        parse_reply(r#"{"edits":[],"refusal":null}"#).unwrap(),
        ComponentEditorOutcome::default()
    );
    let err = parse_reply(r#"{"edits":[{"path":"Damping"}],"refusal":null}"#).unwrap_err();
    assert!(
        matches!(
            &err,
            acacia_editor::session::ComponentEditorHookError::InvalidReplyField(detail)
                if detail == "'value' is not a string"
        ),
        "unexpected error: {err:?}"
    );
    assert_eq!(
        err.to_string(),
        "The component editor reply is invalid: 'value' is not a string."
    );
    assert!(matches!(
        parse_reply("{}"),
        Err(acacia_editor::session::ComponentEditorHookError::InvalidReplyField(_))
    ));
}

#[test]
fn frame_bounds_replies_carry_a_box_or_none() {
    let target = ComponentEditorTarget {
        component_type: "script://GameAssembly/Game.Turret",
        values: &Table::new(),
    };
    let request: serde_json::Value =
        serde_json::from_str(&request_json(ComponentEditorHook::FrameBounds, &target).unwrap()).unwrap();
    assert_eq!(request["hook"], "frameBounds");
    assert!(request["changed"].is_null());

    let reply = |bounds: &str| parse_reply(&format!(r#"{{"edits":[],"refusal":null,"frameBounds":{bounds}}}"#));
    assert_eq!(
        reply(r#"{"min":[0.5,2.5,-5],"max":[1.5,2.5,-1]}"#).unwrap(),
        ComponentEditorOutcome {
            frame_bounds: Some(Aabb3D::new(Vec3::new(0.5, 2.5, -5.0), Vec3::new(1.5, 2.5, -1.0),)),
            ..ComponentEditorOutcome::default()
        }
    );
    assert_eq!(reply("null").unwrap(), ComponentEditorOutcome::default());
    let exceeds = reply(r#"{"min":[0,1,0],"max":[1,-1,1]}"#).unwrap_err();
    assert!(
        matches!(
            &exceeds,
            acacia_editor::session::ComponentEditorHookError::InvalidReplyField(detail)
                if detail == "'min' exceeds 'max'"
        ),
        "unexpected error: {exceeds:?}"
    );
    assert_eq!(
        exceeds.to_string(),
        "The component editor reply is invalid: 'min' exceeds 'max'."
    );
    let wrong_len = reply(r#"{"min":[0,0],"max":[1,1,1]}"#).unwrap_err();
    assert!(
        matches!(
            &wrong_len,
            acacia_editor::session::ComponentEditorHookError::InvalidReplyField(detail)
                if detail == "'min' is not three numbers"
        ),
        "unexpected error: {wrong_len:?}"
    );
    assert_eq!(
        wrong_len.to_string(),
        "The component editor reply is invalid: 'min' is not three numbers."
    );
}

#[test]
fn section_layouts_become_the_guis_of_the_sections_in_order() {
    let section = |node: &str| ComponentEditorSection {
        node_id: node.into(),
        node_ids: vec![node.into()],
        component_type: "script://GameAssembly/Game.Turret".into(),
        field: None,
    };
    let layout = |id: String, document: Option<&str>, default_fields: Option<&str>| SectionLayout {
        id,
        document: document.map(str::to_owned),
        default_fields: default_fields.map(str::to_owned),
        instance: 7,
    };
    let sections = [section("a"), section("b"), section("c")];
    assert_eq!(
        section_guis(
            &sections,
            vec![
                layout(sections[0].id(), Some("Editor/Turret.html"), Some("after")),
                layout(sections[1].id(), Some("Editor/Turret.html"), Some("before")),
                layout(sections[2].id(), Some("Editor/Turret.html"), None),
            ],
        ),
        Ok(vec![
            ComponentEditorGui {
                section: section("a"),
                document: Some("Editor/Turret.html".into()),
                default_fields: Some(DefaultFields::AfterDocument),
                instance: 7,
            },
            ComponentEditorGui {
                section: section("b"),
                document: Some("Editor/Turret.html".into()),
                default_fields: Some(DefaultFields::BeforeDocument),
                instance: 7,
            },
            ComponentEditorGui {
                section: section("c"),
                document: Some("Editor/Turret.html".into()),
                default_fields: None,
                instance: 7,
            },
        ])
    );
    let parsed: Vec<SectionLayout> =
        serde_json::from_str(r#"[{"id":"x","document":null,"defaultFields":"before","instance":3}]"#).unwrap();
    assert_eq!(parsed[0].default_fields.as_deref(), Some("before"));
    assert!(section_guis(&sections[..1], Vec::new()).is_err());
    assert!(section_guis(&sections[..1], vec![layout("other".into(), None, None)]).is_err());
    assert!(section_guis(&sections[..1], vec![layout(sections[0].id(), None, Some("beside"))]).is_err());
}

#[test]
fn section_requests_carry_the_field_a_drawer_draws() {
    let editor = ComponentEditorSection {
        node_id: "a".into(),
        node_ids: vec!["a".into(), "b".into()],
        component_type: "script://GameAssembly/Game.Turret".into(),
        field: None,
    };
    let drawn = ComponentEditorSection {
        field: Some(acacia_editor::session::DrawnField {
            path: "Range".into(),
            label: "Firing Range".into(),
            attribute: "script://GameAssembly/Game.RangeSliderAttribute".into(),
            arguments: serde_json::json!({ "min": 0.0, "max": 90.0 }),
        }),
        ..editor.clone()
    };
    let request: serde_json::Value = serde_json::from_str(&section_request_json(&[editor, drawn]).unwrap()).unwrap();
    assert_eq!(
        request,
        serde_json::json!([
            {
                "id": "component-editor:a|script://GameAssembly/Game.Turret",
                "node": "a",
                "nodes": ["a", "b"],
                "componentType": "script://GameAssembly/Game.Turret",
            },
            {
                "id": "field-drawer:a|script://GameAssembly/Game.Turret|Range",
                "node": "a",
                "nodes": ["a", "b"],
                "componentType": "script://GameAssembly/Game.Turret",
                "field": {
                    "path": "Range",
                    "label": "Firing Range",
                    "attribute": "script://GameAssembly/Game.RangeSliderAttribute",
                    "arguments": { "min": 0.0, "max": 90.0 },
                },
            },
        ])
    );
}
