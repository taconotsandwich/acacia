use super::*;
use acacia_api_desc::{DescriptorRef, FieldAttribute};

fn attr(name: &str, arguments: serde_json::Value) -> FieldAttribute {
    FieldAttribute {
        name: name.to_string(),
        arguments,
    }
}

#[test]
fn property_schema_includes_field_hints_kinds_writability_and_order() {
    let implementer_name = "Game.EnemyTarget";
    let implementer_id = xxhash_rust::xxh64::xxh64(implementer_name.as_bytes(), 0);
    let mut descriptor = acacia_api_desc::component_descriptor!(
        DescriptorKey::new("acacia.test.Hints").unwrap(),
        "Hints",
        "Hints",
        ComponentCategory::Custom("test".into()),
        ComponentClassification::authoring(),
        ComponentDimension::Any,
    );

    let mut speed = acacia_api_desc::field_descriptor!("speed", "speed", FieldType::F32);
    speed.attributes = vec![
        attr("InspectorOrder", serde_json::json!({ "order": 10 })),
        attr("InspectorName", serde_json::json!({ "displayName": "Move Speed" })),
        attr("Group", serde_json::json!({ "label": "Movement" })),
        attr("Tooltip", serde_json::json!({ "text": "Meters per second." })),
        attr("Range", serde_json::json!({ "min": 0.0, "max": 12.5 })),
    ];

    let mut drag = acacia_api_desc::field_descriptor!("drag", "Drag", FieldType::F32);
    drag.attributes = vec![
        attr("InspectorOrder", serde_json::json!({ "order": 20 })),
        attr("EndGroup", serde_json::Value::Null),
    ];

    let mut title = acacia_api_desc::field_descriptor!("title", "Title", FieldType::String);
    title.attributes = vec![attr("InspectorOrder", serde_json::json!({ "order": -5 }))];

    let mut target = acacia_api_desc::field_descriptor!(
        "target",
        "Target",
        FieldType::Reference {
            contract: ReferenceContract {
                declared_type: "Game.ITarget".to_string(),
                implementers: vec![ReferenceImplementer {
                    full_name: implementer_name.to_string(),
                    type_id: implementer_id,
                }],
            },
        },
    );
    target.attributes = vec![attr("InspectorOrder", serde_json::json!({ "order": 30 }))];

    let mut settings = acacia_api_desc::field_descriptor!(
        "settings",
        "Settings",
        FieldType::Table {
            fields: vec![acacia_api_desc::field_descriptor!(
                "enabled",
                "Enabled",
                FieldType::Bool
            )],
        },
    );
    settings.attributes = vec![attr("InspectorOrder", serde_json::json!({ "order": 40 }))];

    let mut tags = acacia_api_desc::field_descriptor!(
        "tags",
        "Tags",
        FieldType::Array {
            element: Box::new(FieldType::String),
        },
    );
    tags.attributes = vec![attr("InspectorOrder", serde_json::json!({ "order": 50 }))];

    let mut payload = acacia_api_desc::field_descriptor!("payload", "Payload", FieldType::Bytes);
    payload.attributes = vec![attr("InspectorOrder", serde_json::json!({ "order": 60 }))];

    let mut opaque = acacia_api_desc::field_descriptor!(
        "opaque",
        "Opaque",
        FieldType::Custom {
            descriptor: DescriptorRef::new(DescriptorKey::new("acacia.test.Opaque").unwrap()),
        },
    );
    opaque.attributes = vec![attr("InspectorOrder", serde_json::json!({ "order": 70 }))];

    descriptor.fields = vec![speed, drag, title, target, settings, tags, payload, opaque];
    let mut manifest = DescriptorManifest::new();
    manifest.components.push(descriptor);

    let node_id = uuid::Uuid::new_v4().to_string();
    let mut node = Node::new(node_id.clone(), "Hints Owner");
    node.components.insert(
        "Hints".to_string(),
        acacia_binary::Value::Table(acacia_binary::Table::new()),
    );
    let mut state = EditorState::default();
    state.set_component_manifest(manifest);
    state.set_nodes(vec![node]);
    let mut host = EditorFixture::with_session(EditorSession::from_state(state));

    let schemas = host
        .dispatch(
            EditorHostRequest::new("Acacia.Editor.Session.Inspector.GetComponentSchemas")
                .with_argument("node", node_id.clone().into()),
        )
        .value
        .expect("schemas response");
    let EditorHostValue::List(schemas) = schemas else {
        panic!("expected schema list");
    };
    let schema_props = list_field(&schemas[0], "properties");
    let paths: Vec<&str> = schema_props.iter().map(|prop| string_field(prop, "path")).collect();
    assert_eq!(
        paths,
        vec![
            "title", "speed", "drag", "target", "settings", "tags", "payload", "opaque"
        ]
    );

    let title_prop = &schema_props[0];
    assert!(matches!(object_field_value(title_prop, "group"), EditorHostValue::Null));
    assert!(matches!(
        object_field_value(title_prop, "tooltip"),
        EditorHostValue::Null
    ));
    assert!(matches!(object_field_value(title_prop, "min"), EditorHostValue::Null));
    assert!(matches!(object_field_value(title_prop, "max"), EditorHostValue::Null));

    let speed_prop = &schema_props[1];
    assert_eq!(string_field(speed_prop, "displayName"), "Move Speed");
    assert_eq!(string_field(speed_prop, "group"), "Movement");
    assert_eq!(string_field(speed_prop, "tooltip"), "Meters per second.");
    assert_eq!(object_field_value(speed_prop, "min"), &EditorHostValue::F64(0.0));
    assert_eq!(object_field_value(speed_prop, "max"), &EditorHostValue::F64(12.5));

    let drag_prop = &schema_props[2];
    assert_eq!(string_field(drag_prop, "group"), "Movement");

    let target_prop = &schema_props[3];
    assert!(matches!(
        object_field_value(target_prop, "group"),
        EditorHostValue::Null
    ));
    assert_eq!(string_field(target_prop, "kind"), "Reference");
    assert!(!bool_field(target_prop, "isReadOnly"));
    assert!(bool_field(target_prop, "isNullable"));
    let ref_options = list_field(target_prop, "options");
    assert_eq!(string_field(&ref_options[0], "displayName"), "Not set");

    let settings_prop = &schema_props[4];
    assert_eq!(string_field(settings_prop, "kind"), "Table");
    assert!(!bool_field(settings_prop, "isReadOnly"));

    let tags_prop = &schema_props[5];
    assert_eq!(string_field(tags_prop, "kind"), "Array");
    assert!(!bool_field(tags_prop, "isReadOnly"));

    let payload_prop = &schema_props[6];
    assert_eq!(string_field(payload_prop, "kind"), "Bytes");
    assert!(bool_field(payload_prop, "isReadOnly"));

    let opaque_prop = &schema_props[7];
    assert_eq!(string_field(opaque_prop, "kind"), "Custom");
    assert!(bool_field(opaque_prop, "isReadOnly"));

    let inspected = host
        .dispatch(
            EditorHostRequest::new("Acacia.Editor.Session.Inspector.Inspect").with_argument("node", node_id.into()),
        )
        .value
        .expect("inspect response");
    let components = list_field(&inspected, "components");
    let inspected_props = list_field(&components[0], "properties");
    let inspected_paths: Vec<&str> = inspected_props
        .iter()
        .map(|entry| string_field(object_field_value(entry, "schema"), "path"))
        .collect();
    assert_eq!(inspected_paths, paths);
    let inspected_speed = object_field_value(&inspected_props[1], "schema");
    assert_eq!(string_field(inspected_speed, "displayName"), "Move Speed");
    assert_eq!(string_field(inspected_speed, "group"), "Movement");
    assert_eq!(string_field(inspected_speed, "tooltip"), "Meters per second.");
    assert_eq!(object_field_value(inspected_speed, "min"), &EditorHostValue::F64(0.0));
    assert_eq!(object_field_value(inspected_speed, "max"), &EditorHostValue::F64(12.5));
}

