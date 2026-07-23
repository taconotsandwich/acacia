use super::*;

#[test]
fn host_exposes_closed_reference_picker_and_distinguishes_rid_from_type_id() {
    let implementer_name = "Game.EnemyTarget";
    let implementer_id = xxhash_rust::xxh64::xxh64(implementer_name.as_bytes(), 0);
    let mut descriptor = acacia_api_desc::component_descriptor!(
        DescriptorKey::new("script://GameAssembly/Game.Owner").unwrap(),
        "Owner",
        "Owner",
        ComponentCategory::Scripting,
        ComponentClassification::authoring(),
        ComponentDimension::Any,
    );
    descriptor.fields.push(acacia_api_desc::field_descriptor!(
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
    ));
    let reference_type = FieldType::Reference {
        contract: ReferenceContract {
            declared_type: "Game.ITarget".to_string(),
            implementers: vec![ReferenceImplementer {
                full_name: implementer_name.to_string(),
                type_id: implementer_id,
            }],
        },
    };
    descriptor.fields.push(acacia_api_desc::field_descriptor!(
        "targets",
        "Targets",
        FieldType::Array {
            element: Box::new(reference_type.clone()),
        },
    ));
    descriptor.fields.push(acacia_api_desc::field_descriptor!(
        "aggregate_targets",
        "Aggregate Targets",
        FieldType::Array {
            element: Box::new(FieldType::Table {
                fields: vec![
                    acacia_api_desc::field_descriptor!(
                        "Holder",
                        "Holder",
                        FieldType::Table {
                            fields: vec![acacia_api_desc::field_descriptor!(
                                "Target",
                                "Target",
                                reference_type
                            )],
                        },
                    ),
                    acacia_api_desc::field_descriptor!("Weight", "Weight", FieldType::I32),
                ],
            }),
        },
    ));
    let mut manifest = DescriptorManifest::new();
    manifest.components.push(descriptor);

    let node_id = uuid::Uuid::new_v4().to_string();
    let mut node = Node::new(node_id.clone(), "Reference Owner");
    node.components.insert(
        "Owner".to_string(),
        acacia_binary::Value::Table(acacia_binary::Table::from_iter([
            ("target".to_string(), acacia_binary::Value::Integer(0)),
            (
                "targets".to_string(),
                acacia_binary::Value::Array(vec![acacia_binary::Value::Integer(0)]),
            ),
            (
                "aggregate_targets".to_string(),
                acacia_binary::Value::Array(vec![acacia_binary::Value::Table(
                    acacia_binary::Table::from_iter([
                        (
                            "Holder".to_string(),
                            acacia_binary::Value::Table(acacia_binary::Table::from_iter([(
                                "Target".to_string(),
                                acacia_binary::Value::Integer(0),
                            )])),
                        ),
                        ("Weight".to_string(), acacia_binary::Value::Integer(9)),
                    ]),
                )]),
            ),
        ])),
    );
    let mut state = EditorState::default();
    state.set_component_manifest(manifest);
    state.set_reference_editor_metadata(host_reference_metadata(implementer_name, implementer_id));
    state.set_nodes(vec![node]);
    let mut host = EditorFixture::with_session(EditorSession::from_state(state));

    let schemas = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Inspection.Inspector.GetComponentSchemas")
            .with_argument("node", node_id.clone().into()),
    );
    let EditorHostValue::List(schemas) = schemas.value.unwrap() else {
        panic!("expected schema list");
    };
    let property = &list_field(&schemas[0], "properties")[0];
    assert_eq!(string_field(property, "kind"), "Object");
    assert_eq!(string_field(property, "typeName"), "Game.ITarget");
    assert!(!bool_field(property, "isReadOnly"));
    assert!(bool_field(property, "isNullable"));
    let options = list_field(property, "options");
    assert_eq!(options.len(), 2);
    assert_eq!(string_field(&options[0], "displayName"), "None");
    assert_eq!(u64_field(&options[0], "typeId"), 0);
    let null_selection = object_field_value(&options[0], "value");
    assert_eq!(string_field(null_selection, "kind"), "ReferenceType");
    assert_eq!(u64_field(null_selection, "typeId"), 0);
    let option = &options[1];
    assert_eq!(string_field(option, "displayName"), "EnemyTarget");
    assert_eq!(string_field(option, "fullName"), implementer_name);
    assert_eq!(u64_field(option, "typeId"), implementer_id);
    let type_selection = object_field_value(option, "value");
    assert_eq!(string_field(type_selection, "kind"), "ReferenceType");
    assert_eq!(u64_field(type_selection, "typeId"), implementer_id);

    let owner_ref = object([
        (
            "stableId",
            "script://GameAssembly/Game.Owner".to_string().into(),
        ),
        ("displayName", "Owner".into()),
    ]);
    let value = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Inspection.Inspector.GetValue")
            .with_argument("node", node_id.clone().into())
            .with_argument("componentType", owner_ref.clone())
            .with_argument("path", "target".into()),
    );
    let value = value.value.unwrap();
    assert_eq!(string_field(&value, "kind"), "Reference");
    assert_eq!(u64_field(&value, "referenceId"), 0);
    assert!(matches!(
        object_field_value(&value, "concreteTypeId"),
        EditorHostValue::Null
    ));
    assert_eq!(string_field(&value, "typeName"), "Game.ITarget");

    let ambiguous = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Inspection.Inspector.SetValue")
            .with_argument("node", node_id.clone().into())
            .with_argument("componentType", owner_ref.clone())
            .with_argument("path", "target".into())
            .with_argument(
                "value",
                object([
                    ("kind", "Reference".into()),
                    ("referenceId", implementer_id.into()),
                ]),
            ),
    );
    let error = ambiguous
        .error
        .expect("a RID-shaped value must not be treated as a type selection");
    assert_eq!(error.kind, EditorHostErrorKind::InvalidArguments);
    assert!(error.message.contains("referenceId is a RID"));

    let invalid_type = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Inspection.Inspector.SetValue")
            .with_argument("node", node_id.clone().into())
            .with_argument("componentType", owner_ref.clone())
            .with_argument("path", "target".into())
            .with_argument(
                "value",
                object([
                    ("kind", "ReferenceType".into()),
                    ("typeId", EditorHostValue::U64(42)),
                ]),
            ),
    );
    let error = invalid_type
        .error
        .expect("a contract-external type ID must fail");
    assert_eq!(error.kind, EditorHostErrorKind::State);
    assert!(error.message.contains("is not an implementer"));
    assert!(host.session.snapshot().nodes[0].refs.is_empty());

    let created = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Inspection.Inspector.SetValue")
            .with_argument("node", node_id.clone().into())
            .with_argument("componentType", owner_ref.clone())
            .with_argument("path", "target".into())
            .with_argument(
                "value",
                object([
                    ("kind", "ReferenceType".into()),
                    ("typeId", implementer_id.into()),
                ]),
            ),
    );
    assert!(created.is_success(), "{:?}", created.error);
    let snapshot = host.session.snapshot();
    let node = snapshot
        .nodes
        .iter()
        .find(|node| node.id == node_id)
        .unwrap();
    assert_eq!(
        node.components["Owner"].as_table().unwrap()["target"].as_integer(),
        Some(1)
    );
    let entry = node.refs.get(1).unwrap();
    assert_eq!(entry.type_id(), implementer_id);
    assert_eq!(entry.fixed(), &[4, 5, 6]);
    assert_eq!(entry.dynamic()["Label"], [2, 0, 0, 0, 7, 8]);

    let value = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Inspection.Inspector.GetValue")
            .with_argument("node", node_id.clone().into())
            .with_argument("componentType", owner_ref.clone())
            .with_argument("path", "target".into()),
    );
    let value = value.value.unwrap();
    assert_eq!(u64_field(&value, "referenceId"), 1);
    assert_eq!(u64_field(&value, "concreteTypeId"), implementer_id);

    for (path, expected_rid) in [
        ("targets[0]", 2_u64),
        ("aggregate_targets[0].Holder.Target", 3_u64),
    ] {
        let edited = host.dispatch(
            EditorHostRequest::new("Acacia.Editor.Inspection.Inspector.SetValue")
                .with_argument("node", node_id.clone().into())
                .with_argument("componentType", owner_ref.clone())
                .with_argument("path", path.into())
                .with_argument(
                    "value",
                    object([
                        ("kind", "ReferenceType".into()),
                        ("typeId", implementer_id.into()),
                    ]),
                ),
        );
        assert!(edited.is_success(), "{path}: {:?}", edited.error);
        let value = host.dispatch(
            EditorHostRequest::new("Acacia.Editor.Inspection.Inspector.GetValue")
                .with_argument("node", node_id.clone().into())
                .with_argument("componentType", owner_ref.clone())
                .with_argument("path", path.into()),
        );
        assert!(value.is_success(), "{path}: {:?}", value.error);
        let value = value.value.unwrap();
        assert_eq!(u64_field(&value, "referenceId"), expected_rid);
        assert_eq!(u64_field(&value, "concreteTypeId"), implementer_id);
    }
    assert_eq!(
        host.session.snapshot().nodes[0].components["Owner"]["aggregate_targets"][0]["Weight"]
            .as_integer(),
        Some(9)
    );

    let cleared = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Inspection.Inspector.SetValue")
            .with_argument("node", node_id.into())
            .with_argument("componentType", owner_ref)
            .with_argument("path", "target".into())
            .with_argument(
                "value",
                object([
                    ("kind", "ReferenceType".into()),
                    ("typeId", EditorHostValue::U64(0)),
                ]),
            ),
    );
    assert!(cleared.is_success(), "{:?}", cleared.error);
    let node = &host.session.snapshot().nodes[0];
    assert_eq!(
        node.components["Owner"].as_table().unwrap()["target"].as_integer(),
        Some(0)
    );
    assert_eq!(
        node.refs.len(),
        2,
        "null collects the direct field's now-unreachable entry"
    );
}
