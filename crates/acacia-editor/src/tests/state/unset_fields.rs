//! A component field that declares no default is one the component leaves unset,
//! as a body does its mass override. The editor stores no value for it until
//! someone sets one, and takes it away again when the component is reset.

use super::*;
use acacia_binary::{Table, Value};

const SOURCE: &str = "node_asset://body";

fn table<const N: usize>(entries: [(&str, Value); N]) -> Table {
    entries
        .into_iter()
        .map(|(name, value)| (name.to_string(), value))
        .collect()
}

/// A `Body` with a declared default beside an unset field of each kind, one of
/// them inside a table that declares a default, and a `Crate` that requires it.
fn body_manifest() -> DescriptorManifest {
    let component = |name: &str| {
        acacia_api_desc::component_descriptor!(
            DescriptorKey::new(format!("acacia.test.{name}")).unwrap(),
            name,
            name,
            ComponentCategory::Custom("test".to_string()),
            ComponentClassification::authoring(),
            ComponentDimension::Any,
        )
    };
    let unset = |name: &str, ty| acacia_api_desc::field_descriptor!(name, name, ty);
    let numbers = || FieldType::Array {
        element: Box::new(FieldType::F32),
    };

    let mut body = component("Body");
    body.fields = vec![
        field_with_default("gravity", FieldType::F32, 1.0),
        unset("mass", FieldType::F32),
        unset(
            "snap",
            FieldType::Enum {
                variants: vec!["None".into(), "Transform".into(), "Vertex".into()],
                values: Vec::new(),
            },
        ),
        unset("material", FieldType::AssetRef { asset_type: None }),
        unset("points", numbers()),
        unset(
            "falloff",
            FieldType::Table {
                fields: vec![
                    field_with_default("scale", FieldType::F32, 2.0),
                    unset("steps", numbers()),
                ],
            },
        ),
        field_with_default(
            "shape",
            FieldType::Table {
                fields: vec![
                    field_with_default("kind", FieldType::String, "box"),
                    unset("radius", FieldType::F32),
                ],
            },
            serde_json::json!({ "kind": "box" }),
        ),
    ];
    let mut wooden_crate = component("Crate");
    wooden_crate.required = vec![acacia_api_desc::DescriptorRef::new(body.key.clone())];

    let mut manifest = DescriptorManifest::new();
    manifest.components = vec![body, wooden_crate];
    manifest
}

/// What a `Body` stores at its defaults.
fn body_defaults() -> Table {
    table([
        ("gravity", Value::Float(1.0)),
        ("shape", Value::Table(table([("kind", Value::String("box".into()))]))),
    ])
}

/// A world with one selected node.
fn body_world() -> (EditorState, String) {
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    state.set_component_manifest(body_manifest());
    let node_id = Uuid::new_v4().to_string();
    state.set_nodes(vec![Node::new(node_id.clone(), "Player")]);
    state.select_node(&node_id);
    (state, node_id)
}

fn stored_body(state: &EditorState) -> Table {
    let file = state.to_node_file().unwrap();
    let node = file
        .nodes
        .iter()
        .find(|node| node.components.contains_key("Body"))
        .unwrap();
    node.components["Body"].as_table().unwrap().clone()
}

#[test]
fn every_way_to_add_a_component_leaves_its_unset_fields_out() {
    let (mut state, node_id) = body_world();
    state.attach_component_to_node(&node_id, "Body").unwrap();
    assert_eq!(stored_body(&state), body_defaults(), "attached");

    let (mut state, node_id) = body_world();
    state.attach_component_to_node(&node_id, "Crate").unwrap();
    assert_eq!(stored_body(&state), body_defaults(), "required by another component");

    let (mut state, _) = body_world();
    state
        .create_node_with_preset("Body", &["Body"], NodeDimension::D3)
        .unwrap();
    assert_eq!(stored_body(&state), body_defaults(), "created with the node");
}