#[test]
fn script_property_schema_includes_field_hints_and_order() {
    let mut descriptor = acacia_api_desc::component_descriptor!(
        DescriptorKey::new("script://GameAssembly/Game.Mover").unwrap(),
        "Mover",
        "Mover",
        ComponentCategory::Scripting,
        ComponentClassification::authoring(),
        ComponentDimension::Any,
    );
    let mut accel = acacia_api_desc::field_descriptor!("accel", "accel", FieldType::F32);
    accel.attributes = vec![
        attr("InspectorOrder", serde_json::json!({ "order": 1 })),
        attr("InspectorName", serde_json::json!({ "displayName": "Acceleration" })),
        attr("Group", serde_json::json!({ "label": "Motion" })),
        attr("Tooltip", serde_json::json!({ "text": "Units per second squared." })),
        attr("Range", serde_json::json!({ "min": 1.0, "max": 50.0 })),
    ];
    let mut label = acacia_api_desc::field_descriptor!("label", "Label", FieldType::String);
    label.attributes = vec![attr("InspectorOrder", serde_json::json!({ "order": 2 }))];
    descriptor.fields = vec![label, accel];

    let node_id = uuid::Uuid::new_v4().to_string();
    let mut node = Node::new(node_id.clone(), "Script Owner");
    node.scripts.insert(
        "Game.Mover".to_string(),
        acacia_binary::Value::Table(acacia_binary::Table::new()),
    );
    let mut state = EditorState::default();
    state.set_script_behavior_manifest(
        vec![crate::state::ScriptBehaviorEntry {
            full_name: "Game.Mover".to_string(),
            simple_name: "Mover".to_string(),
            type_id: xxhash_rust::xxh64::xxh64(b"Game.Mover", 0),
            callback_mask: 0,
            descriptor,
            former_names: Vec::new(),
        }],
        None,
    );
    state.set_nodes(vec![node]);
    let mut host = EditorFixture::with_session(EditorSession::from_state(state));

    let inspected = host
        .dispatch(
            EditorHostRequest::new("Acacia.Editor.Session.Inspector.Inspect").with_argument("node", node_id.into()),
        )
        .value
        .expect("inspect response");
    let scripts = list_field(&inspected, "scripts");
    let props = list_field(&scripts[0], "properties");
    let paths: Vec<&str> = props
        .iter()
        .map(|entry| string_field(object_field_value(entry, "schema"), "path"))
        .collect();
    assert_eq!(paths, vec!["accel", "label"]);
    let accel_schema = object_field_value(&props[0], "schema");
    assert_eq!(string_field(accel_schema, "displayName"), "Acceleration");
    assert_eq!(string_field(accel_schema, "group"), "Motion");
    assert_eq!(string_field(accel_schema, "tooltip"), "Units per second squared.");
    assert_eq!(object_field_value(accel_schema, "min"), &EditorHostValue::F64(1.0));
    assert_eq!(object_field_value(accel_schema, "max"), &EditorHostValue::F64(50.0));
}

