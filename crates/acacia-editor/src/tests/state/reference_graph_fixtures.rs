use super::*;

pub(super) fn direct_reference_component_state() -> (EditorState, String, u64, u64) {
    let contract = direct_reference_contract();
    let enemy_id = contract.implementers[0].type_id;
    let friendly_id = contract.implementers[1].type_id;
    let mut descriptor = acacia_api_desc::component_descriptor!(
        DescriptorKey::new("script://GameAssembly/Game.Owner").unwrap(),
        "Owner",
        "Owner",
        ComponentCategory::Scripting,
        ComponentClassification::authoring(),
        ComponentDimension::Any,
    );
    for field in ["target", "shared_a", "shared_b"] {
        descriptor.fields.push(acacia_api_desc::field_descriptor!(
            field,
            field,
            FieldType::Reference {
                contract: contract.clone(),
            },
        ));
    }
    descriptor.fields.push(acacia_api_desc::field_descriptor!(
        "targets",
        "Targets",
        FieldType::Array {
            element: Box::new(FieldType::Reference {
                contract: contract.clone(),
            }),
        },
    ));
    let mut manifest = DescriptorManifest::new();
    manifest.components.push(descriptor);

    let node_id = Uuid::new_v4().to_string();
    let mut node = Node::new(&node_id, "Owner");
    node.components.insert(
        "Owner".to_string(),
        acacia_binary::Value::Table(acacia_binary::Table::from_iter([
            ("target".to_string(), acacia_binary::Value::Integer(0)),
            ("shared_a".to_string(), acacia_binary::Value::Integer(1)),
            ("shared_b".to_string(), acacia_binary::Value::Integer(1)),
            (
                "targets".to_string(),
                acacia_binary::Value::Array(vec![acacia_binary::Value::Integer(0)]),
            ),
        ])),
    );
    node.refs
        .insert(1, direct_reference_entry("Game.EnemyTarget", 10, 0))
        .unwrap();

    let mut state = EditorState::default();
    attach_world_document(&mut state);
    state.set_component_manifest(manifest);
    state.set_reference_editor_metadata(direct_reference_metadata_for_fields(
        "Game.Owner",
        &["target", "shared_a", "shared_b"],
        &[("targets", DynamicReferenceRole::Element, None)],
    ));
    state.set_nodes(vec![node]);
    (state, node_id, enemy_id, friendly_id)
}