#[test]
fn an_unset_field_shows_no_value_takes_one_and_loses_it_on_reset() {
    let (mut state, node_id) = body_world();
    state.attach_component_to_node(&node_id, "Body").unwrap();
    let mass_row = |state: &EditorState| {
        let fields = state.snapshot().inspector_fields;
        fields.into_iter().find(|field| field.field_key == "mass").unwrap()
    };
    let row = mass_row(&state);
    assert_eq!((row.value.as_str(), row.raw_value.as_str()), ("", ""));
    assert!(row.editable);

    // Zero is a value like any other once someone chose it.
    for (text, value) in [("5", 5.0), ("0", 0.0)] {
        state.set_node_component_field(&node_id, "Body", "mass", text).unwrap();
        assert_eq!(stored_body(&state)["mass"], Value::Float(value));
        assert_eq!(mass_row(&state).raw_value, text);
    }

    state.reset_component_on_node(&node_id, "Body").unwrap();
    assert_eq!(stored_body(&state), body_defaults());
    assert_eq!(mass_row(&state).value, "");

    state.undo();
    assert_eq!(stored_body(&state)["mass"], Value::Float(0.0));
}

/// The Inspector offers the rows of an unset table and an Add button for an
/// unset array, so an edit there sets the field first. It changes nothing
/// beside the field it is in.
#[test]
fn an_edit_inside_an_unset_field_sets_it() {
    let (mut state, node_id) = body_world();
    state.attach_component_to_node(&node_id, "Body").unwrap();

    state
        .mutate_node_component_array(&node_id, "Body", "points", ComponentArrayOp::Insert)
        .unwrap();
    state
        .set_node_component_field(&node_id, "Body", "points[0]", "4")
        .unwrap();
    state
        .mutate_node_component_array(&node_id, "Body", "falloff.steps", ComponentArrayOp::Insert)
        .unwrap();
    state
        .set_node_component_field(&node_id, "Body", "shape.radius", "3")
        .unwrap();

    let mut expected = body_defaults();
    expected.insert("points".into(), Value::Array(vec![Value::Float(4.0)]));
    expected.insert(
        "falloff".into(),
        Value::Table(table([
            ("scale", Value::Float(2.0)),
            ("steps", Value::Array(vec![Value::Float(0.0)])),
        ])),
    );
    expected.insert(
        "shape".into(),
        Value::Table(table([
            ("kind", Value::String("box".into())),
            ("radius", Value::Float(3.0)),
        ])),
    );
    assert_eq!(stored_body(&state), expected);
}

/// A world with an instance of a node asset whose root's `Body` stores `body`.
fn body_instance(body: Table) -> (EditorState, String) {
    let mut source = typed_node_asset_file(1.0);
    source.nodes[0].components = table([("Body", Value::Table(body))]);
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    state.set_component_manifest(body_manifest());
    state.node_asset_sources.insert(SOURCE.to_string(), source);
    let id = Uuid::from_u128(0xF05).to_string();
    state.set_nodes(vec![instance_node(&id, SOURCE, None)]);
    (state, id)
}

/// The instance's override of `Body`, and the `Body` its node has with it.
fn overridden_and_effective(state: &EditorState) -> (Table, Table) {
    let body = |components: &Table| components["Body"].as_table().unwrap().clone();
    let overrides = state.nodes[0].overrides.as_ref().unwrap();
    (
        body(overrides["components"].as_table().unwrap()),
        body(&state.expanded_nodes()[0].components),
    )
}

#[test]
fn an_instance_overrides_nothing_with_a_field_its_source_leaves_unset() {
    let (mut state, id) = body_instance(table([("gravity", Value::Float(3.0))]));
    state.reset_component_on_node(&id, "Body").unwrap();
    assert_eq!(overridden_and_effective(&state), (body_defaults(), body_defaults()));
}