#[test]
fn u64_property_value_round_trips_full_range_as_uint() {
    let mut descriptor = acacia_api_desc::component_descriptor!(
        DescriptorKey::new("acacia.test.BigUint").unwrap(),
        "BigUint",
        "BigUint",
        ComponentCategory::Custom("test".into()),
        ComponentClassification::authoring(),
        ComponentDimension::Any,
    );
    descriptor
        .fields
        .push(acacia_api_desc::field_descriptor!("mask", "Mask", FieldType::U64));
    let mut manifest = DescriptorManifest::new();
    manifest.components.push(descriptor);

    let node_id = uuid::Uuid::new_v4().to_string();
    let mut node = Node::new(node_id.clone(), "BigUint Owner");
    node.components.insert(
        "BigUint".to_string(),
        acacia_binary::Value::Table(acacia_binary::Table::from_iter([(
            "mask".to_string(),
            acacia_binary::u64_to_value(u64::MAX),
        )])),
    );
    let mut state = EditorState::default();
    state.set_component_manifest(manifest);
    state.set_nodes(vec![node]);
    let mut host = EditorFixture::with_session(EditorSession::from_state(state));
    let component = object([
        ("stableId", "acacia.test.BigUint".to_string().into()),
        ("displayName", "BigUint".into()),
    ]);

    let initial = host
        .dispatch(
            EditorHostRequest::new("Acacia.Editor.Session.Inspector.GetValue")
                .with_argument("node", node_id.clone().into())
                .with_argument("componentType", component.clone())
                .with_argument("path", "mask".into()),
        )
        .value
        .expect("initial value");
    assert_eq!(string_field(&initial, "kind"), "UInt");
    assert_eq!(u64_field(&initial, "uintValue"), u64::MAX);

    let above_i64 = (i64::MAX as u64) + 17;
    let written = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Session.Inspector.SetValue")
            .with_argument("node", node_id.clone().into())
            .with_argument("componentType", component.clone())
            .with_argument("path", "mask".into())
            .with_argument(
                "value",
                object([("kind", "UInt".into()), ("uintValue", EditorHostValue::U64(above_i64))]),
            ),
    );
    assert!(written.is_success(), "SetValue UInt failed: {:?}", written.error);

    let reread = host
        .dispatch(
            EditorHostRequest::new("Acacia.Editor.Session.Inspector.GetValue")
                .with_argument("node", node_id.clone().into())
                .with_argument("componentType", component.clone())
                .with_argument("path", "mask".into()),
        )
        .value
        .expect("reread value");
    assert_eq!(string_field(&reread, "kind"), "UInt");
    assert_eq!(u64_field(&reread, "uintValue"), above_i64);

    let via_string = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Session.Inspector.SetValue")
            .with_argument("node", node_id.clone().into())
            .with_argument("componentType", component.clone())
            .with_argument("path", "mask".into())
            .with_argument("value", u64::MAX.to_string().into()),
    );
    assert!(via_string.is_success(), "{:?}", via_string.error);

    let via_int = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Session.Inspector.SetValue")
            .with_argument("node", node_id.into())
            .with_argument("componentType", component)
            .with_argument("path", "mask".into())
            .with_argument(
                "value",
                object([
                    ("kind", "Value".into()),
                    ("value", object([("int", EditorHostValue::I64(42))])),
                ]),
            ),
    );
    assert!(via_int.is_success(), "{:?}", via_int.error);
}

