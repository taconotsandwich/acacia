use super::*;
use acacia_binary::{Table, Value};
use acacia_core::{Aabb3D, Vector3};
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
                value: ComponentFieldEditValue::Text("100".into()),
            }],
            refusal: Some(ComponentEditorRefusal {
                message: "Capped.".into(),
                fixed: true,
            }),
            frame_bounds: None,
        }
    );
    assert_eq!(
        parse_reply(concat!(
            r#"{"edits":[{"path":"Scores","value":[1,2,3]},"#,
            r#"{"path":"Settings","value":{"enabled":true}}],"refusal":null}"#,
        ))
        .unwrap(),
        ComponentEditorOutcome {
            edits: vec![
                ComponentFieldEdit {
                    path: "Scores".into(),
                    value: ComponentFieldEditValue::Json(serde_json::json!([1, 2, 3])),
                },
                ComponentFieldEdit {
                    path: "Settings".into(),
                    value: ComponentFieldEditValue::Json(serde_json::json!({"enabled": true})),
                },
            ],
            refusal: None,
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
                if detail == "'value' is not a string, array or object"
        ),
        "unexpected error: {err:?}"
    );
    assert_eq!(
        err.to_string(),
        "The component editor reply is invalid: 'value' is not a string, array or object."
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
            frame_bounds: Some(Aabb3D::new(Vector3::new(0.5, 2.5, -5.0), Vector3::new(1.5, 2.5, -1.0),)),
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

#[test]
fn rust_inspector_target_sets_numeric_lists_of_one_to_five_elements_and_vectors_through_editor_parse() {
    crate::initialize_editor_registry();
    use acacia_api_desc::{FieldDescriptor, FieldType};
    use acacia_core::Color;
    use acacia_editor::{
        session::{ComponentEditorHook, ComponentEditorHooks, ComponentEditorTarget, EditorSession},
        state::{EditorState, Node, NodeDimension, ScriptBehaviorEntry},
    };
    use glam::{Quat, Vec2, Vec4};

    #[derive(Default)]
    struct NumericListsEditor;

    impl acacia_editor_rs::ComponentEditor for NumericListsEditor {
        fn on_added(
            &self,
            target: &mut acacia_editor_rs::InspectorTarget,
        ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
            target.set("List1", vec![1.5_f32])?;
            target.set("List2", vec![1.5_f32, 2.5])?;
            target.set("List3", vec![1.5_f32, 2.5, 3.5])?;
            target.set("List4", vec![1.5_f32, 2.5, 3.5, 4.5])?;
            target.set("List5", vec![1.5_f32, 2.5, 3.5, 4.5, 5.5])?;
            target.set("Offset", Vec2::new(1.5, -2.5))?;
            target.set("Position", Vec3::new(1.0, -2.5, 3.25))?;
            target.set("Weights", Vec4::new(0.25, 0.5, 0.75, 1.0))?;
            target.set("Rotation", Quat::from_xyzw(0.0, 0.0, 0.0, 1.0))?;
            target.set("Tint", Color::new(0.25, 0.5, 0.75, 0.5))?;
            Ok(())
        }
    }

    #[derive(Debug)]
    struct LocalRustHook;

    impl ComponentEditorHooks for LocalRustHook {
        fn run(
            &mut self,
            hook: ComponentEditorHook<'_>,
            target: &ComponentEditorTarget<'_>,
        ) -> Result<ComponentEditorOutcome, acacia_editor::session::ComponentEditorHookError> {
            let instance = acacia_editor_rs::__private::create_component_editor::<NumericListsEditor>();
            let request = request_value(hook, target)?;
            let reply = instance
                .run(&request)
                .map_err(|error| acacia_editor::session::ComponentEditorHookError::RustInvoke(Box::new(error)))?;
            parse_reply(&reply.to_string())
        }
    }

    let mut behavior =
        ScriptBehaviorEntry::managed("Game.NumericLists", "NumericLists", 1, 0, NodeDimension::General).unwrap();
    let float_list = || FieldType::Array {
        element: Box::new(FieldType::F32),
    };
    let field = |name: &str, ty: FieldType, default: serde_json::Value| {
        let mut descriptor = FieldDescriptor::new(name, ty);
        descriptor.default_value = Some(acacia_api_desc::DescriptorValue(default));
        descriptor
    };
    behavior.descriptor.fields = vec![
        field("List1", float_list(), serde_json::json!([])),
        field("List2", float_list(), serde_json::json!([])),
        field("List3", float_list(), serde_json::json!([])),
        field("List4", float_list(), serde_json::json!([])),
        field("List5", float_list(), serde_json::json!([])),
        field("Offset", FieldType::Vec2, serde_json::json!([0.0, 0.0])),
        field("Position", FieldType::Vec3, serde_json::json!([0.0, 0.0, 0.0])),
        field("Weights", FieldType::Vec4, serde_json::json!([0.0, 0.0, 0.0, 0.0])),
        field("Rotation", FieldType::Quat, serde_json::json!([0.0, 0.0, 0.0, 1.0])),
        field("Tint", FieldType::Color, serde_json::json!([0.0, 0.0, 0.0, 1.0])),
    ];
    let key = behavior.descriptor.key.as_str().to_owned();

    let make_session = |with_hooks: bool| {
        let mut state = EditorState::default();
        state.set_script_behavior_manifest(vec![behavior.clone()], None);
        state.set_nodes(vec![Node::new("a", "A")]);
        state.select_node("a");
        let mut session = EditorSession::from_state(state);
        if with_hooks {
            session.replace_component_editors([(key.clone(), false)], Some(Box::new(LocalRustHook)));
        }
        session
    };

    let mut session = make_session(true);
    assert!(session.attach_script_to_node("a", "Game.NumericLists").is_success());
    let errors: Vec<_> = session
        .snapshot()
        .console_entries
        .iter()
        .filter(|entry| entry.level == acacia_editor::state::ConsoleLevel::Error)
        .map(|entry| entry.message.clone())
        .collect();
    assert!(errors.is_empty(), "hook edits must apply without errors: {errors:?}");

    let stored = session.snapshot().nodes[0].scripts["Game.NumericLists"]
        .as_table()
        .unwrap()
        .clone();
    let f32s = |values: &[f32]| Value::Array(values.iter().copied().map(acacia_binary::f32_to_value).collect());
    assert_eq!(stored.get("List1"), Some(&f32s(&[1.5])));
    assert_eq!(stored.get("List2"), Some(&f32s(&[1.5, 2.5])));
    assert_eq!(stored.get("List3"), Some(&f32s(&[1.5, 2.5, 3.5])));
    assert_eq!(stored.get("List4"), Some(&f32s(&[1.5, 2.5, 3.5, 4.5])));
    assert_eq!(stored.get("List5"), Some(&f32s(&[1.5, 2.5, 3.5, 4.5, 5.5])));

    let mut text_session = make_session(false);
    assert!(
        text_session
            .attach_script_to_node("a", "Game.NumericLists")
            .is_success()
    );
    for (field, text) in [
        ("Offset", "1.5,-2.5"),
        ("Position", "1.0,-2.5,3.25"),
        ("Weights", "0.25,0.5,0.75,1.0"),
        ("Rotation", "0.0,0.0,0.0,1.0"),
        ("Tint", "0.25,0.5,0.75,0.5"),
    ] {
        assert!(
            text_session
                .set_node_script_field("a", "Game.NumericLists", field, text)
                .is_success()
        );
        let expected = text_session.snapshot().nodes[0].scripts["Game.NumericLists"]
            .as_table()
            .unwrap()
            .get(field)
            .cloned();
        assert_eq!(
            stored.get(field).cloned(),
            expected,
            "structured JSON edit for {field} must store the exact same value as text edit"
        );
    }
}