/// An override merges over the source, so only a written value can clear one
/// the source sets. A reference, a text and an array have an empty value for
/// that. A number has none: it keeps the source's, since any number written
/// for it would be a value nobody chose.
#[test]
fn an_instance_at_its_defaults_clears_what_an_empty_value_can_clear() {
    let source = || {
        table([
            ("gravity", Value::Float(3.0)),
            ("mass", Value::Float(5.0)),
            ("material", Value::String("11111111-1111-1111-1111-111111111111".into())),
            ("points", Value::Array(vec![Value::Float(1.0)])),
        ])
    };
    let mut overridden = body_defaults();
    overridden.insert("material".into(), Value::String(String::new()));
    overridden.insert("points".into(), Value::Array(Vec::new()));
    let mut effective = overridden.clone();
    effective.insert("mass".into(), Value::Float(5.0));

    let (mut state, id) = body_instance(source());
    state.reset_component_on_node(&id, "Body").unwrap();
    assert_eq!(
        overridden_and_effective(&state),
        (overridden.clone(), effective.clone()),
        "reset"
    );

    let (mut state, id) = body_instance(source());
    state.remove_component_from_node(&id, "Body").unwrap();
    state.attach_component_to_node(&id, "Body").unwrap();
    assert_eq!(
        overridden_and_effective(&state),
        (overridden.clone(), effective.clone()),
        "removed and added again"
    );

    let (mut state, id) = body_instance(source());
    state.remove_component_from_node(&id, "Body").unwrap();
    state.attach_component_to_node(&id, "Crate").unwrap();
    assert_eq!(
        overridden_and_effective(&state),
        (overridden, effective),
        "removed and required again"
    );
}

#[test]
fn an_unset_enum_shows_not_set_takes_explicit_none_and_clears_back_to_omitted() {
    use crate::presentation::asset_structure::AssetStructurePanel;
    use crate::presentation::inspector::InspectorPanel;
    use crate::session::{EditorSession, InspectorFieldEdit};

    let (mut state, node_id) = body_world();
    state.attach_component_to_node(&node_id, "Body").unwrap();

    let snap_row = |session: &EditorSession| {
        let snapshot = session.snapshot();
        let panel = InspectorPanel::from_snapshot(&snapshot, &AssetStructurePanel::from_snapshot(&snapshot));
        panel
            .rows
            .into_iter()
            .find(|row| row.component == "Body" && row.field_key == "snap")
            .expect("Body.snap row")
    };

    let mut session = EditorSession::from_state(state);
    let session_body = |session: &EditorSession| {
        session
            .snapshot()
            .nodes
            .iter()
            .find(|node| node.components.contains_key("Body"))
            .unwrap()
            .components["Body"]
            .as_table()
            .unwrap()
            .clone()
    };
    let initial = snap_row(&session);
    assert_eq!(initial.editor_kind, "enum");
    assert_eq!(initial.value, "Not set");
    assert_eq!(initial.selected_index, 0);
    assert_eq!(initial.variants, vec!["Not set", "None", "Transform", "Vertex"]);
    assert_eq!(initial.option_values, vec!["", "None", "Transform", "Vertex"]);
    assert!(!session_body(&session).contains_key("snap"));

    // Choosing "None" stores an explicit override rather than omitting the key.
    assert!(
        session
            .edit_inspector_field(&initial.stamp, InspectorFieldEdit::Value("None"))
            .is_success()
    );
    let explicit_none = snap_row(&session);
    assert_eq!(explicit_none.value, "None");
    assert_eq!(explicit_none.selected_index, 1);
    assert_eq!(session_body(&session).get("snap"), Some(&Value::String("None".into())));

    // Choosing "Not set" (option value "") removes the key from the saved table.
    assert!(
        session
            .edit_inspector_field(&explicit_none.stamp, InspectorFieldEdit::Value(""))
            .is_success()
    );
    let cleared = snap_row(&session);
    assert_eq!(cleared.value, "Not set");
    assert_eq!(cleared.selected_index, 0);
    assert!(!session_body(&session).contains_key("snap"));

    // Clearing an already unset enum is a no-op and pushes no extra undo step.
    let head = session.undo_history_head();
    assert!(
        session
            .edit_inspector_field(&cleared.stamp, InspectorFieldEdit::Value(""))
            .is_success()
    );
    assert_eq!(session.undo_history_head(), head);

    // Undo restores the explicit "None" value; invalid variants are rejected.
    assert!(session.undo().is_success());
    assert_eq!(session_body(&session).get("snap"), Some(&Value::String("None".into())));
    assert!(
        !session
            .edit_inspector_field(&snap_row(&session).stamp, InspectorFieldEdit::Value("Bogus"))
            .is_success()
    );
    assert_eq!(session_body(&session).get("snap"), Some(&Value::String("None".into())));
}