#[derive(Debug)]
struct StructuredEditHooks;

impl crate::session::ComponentEditorHooks for StructuredEditHooks {
    fn run(
        &mut self,
        hook: crate::session::ComponentEditorHook<'_>,
        _target: &crate::session::ComponentEditorTarget<'_>,
    ) -> Result<crate::session::ComponentEditorOutcome, crate::session::ComponentEditorHookError> {
        use crate::session::{ComponentEditorHook, ComponentFieldEdit, ComponentFieldEditValue};
        let mut outcome = crate::session::ComponentEditorOutcome::default();
        if matches!(hook, ComponentEditorHook::Changed { .. }) {
            outcome.edits.push(ComponentFieldEdit {
                path: "scores".to_string(),
                value: ComponentFieldEditValue::Json(serde_json::json!([3, 4, 5])),
            });
            outcome.edits.push(ComponentFieldEdit {
                path: "settings".to_string(),
                value: ComponentFieldEditValue::Json(serde_json::json!({"enabled": true})),
            });
        }
        Ok(outcome)
    }
}

#[test]
fn component_editor_applies_structured_json_edits_through_field_type_validation() {
    let mut descriptor = acacia_api_desc::component_descriptor!(
        DescriptorKey::new("script://GameAssembly/Game.Structured").unwrap(),
        "Structured",
        "Structured",
        ComponentCategory::Scripting,
        ComponentClassification::authoring(),
        ComponentDimension::Any,
    );
    descriptor.fields = vec![
        acacia_api_desc::field_descriptor!("trigger", "Trigger", FieldType::I32),
        acacia_api_desc::field_descriptor!(
            "scores",
            "Scores",
            FieldType::Array {
                element: Box::new(FieldType::I32),
            },
        ),
        acacia_api_desc::field_descriptor!(
            "settings",
            "Settings",
            FieldType::Table {
                fields: vec![acacia_api_desc::field_descriptor!(
                    "enabled",
                    "Enabled",
                    FieldType::Bool
                )],
            },
        ),
    ];
    let node_id = uuid::Uuid::new_v4().to_string();
    let mut node = Node::new(node_id.clone(), "Structured Owner");
    node.scripts.insert(
        "Game.Structured".to_string(),
        acacia_binary::Value::Table(acacia_binary::Table::from_iter([
            ("trigger".to_string(), acacia_binary::Value::Integer(0)),
            ("scores".to_string(), acacia_binary::Value::Array(vec![])),
            (
                "settings".to_string(),
                acacia_binary::Value::Table(acacia_binary::Table::from_iter([(
                    "enabled".to_string(),
                    acacia_binary::Value::Boolean(false),
                )])),
            ),
        ])),
    );
    let mut state = EditorState::default();
    state.set_script_behavior_manifest(
        vec![crate::state::ScriptBehaviorEntry {
            full_name: "Game.Structured".to_string(),
            simple_name: "Structured".to_string(),
            type_id: xxhash_rust::xxh64::xxh64(b"Game.Structured", 0),
            callback_mask: 0,
            descriptor,
            former_names: Vec::new(),
        }],
        None,
    );
    state.set_nodes(vec![node]);
    let mut session = EditorSession::from_state(state);
    session.replace_component_editors(
        [("script://GameAssembly/Game.Structured".to_string(), false)],
        Some(Box::new(StructuredEditHooks)),
    );
    let mut host = EditorFixture::with_session(session);
    let response = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Session.Inspector.SetValue")
            .with_argument("node", node_id.clone().into())
            .with_argument("componentType", "script://GameAssembly/Game.Structured".into())
            .with_argument("path", "trigger".into())
            .with_argument(
                "value",
                object([
                    ("kind", "Value".into()),
                    ("value", object([("int", EditorHostValue::I64(1))])),
                ]),
            ),
    );
    assert!(response.is_success(), "{response:?}");
    let snapshot = host.session.snapshot();
    let table = snapshot.nodes[0].scripts["Game.Structured"].as_table().unwrap();
    assert_eq!(
        table["scores"].as_array().unwrap(),
        &[
            acacia_binary::Value::Integer(3),
            acacia_binary::Value::Integer(4),
            acacia_binary::Value::Integer(5),
        ]
    );
    assert_eq!(table["settings"]["enabled"].as_bool(), Some(true));
}

