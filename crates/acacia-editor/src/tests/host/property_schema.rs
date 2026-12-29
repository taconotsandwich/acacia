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
            fields: vec![acacia_api_desc::field_descriptor!("enabled", "Enabled", FieldType::Bool)],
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
    assert!(matches!(
        object_field_value(title_prop, "group"),
        EditorHostValue::Null
    ));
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
            EditorHostRequest::new("Acacia.Editor.Session.Inspector.Inspect")
                .with_argument("node", node_id.into()),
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
            EditorHostRequest::new("Acacia.Editor.Session.Inspector.Inspect")
                .with_argument("node", node_id.into()),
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