#[test]
fn an_instance_unset_enum_can_override_and_return_to_unset_when_source_leaves_it_unset() {
    let (mut state, id) = body_instance(table([("gravity", Value::Float(3.0))]));
    state.select_node(&id);
    let snap_field = |state: &EditorState| {
        state
            .snapshot()
            .inspector_fields
            .into_iter()
            .find(|field| field.component == "Body" && field.field_key == "snap")
            .unwrap()
    };

    assert_eq!(snap_field(&state).value, "Not set");
    assert!(!snap_field(&state).is_overridden);

    state.set_node_component_field(&id, "Body", "snap", "Vertex").unwrap();
    assert_eq!(snap_field(&state).value, "Vertex");
    assert!(snap_field(&state).is_overridden);
    assert_eq!(snap_field(&state).revert_value.as_deref(), Some("Not set"));

    state.set_node_component_field(&id, "Body", "snap", "").unwrap();
    assert_eq!(snap_field(&state).value, "Not set");
    assert!(!snap_field(&state).is_overridden);
    assert!(state.nodes[0].overrides.is_none());

    // When the source sets a value, clearing via empty string cannot represent
    // key deletion in an additive override table and is refused.
    let (mut state, id) = body_instance(table([
        ("gravity", Value::Float(3.0)),
        ("snap", Value::String("Transform".into())),
    ]));
    assert!(state.set_node_component_field(&id, "Body", "snap", "").is_err());
}

/// The row of `Body`'s field `key` in the session's Inspector.
fn body_row(session: &crate::session::EditorSession, key: &str) -> crate::presentation::inspector::InspectorRow {
    use crate::presentation::asset_structure::AssetStructurePanel;
    use crate::presentation::inspector::InspectorPanel;

    let snapshot = session.snapshot();
    let panel = InspectorPanel::from_snapshot(&snapshot, &AssetStructurePanel::from_snapshot(&snapshot));
    panel
        .rows
        .into_iter()
        .find(|row| row.component == "Body" && row.field_key == key)
        .unwrap_or_else(|| panic!("Body.{key} row"))
}

/// The `Body` each of the session's nodes stores, in node order.
fn session_bodies(session: &crate::session::EditorSession) -> Vec<Table> {
    let snapshot = session.snapshot();
    snapshot
        .nodes
        .iter()
        .filter_map(|node| node.components.get("Body"))
        .map(|body| body.as_table().unwrap().clone())
        .collect()
}

/// What `falloff` stores once it is set and nothing in it was edited.
fn falloff_defaults() -> Value {
    Value::Table(table([
        ("scale", Value::Float(2.0)),
        ("steps", Value::Array(Vec::new())),
    ]))
}