#[test]
fn batch_get_values_and_set_values_enforce_revision_and_undo_atomically() {
    let mut descriptor = acacia_api_desc::component_descriptor!(
        DescriptorKey::new("acacia.test.Lamp").unwrap(),
        "Lamp",
        "Lamp",
        ComponentCategory::Rendering,
        ComponentClassification::authoring(),
        ComponentDimension::Any,
    );
    descriptor.fields = vec![
        acacia_api_desc::field_descriptor!("intensity", "Intensity", FieldType::F32),
        acacia_api_desc::field_descriptor!("range", "Range", FieldType::F32),
    ];
    let mut manifest = DescriptorManifest::new();
    manifest.components.push(descriptor);

    let lamp_a = uuid::Uuid::new_v4().to_string();
    let lamp_b = uuid::Uuid::new_v4().to_string();
    let make_lamp = |id: &str, intensity: f64, range: f64| {
        let mut node = Node::new(id.to_string(), "Lamp");
        node.components.insert(
            "Lamp".to_string(),
            acacia_binary::Value::Table(acacia_binary::Table::from_iter([
                ("intensity".to_string(), acacia_binary::Value::Float(intensity)),
                ("range".to_string(), acacia_binary::Value::Float(range)),
            ])),
        );
        node
    };
    let mut state = EditorState::default();
    state.set_component_manifest(manifest);
    state.set_nodes(vec![make_lamp(&lamp_a, 1.0, 5.0), make_lamp(&lamp_b, 3.0, 5.0)]);
    let mut host = EditorFixture::with_session(EditorSession::from_state(state));
    let component = object([
        ("stableId", "acacia.test.Lamp".to_string().into()),
        ("displayName", "Lamp".into()),
    ]);
    let float_val = |v: f64| {
        object([
            ("kind", "Value".into()),
            ("value", object([("float", EditorHostValue::F64(v))])),
        ])
    };
    let queries = EditorHostValue::List(vec![
        object([("componentType", component.clone()), ("path", "intensity".into())]),
        object([("componentType", component.clone()), ("path", "range".into())]),
    ]);

    let inspected = host
        .dispatch(
            EditorHostRequest::new("Acacia.Editor.Session.Inspector.Inspect").with_argument(
                "nodes",
                EditorHostValue::List(vec![lamp_a.clone().into(), lamp_b.clone().into()]),
            ),
        )
        .value
        .expect("inspect context");
    let initial_revision = u64_field(&inspected, "revision");

    let batch = host
        .dispatch(
            EditorHostRequest::new("Acacia.Editor.Session.Inspector.GetValues")
                .with_argument(
                    "nodes",
                    EditorHostValue::List(vec![lamp_a.clone().into(), lamp_b.clone().into()]),
                )
                .with_argument("queries", queries.clone()),
        )
        .value
        .expect("batch read");
    assert_eq!(u64_field(&batch, "revision"), initial_revision);
    let values = list_field(&batch, "values");
    assert_eq!(values.len(), 2);
    assert!(bool_field(&values[0], "hasMultipleValues"));
    assert!(!bool_field(&values[1], "hasMultipleValues"));

    let write_batch = EditorHostValue::List(vec![
        object([
            ("componentType", component.clone()),
            ("path", "intensity".into()),
            ("value", float_val(8.0)),
        ]),
        object([
            ("componentType", component.clone()),
            ("path", "range".into()),
            ("value", float_val(12.0)),
        ]),
    ]);
    let updated = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Session.Inspector.SetValues")
            .with_argument(
                "nodes",
                EditorHostValue::List(vec![lamp_a.clone().into(), lamp_b.clone().into()]),
            )
            .with_argument("writes", write_batch.clone())
            .with_argument("expectedRevision", EditorHostValue::U64(initial_revision))
            .with_argument("undoLabel", "Normalize Lamps".into()),
    );
    assert!(updated.is_success(), "{updated:?}");

    let after = host
        .dispatch(
            EditorHostRequest::new("Acacia.Editor.Session.Inspector.GetValues")
                .with_argument(
                    "nodes",
                    EditorHostValue::List(vec![lamp_a.clone().into(), lamp_b.clone().into()]),
                )
                .with_argument("queries", queries.clone()),
        )
        .value
        .expect("batch after write");
    let after_revision = u64_field(&after, "revision");
    assert_ne!(after_revision, initial_revision);
    let after_values = list_field(&after, "values");
    assert!(!bool_field(&after_values[0], "hasMultipleValues"));
    assert!(!bool_field(&after_values[1], "hasMultipleValues"));

    let stale = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Session.Inspector.SetValues")
            .with_argument(
                "nodes",
                EditorHostValue::List(vec![lamp_a.clone().into(), lamp_b.clone().into()]),
            )
            .with_argument(
                "writes",
                EditorHostValue::List(vec![object([
                    ("componentType", component),
                    ("path", "range".into()),
                    ("value", float_val(99.0)),
                ])]),
            )
            .with_argument("expectedRevision", EditorHostValue::U64(initial_revision)),
    );
    let error = stale.error.expect("stale expectedRevision must fail");
    assert_eq!(error.kind, EditorHostErrorKind::State);
    assert!(error.message.contains("World revision mismatch"), "{error:?}");
    let unchanged = host.session.snapshot();
    assert_eq!(unchanged.nodes[0].components["Lamp"]["range"].as_float(), Some(12.0));
    assert_eq!(unchanged.nodes[1].components["Lamp"]["range"].as_float(), Some(12.0));

    let undone = host.session.undo();
    assert!(undone.is_success(), "{undone:?}");
    let restored = host.session.snapshot();
    assert_eq!(restored.nodes[0].components["Lamp"]["intensity"].as_float(), Some(1.0));
    assert_eq!(restored.nodes[1].components["Lamp"]["intensity"].as_float(), Some(3.0));
    assert_eq!(restored.nodes[0].components["Lamp"]["range"].as_float(), Some(5.0));
    assert_eq!(restored.nodes[1].components["Lamp"]["range"].as_float(), Some(5.0));
}