pub(super) fn graph_reference_component_state() -> (EditorState, String, u64, u64) {
    let contract = direct_reference_contract();
    let enemy_id = contract.implementers[0].type_id;
    let friendly_id = contract.implementers[1].type_id;
    let reference = || FieldType::Reference {
        contract: contract.clone(),
    };
    let holder = || FieldType::Table {
        fields: vec![acacia_api_desc::field_descriptor!(
            "target",
            "Target",
            reference()
        )],
    };
    let aggregate = FieldType::Table {
        fields: vec![
            acacia_api_desc::field_descriptor!(
                "Holder",
                "Holder",
                FieldType::Table {
                    fields: vec![acacia_api_desc::field_descriptor!(
                        "Target",
                        "Target",
                        reference()
                    )],
                },
            ),
            acacia_api_desc::field_descriptor!("Weight", "Weight", FieldType::I32),
        ],
    };
    let dictionary_row = FieldType::Table {
        fields: vec![
            acacia_api_desc::field_descriptor!("Key", "Key", FieldType::String),
            acacia_api_desc::field_descriptor!("Value", "Value", reference()),
        ],
    };
    let mut descriptor = acacia_api_desc::component_descriptor!(
        DescriptorKey::new("script://GameAssembly/Game.Owner").unwrap(),
        "Owner",
        "Owner",
        ComponentCategory::Scripting,
        ComponentClassification::authoring(),
        ComponentDimension::Any,
    );
    descriptor.fields = vec![
        acacia_api_desc::field_descriptor!("target", "Target", reference()),
        acacia_api_desc::field_descriptor!("shared_a", "Shared A", reference()),
        acacia_api_desc::field_descriptor!("shared_b", "Shared B", reference()),
        acacia_api_desc::field_descriptor!("holder", "Holder", holder()),
        acacia_api_desc::field_descriptor!(
            "targets",
            "Targets",
            FieldType::Array {
                element: Box::new(reference()),
            },
        ),
        acacia_api_desc::field_descriptor!(
            "list_targets",
            "List Targets",
            FieldType::Array {
                element: Box::new(reference()),
            },
        ),
        acacia_api_desc::field_descriptor!(
            "dictionary_targets",
            "Dictionary Targets",
            FieldType::Array {
                element: Box::new(dictionary_row),
            },
        ),
        acacia_api_desc::field_descriptor!(
            "set_targets",
            "Set Targets",
            FieldType::Array {
                element: Box::new(reference()),
            },
        ),
        acacia_api_desc::field_descriptor!(
            "aggregate_targets",
            "Aggregate Targets",
            FieldType::Array {
                element: Box::new(aggregate),
            },
        ),
    ];
    let mut manifest = DescriptorManifest::new();
    manifest.components.push(descriptor);

    let row = |key: &str, value: acacia_binary::Value| {
        acacia_binary::Value::Table(acacia_binary::Table::from_iter([
            (
                "Key".to_string(),
                acacia_binary::Value::String(key.to_string()),
            ),
            ("Value".to_string(), value),
        ]))
    };
    let aggregate_value = |target: i64, weight: i64| {
        acacia_binary::Value::Table(acacia_binary::Table::from_iter([
            (
                "Holder".to_string(),
                acacia_binary::Value::Table(acacia_binary::Table::from_iter([(
                    "Target".to_string(),
                    acacia_binary::Value::Integer(target),
                )])),
            ),
            ("Weight".to_string(), acacia_binary::Value::Integer(weight)),
        ]))
    };
    let node_id = Uuid::new_v4().to_string();
    let mut node = Node::new(&node_id, "Graph Owner");
    node.components.insert(
        "Owner".to_string(),
        acacia_binary::Value::Table(acacia_binary::Table::from_iter([
            ("target".to_string(), acacia_binary::Value::Integer(3)),
            ("shared_a".to_string(), acacia_binary::Value::Integer(1)),
            ("shared_b".to_string(), acacia_binary::Value::Integer(1)),
            (
                "holder".to_string(),
                acacia_binary::Value::Table(acacia_binary::Table::from_iter([(
                    "target".to_string(),
                    acacia_binary::Value::Integer(0),
                )])),
            ),
            (
                "targets".to_string(),
                acacia_binary::Value::Array(vec![acacia_binary::Value::Integer(0)]),
            ),
            (
                "list_targets".to_string(),
                acacia_binary::Value::Array(vec![acacia_binary::Value::Integer(0)]),
            ),
            (
                "dictionary_targets".to_string(),
                acacia_binary::Value::Array(vec![row("alpha", acacia_binary::Value::Integer(0))]),
            ),
            (
                "set_targets".to_string(),
                acacia_binary::Value::Array(vec![acacia_binary::Value::Integer(0)]),
            ),
            (
                "aggregate_targets".to_string(),
                acacia_binary::Value::Array(vec![aggregate_value(0, 7)]),
            ),
        ])),
    );
    node.refs
        .insert(1, direct_reference_entry("Game.EnemyTarget", 10, 0))
        .unwrap();
    node.refs
        .insert(3, direct_reference_entry("Game.FriendlyTarget", 20, 0))
        .unwrap();

    let mut state = EditorState::default();
    attach_world_document(&mut state);
    state.set_component_manifest(manifest);
    state.set_reference_editor_metadata(direct_reference_metadata(&["Game.Owner"]));
    state.set_nodes(vec![node]);
    (state, node_id, enemy_id, friendly_id)
}

pub(super) fn graph_reference_script_state() -> (EditorState, String, u64, u64) {
    let (mut state, node_id, enemy_id, friendly_id) = graph_reference_component_state();
    let fields = state
        .find_component_descriptor("Owner")
        .unwrap()
        .fields
        .clone();
    let mut node = state.nodes.remove(0);
    let owner = node.components.remove("Owner").unwrap();
    node.scripts.insert("Game.OwnerScript".to_string(), owner);
    state.set_script_behavior_manifest(
        vec![{
            let mut behavior = ScriptBehaviorEntry::managed(
                "Game.OwnerScript".to_string(),
                "OwnerScript".to_string(),
                xxhash_rust::xxh64::xxh64(b"Game.OwnerScript", 0),
                0,
                ScriptDimension::General,
            )
            .unwrap();
            behavior.descriptor.fields = fields;
            behavior
        }],
        None,
    );
    state.set_reference_editor_metadata(direct_reference_metadata(&["Game.OwnerScript"]));
    state.set_nodes(vec![node]);
    (state, node_id, enemy_id, friendly_id)
}

pub(super) fn graph_reference_component_and_script_state() -> (EditorState, String, u64, u64) {
    let (mut state, node_id, enemy_id, friendly_id) = graph_reference_component_state();
    let fields = state
        .find_component_descriptor("Owner")
        .unwrap()
        .fields
        .clone();
    let owner = state.nodes[0].components["Owner"].clone();
    state.nodes[0]
        .scripts
        .insert("Game.OwnerScript".to_string(), owner);
    state.set_script_behavior_manifest(
        vec![{
            let mut behavior = ScriptBehaviorEntry::managed(
                "Game.OwnerScript".to_string(),
                "OwnerScript".to_string(),
                xxhash_rust::xxh64::xxh64(b"Game.OwnerScript", 0),
                0,
                ScriptDimension::General,
            )
            .unwrap();
            behavior.descriptor.fields = fields;
            behavior
        }],
        None,
    );
    state.set_reference_editor_metadata(direct_reference_metadata(&[
        "Game.Owner",
        "Game.OwnerScript",
    ]));
    state.rebuild_expanded();
    (state, node_id, enemy_id, friendly_id)
}