#[test]
fn an_unset_group_shows_not_set_takes_its_defaults_and_clears_back_to_omitted() {
    use crate::session::{EditorSession, InspectorFieldEdit};

    let (mut state, node_id) = body_world();
    state.attach_component_to_node(&node_id, "Body").unwrap();
    let mut session = EditorSession::from_state(state);
    let edit = |session: &mut EditorSession, key: &str, value: &str| {
        let stamp = body_row(session, key).stamp;
        session.edit_inspector_field(&stamp, InspectorFieldEdit::Value(value))
    };
    let scale = |session: &EditorSession| {
        let row = body_row(session, "falloff.scale");
        (row.value, row.raw_value)
    };

    // The group's row stands above its settings, which show no value of
    // their own while the group is unset.
    let initial = body_row(&session, "falloff");
    assert_eq!(initial.editor_kind, "enum");
    assert!(initial.editable);
    assert_eq!(initial.value, "Not set");
    assert_eq!(initial.selected_index, 0);
    assert_eq!(initial.variants, vec!["Not set", "Set"]);
    assert_eq!(initial.option_values, vec!["", "Set"]);
    assert_eq!(scale(&session), (String::new(), String::new()));
    assert!(!session_bodies(&session)[0].contains_key("falloff"));

    // A table that declares a default is never unset and gets no such row.
    let snapshot = session.snapshot();
    assert!(!snapshot.inspector_fields.iter().any(|field| field.field_key == "shape"));
    assert_eq!(body_row(&session, "shape.kind").value, "box");

    // Setting the group stores its settings at their defaults.
    assert!(edit(&mut session, "falloff", "Set").is_success());
    let set = body_row(&session, "falloff");
    assert_eq!((set.value.as_str(), set.selected_index), ("Set", 1));
    assert_eq!(session_bodies(&session)[0].get("falloff"), Some(&falloff_defaults()));
    assert_eq!(scale(&session), ("2.000".to_string(), "2".to_string()));

    // Setting a group that is set changes nothing and is no undo step.
    assert!(edit(&mut session, "falloff.scale", "3").is_success());
    let head = session.undo_history_head();
    assert!(edit(&mut session, "falloff", "Set").is_success());
    assert_eq!(session.undo_history_head(), head);
    assert_eq!(scale(&session).1, "3");

    // Clearing it removes the key, and its settings show no value again.
    assert!(edit(&mut session, "falloff", "").is_success());
    assert_eq!(body_row(&session, "falloff").value, "Not set");
    assert!(!session_bodies(&session)[0].contains_key("falloff"));
    assert_eq!(scale(&session), (String::new(), String::new()));

    // Clearing an unset group is no undo step either.
    let head = session.undo_history_head();
    assert!(edit(&mut session, "falloff", "").is_success());
    assert_eq!(session.undo_history_head(), head);

    // Undo brings back what the group held; any other text is refused.
    assert!(session.undo().is_success());
    assert_eq!(scale(&session).1, "3");
    assert!(session.undo().is_success());
    assert!(session.undo().is_success());
    assert!(!session_bodies(&session)[0].contains_key("falloff"));
    assert!(!edit(&mut session, "falloff", "Bogus").is_success());
    assert!(!session_bodies(&session)[0].contains_key("falloff"));

    // An edit to one of its settings sets the group too.
    assert!(edit(&mut session, "falloff.scale", "4").is_success());
    assert_eq!(body_row(&session, "falloff").value, "Set");
}

#[test]
fn several_selected_nodes_show_a_mixed_group_and_set_or_clear_it_together() {
    use crate::session::{EditorSession, InspectorFieldEdit};

    let mut state = EditorState::default();
    attach_world_document(&mut state);
    state.set_component_manifest(body_manifest());
    state.set_nodes(vec![Node::new("a", "A"), Node::new("b", "B")]);
    for id in ["a", "b"] {
        state.attach_component_to_node(id, "Body").unwrap();
    }
    state
        .set_node_component_field("b", "Body", "falloff.scale", "5")
        .unwrap();
    let mut session = EditorSession::from_state(state);
    session.select_nodes(&["a".to_string(), "b".to_string()]);
    let edit = |session: &mut EditorSession, value: &str| {
        let stamp = body_row(session, "falloff").stamp;
        session.edit_inspector_field(&stamp, InspectorFieldEdit::Value(value))
    };
    let falloffs = |session: &EditorSession| {
        session_bodies(session)
            .iter()
            .map(|body| body.get("falloff").cloned())
            .collect::<Vec<_>>()
    };
    let kept = Value::Table(table([
        ("scale", Value::Float(5.0)),
        ("steps", Value::Array(Vec::new())),
    ]));

    let mixed = body_row(&session, "falloff");
    assert_eq!(mixed.value, "-");
    assert!(mixed.editable);
    assert_eq!(body_row(&session, "falloff.scale").value, "-");

    // Setting the group leaves alone the node that had it set.
    let head = session.undo_history_head();
    assert!(edit(&mut session, "Set").is_success());
    assert_eq!(falloffs(&session), [Some(falloff_defaults()), Some(kept.clone())]);
    assert_eq!(body_row(&session, "falloff").value, "Set");
    assert!(session.undo().is_success());
    assert_eq!(session.undo_history_head().0, head.0, "one undo step");
    assert_eq!(falloffs(&session), [None, Some(kept.clone())]);

    // Clearing it clears every node in one undo step.
    assert!(edit(&mut session, "").is_success());
    assert_eq!(falloffs(&session), [None, None]);
    assert_eq!(body_row(&session, "falloff").value, "Not set");
    assert!(session.undo().is_success());
    assert_eq!(session.undo_history_head().0, head.0, "one undo step");
    assert_eq!(falloffs(&session), [None, Some(kept)]);
}

#[test]
fn an_instance_sets_an_unset_group_as_an_override_and_clears_only_what_its_source_leaves_unset() {
    let (mut state, id) = body_instance(table([("gravity", Value::Float(3.0))]));
    state.select_node(&id);
    let row = |state: &EditorState, key: &str| {
        state
            .snapshot()
            .inspector_fields
            .into_iter()
            .find(|field| field.component == "Body" && field.field_key == key)
            .unwrap()
    };

    let unset = row(&state, "falloff");
    assert_eq!(unset.value, "Not set");
    assert!(unset.editable && !unset.is_overridden);

    state.set_node_component_field(&id, "Body", "falloff", "Set").unwrap();
    let set = row(&state, "falloff");
    assert_eq!(set.value, "Set");
    assert!(set.is_overridden);
    assert_eq!(set.revert_value.as_deref(), Some("Not set"));
    assert_eq!(row(&state, "falloff.scale").raw_value, "2");
    let (overridden, effective) = overridden_and_effective(&state);
    assert_eq!(overridden, table([("falloff", falloff_defaults())]));
    assert_eq!(effective.get("falloff"), Some(&falloff_defaults()));

    // Setting it again keeps the override as it is.
    let revision = state.snapshot().nodes.revision();
    state.set_node_component_field(&id, "Body", "falloff", "Set").unwrap();
    assert_eq!(state.snapshot().nodes.revision(), revision);
    assert!(state.set_node_component_field(&id, "Body", "falloff", "Bogus").is_err());

    state.set_node_component_field(&id, "Body", "falloff", "").unwrap();
    assert_eq!(row(&state, "falloff").value, "Not set");
    assert!(!row(&state, "falloff").is_overridden);
    assert!(state.nodes[0].overrides.is_none());

    // A group the source sets is neither replaced by its defaults nor
    // cleared: an override merges over the source and cannot delete a key.
    let source_falloff = Value::Table(table([("scale", Value::Float(7.0))]));
    let (mut state, id) = body_instance(table([
        ("gravity", Value::Float(3.0)),
        ("falloff", source_falloff.clone()),
    ]));
    state.select_node(&id);
    let from_source = row(&state, "falloff");
    assert_eq!(from_source.value, "Set");
    assert!(!from_source.is_overridden);
    state.set_node_component_field(&id, "Body", "falloff", "Set").unwrap();
    assert!(state.nodes[0].overrides.is_none());
    assert_eq!(
        state.expanded_nodes()[0].components["Body"].get("falloff"),
        Some(&source_falloff)
    );
    assert!(state.set_node_component_field(&id, "Body", "falloff", "").is_err());
}

#[test]
fn inserting_an_array_element_uses_field_defaults_and_ranges() {
    let mut ranged_weights = acacia_api_desc::field_descriptor!(
        "weights",
        "Weights",
        FieldType::Array {
            element: Box::new(FieldType::F32),
        },
    );
    ranged_weights.attributes.push(acacia_api_desc::FieldAttribute {
        name: "Range".to_string(),
        arguments: serde_json::json!({ "min": 1.0, "max": 10.0 }),
    });

    let shape_points = acacia_api_desc::field_descriptor!(
        "points",
        "Points",
        FieldType::Array {
            element: Box::new(FieldType::Table {
                fields: vec![
                    acacia_api_desc::field_descriptor!("Position", "Position", FieldType::Vec2),
                    field_with_default("Height", FieldType::F32, 1.0),
                    field_with_default("Corner", FieldType::Bool, true),
                    acacia_api_desc::field_descriptor!("Facing", "Facing", FieldType::Quat),
                    acacia_api_desc::field_descriptor!("Tint", "Tint", FieldType::Color),
                ],
            }),
        },
    );

    let mut spline = acacia_api_desc::component_descriptor!(
        DescriptorKey::new("acacia.test.Shape").unwrap(),
        "Shape",
        "Shape",
        ComponentCategory::Custom("test".to_string()),
        ComponentClassification::authoring(),
        ComponentDimension::Any,
    );
    spline.fields = vec![shape_points, ranged_weights];
    let mut manifest = DescriptorManifest::new();
    manifest.components.push(spline);

    let mut state = EditorState::default();
    attach_world_document(&mut state);
    state.set_component_manifest(manifest);
    let node_id = Uuid::new_v4().to_string();
    state.set_nodes(vec![Node::new(node_id.clone(), "Terrain")]);
    state.attach_component_to_node(&node_id, "Shape").unwrap();

    state
        .mutate_node_component_array(&node_id, "Shape", "points", ComponentArrayOp::Insert)
        .unwrap();
    state
        .mutate_node_component_array(&node_id, "Shape", "weights", ComponentArrayOp::Insert)
        .unwrap();

    let comp = state.nodes[0].components["Shape"].as_table().unwrap();
    let point = comp["points"].as_array().unwrap()[0].as_table().unwrap();
    assert_eq!(point["Height"], Value::Float(1.0));
    assert_eq!(point["Corner"], Value::Boolean(true));
    assert_eq!(
        point["Facing"],
        Value::Array(vec![
            Value::Float(0.0),
            Value::Float(0.0),
            Value::Float(0.0),
            Value::Float(1.0),
        ])
    );
    assert_eq!(
        point["Tint"],
        Value::Array(vec![
            Value::Float(0.0),
            Value::Float(0.0),
            Value::Float(0.0),
            Value::Float(1.0),
        ])
    );
    assert_eq!(comp["weights"].as_array().unwrap(), &[Value::Float(1.0)]);

    let (mut script_state, script_node) = world_with_field_script(
        "Game.Spawner",
        vec![acacia_api_desc::field_descriptor!(
            "waves",
            "Waves",
            FieldType::Array {
                element: Box::new(FieldType::Table {
                    fields: vec![
                        field_with_default("count", FieldType::I32, 3_i64),
                        field_with_default("delay", FieldType::F32, 1.5_f64),
                        acacia_api_desc::field_descriptor!(
                            "boss",
                            "Boss",
                            FieldType::Table {
                                fields: vec![field_with_default("health", FieldType::F32, 100.0_f64)],
                            },
                        ),
                    ],
                }),
            },
        )],
    );
    script_state
        .attach_script_to_node(&script_node, "Game.Spawner")
        .unwrap();
    script_state
        .mutate_node_script_array(&script_node, "Game.Spawner", "waves", ComponentArrayOp::Insert)
        .unwrap();
    let script_table = attached_script_table(&script_state, &script_node, "Game.Spawner");
    let wave = script_table["waves"].as_array().unwrap()[0].as_table().unwrap();
    assert_eq!(wave["count"], Value::Integer(3));
    assert_eq!(wave["delay"], Value::Float(1.5));
    assert_eq!(wave["boss"].as_table().unwrap()["health"], Value::Float(100.0));
}
