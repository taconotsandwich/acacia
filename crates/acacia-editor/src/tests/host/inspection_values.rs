use super::*;

/// A test component shaped like a 2D shape's control points: an array of
/// tables with numbers, an enum and a flag per element.
fn shape_host() -> (EditorFixture, String, EditorHostValue) {
    let mut descriptor = acacia_api_desc::component_descriptor!(
        DescriptorKey::new("acacia.test.Shape").unwrap(),
        "Shape",
        "Shape",
        ComponentCategory::Rendering,
        ComponentClassification::authoring(),
        ComponentDimension::Any,
    );
    descriptor.fields.push(acacia_api_desc::field_descriptor!(
        "Points",
        "Points",
        FieldType::Array {
            element: Box::new(FieldType::Table {
                fields: vec![
                    acacia_api_desc::field_descriptor!("PositionX", "Position X", FieldType::F32),
                    acacia_api_desc::field_descriptor!("PositionY", "Position Y", FieldType::F32),
                    acacia_api_desc::field_descriptor!(
                        "Mode",
                        "Mode",
                        FieldType::Enum {
                            variants: vec!["Linear".to_string(), "Continuous".to_string(), "Broken".to_string(),],
                            values: Vec::new(),
                        },
                    ),
                    acacia_api_desc::field_descriptor!("Corner", "Corner", FieldType::Bool),
                ],
            }),
        },
    ));
    let mut manifest = DescriptorManifest::new();
    manifest.components.push(descriptor);

    let node_id = uuid::Uuid::new_v4().to_string();
    let mut node = Node::new(node_id.clone(), "Shape");
    node.components.insert(
        "Shape".to_string(),
        acacia_binary::Value::Table(acacia_binary::Table::from_iter([(
            "Points".to_string(),
            acacia_binary::Value::Array(vec![stored_point(0.0, 0.0, "Linear", true)]),
        )])),
    );
    let mut state = EditorState::default();
    state.set_component_manifest(manifest);
    state.set_nodes(vec![node]);
    let component = object([
        ("stableId", "acacia.test.Shape".to_string().into()),
        ("displayName", "Shape".into()),
    ]);
    (
        EditorFixture::with_session(EditorSession::from_state(state)),
        node_id,
        component,
    )
}

fn stored_point(x: f64, y: f64, mode: &str, corner: bool) -> acacia_binary::Value {
    acacia_binary::Value::Table(acacia_binary::Table::from_iter([
        ("PositionX".to_string(), acacia_binary::Value::Float(x)),
        ("PositionY".to_string(), acacia_binary::Value::Float(y)),
        ("Mode".to_string(), acacia_binary::Value::String(mode.to_string())),
        ("Corner".to_string(), acacia_binary::Value::Boolean(corner)),
    ]))
}

fn property_point(x: f64, y: f64, mode: &str, corner: bool) -> EditorHostValue {
    object([
        ("kind", "Table".into()),
        (
            "fields",
            object([
                (
                    "PositionX",
                    object([
                        ("kind", "Value".into()),
                        ("value", object([("float", EditorHostValue::F64(x))])),
                    ]),
                ),
                (
                    "PositionY",
                    object([
                        ("kind", "Value".into()),
                        ("value", object([("float", EditorHostValue::F64(y))])),
                    ]),
                ),
                (
                    "Mode",
                    object([("kind", "Enum".into()), ("stringValue", mode.to_string().into())]),
                ),
                (
                    "Corner",
                    object([("kind", "Value".into()), ("value", object([("bool", corner.into())]))]),
                ),
            ]),
        ),
    ])
}

fn get_points(host: &mut EditorFixture, node_id: &str, component: &EditorHostValue) -> EditorHostValue {
    let response = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Session.Inspector.GetValue")
            .with_argument("node", node_id.to_string().into())
            .with_argument("componentType", component.clone())
            .with_argument("path", "Points".into()),
    );
    assert!(response.is_success(), "GetValue Points: {response:?}");
    response.value.expect("GetValue returns a value")
}

fn set_points(
    host: &mut EditorFixture,
    node_id: &str,
    component: &EditorHostValue,
    points: Vec<EditorHostValue>,
) -> EditorHostResponse {
    host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Session.Inspector.SetValue")
            .with_argument("node", node_id.to_string().into())
            .with_argument("componentType", component.clone())
            .with_argument("path", "Points".into())
            .with_argument(
                "value",
                object([("kind", "Array".into()), ("items", EditorHostValue::List(points))]),
            ),
    )
}

fn stored_points(host: &EditorFixture) -> acacia_binary::Value {
    host.session.snapshot().nodes[0].components["Shape"]
        .as_table()
        .and_then(|table| table.get("Points"))
        .cloned()
        .expect("Shape.Points is stored")
}

#[test]
fn set_value_writes_an_array_of_tables_and_undo_restores_it() {
    let (mut host, node_id, component) = shape_host();

    let before = get_points(&mut host, &node_id, &component);
    assert_eq!(string_field(&before, "kind"), "Array");
    let items = list_field(&before, "items");
    assert_eq!(items.len(), 1);
    assert_eq!(string_field(&items[0], "kind"), "Table");
    let mode = object_field_value(object_field_value(&items[0], "fields"), "Mode");
    assert_eq!(string_field(mode, "stringValue"), "Linear");
    assert!(!host.session.snapshot().can_undo);

    let set = set_points(
        &mut host,
        &node_id,
        &component,
        vec![
            property_point(1.0, 2.0, "Continuous", false),
            property_point(3.0, 4.0, "Broken", true),
        ],
    );
    assert!(set.is_success(), "SetValue Points: {set:?}");
    assert_eq!(
        stored_points(&host),
        acacia_binary::Value::Array(vec![
            stored_point(1.0, 2.0, "Continuous", false),
            stored_point(3.0, 4.0, "Broken", true),
        ])
    );
    let after = get_points(&mut host, &node_id, &component);
    let items = list_field(&after, "items");
    assert_eq!(items.len(), 2);
    let second = object_field_value(&items[1], "fields");
    assert_eq!(
        f64_field(
            object_field_value(object_field_value(second, "PositionY"), "value"),
            "float"
        ),
        4.0
    );
    assert!(host.session.snapshot().can_undo);

    // A leaf that fails the scalar parse refuses the whole write.
    let invalid = set_points(
        &mut host,
        &node_id,
        &component,
        vec![property_point(5.0, 6.0, "Sideways", true)],
    );
    let error = invalid.error.expect("an unknown enum variant must fail");
    assert!(error.message.contains("Points[0].Mode"), "{error:?}");
    assert_eq!(
        list_field(&get_points(&mut host, &node_id, &component), "items").len(),
        2
    );

    let undo = host.dispatch(EditorHostRequest::new("Acacia.Editor.Session.Undo.Undo"));
    assert!(undo.is_success(), "undo Points: {undo:?}");
    assert_eq!(
        stored_points(&host),
        acacia_binary::Value::Array(vec![stored_point(0.0, 0.0, "Linear", true)])
    );
    assert!(!host.session.snapshot().can_undo, "one SetValue is one undo step");
}

/// SetValue on a component's scalar field writes the node it names and
/// leaves the selection alone, so the edit is its only undo step.
#[test]
fn set_value_on_a_component_field_keeps_the_selection() {
    let mut descriptor = acacia_api_desc::component_descriptor!(
        DescriptorKey::new("acacia.test.Marker").unwrap(),
        "Marker",
        "Test Marker",
        ComponentCategory::Rendering,
        ComponentClassification::authoring(),
        ComponentDimension::Any,
    );
    descriptor
        .fields
        .push(acacia_api_desc::field_descriptor!("weight", "Weight", FieldType::F32));
    let mut manifest = DescriptorManifest::new();
    manifest.components.push(descriptor);
    let nodes = ["a", "b"].map(|id| {
        let mut node = Node::new(id, id.to_uppercase());
        node.components.insert(
            "Marker".to_string(),
            acacia_binary::Value::Table(acacia_binary::Table::from_iter([(
                "weight".to_string(),
                acacia_binary::Value::Float(1.0),
            )])),
        );
        node
    });
    let mut state = EditorState::default();
    state.set_component_manifest(manifest);
    state.set_nodes(nodes.to_vec());
    state.select_node("a");
    let mut host = EditorFixture::with_session(EditorSession::from_state(state));
    let weight = |host: &EditorFixture, node: usize| {
        host.session.snapshot().nodes[node].components["Marker"]
            .get("weight")
            .and_then(acacia_binary::Value::as_float)
    };
    let head = host.session.undo_history_head();

    let set = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Session.Inspector.SetValue")
            .with_argument("node", "b".into())
            .with_argument("componentType", "acacia.test.Marker".into())
            .with_argument("path", "weight".into())
            .with_argument(
                "value",
                object([
                    ("kind", "Value".into()),
                    ("value", object([("float", EditorHostValue::F64(2.0))])),
                ]),
            ),
    );
    assert!(set.is_success(), "{set:?}");
    assert_eq!(weight(&host, 1), Some(2.0));
    assert_eq!(host.session.snapshot().selected_node_ids, ["a"]);

    let undo = host.dispatch(EditorHostRequest::new("Acacia.Editor.Session.Undo.Undo"));
    assert!(undo.is_success(), "{undo:?}");
    assert_eq!(weight(&host, 1), Some(1.0));
    assert_eq!(
        host.session.undo_history_head().0,
        head.0,
        "one SetValue is one undo step"
    );
    assert_eq!(host.session.snapshot().selected_node_ids, ["a"]);
}

const TURRET: &str = "script://GameAssembly/Game.Turret";

/// A turret's component editor: it refuses a negative `Count` and keeps
/// `Doubled` at twice it.
#[derive(Debug)]
struct TurretEditor;

impl crate::session::ComponentEditorHooks for TurretEditor {
    fn run(
        &mut self,
        hook: crate::session::ComponentEditorHook<'_>,
        target: &crate::session::ComponentEditorTarget<'_>,
    ) -> Result<crate::session::ComponentEditorOutcome, crate::session::ComponentEditorHookError> {
        use crate::session::{ComponentEditorHook, ComponentEditorRefusal, ComponentFieldEdit};
        let count = target
            .values
            .get("Count")
            .and_then(acacia_binary::Value::as_integer)
            .unwrap_or_default();
        let mut outcome = crate::session::ComponentEditorOutcome::default();
        match hook {
            ComponentEditorHook::Validate { .. } if count < 0 => {
                outcome.refusal = Some(ComponentEditorRefusal {
                    message: "Count must not be negative.".to_string(),
                    fixed: false,
                });
            }
            ComponentEditorHook::Changed { .. } => outcome.edits.push(ComponentFieldEdit {
                path: "Doubled".to_string(),
                value: crate::session::ComponentFieldEditValue::Text((count * 2).to_string()),
            }),
            _ => {}
        }
        Ok(outcome)
    }
}

/// A host whose node `a` carries a turret script with a component editor.
fn turret_host() -> EditorFixture {
    let field = |name: &str| acacia_api_desc::FieldDescriptor::new(name, FieldType::I32).with_display_name(name);
    let mut turret =
        crate::state::ScriptBehaviorEntry::managed("Game.Turret", "Turret", 1, 0, crate::state::NodeDimension::General)
            .unwrap();
    turret.descriptor.fields = vec![field("Count"), field("Doubled")];
    let mut state = EditorState::default();
    state.set_script_behavior_manifest(vec![turret], None);
    let mut node = Node::new("a", "A");
    node.scripts.insert(
        "Game.Turret".to_string(),
        acacia_binary::Value::Table(acacia_binary::Table::from_iter([
            ("Count".to_string(), acacia_binary::Value::Integer(1)),
            ("Doubled".to_string(), acacia_binary::Value::Integer(2)),
        ])),
    );
    state.set_nodes(vec![node]);
    let mut session = EditorSession::from_state(state);
    session.replace_component_editors([(TURRET.to_string(), false)], Some(Box::new(TurretEditor)));
    EditorFixture::with_session(session)
}

fn turret_request(api: &str, path: &str) -> EditorHostRequest {
    EditorHostRequest::new(format!("Acacia.Editor.Session.Inspector.{api}"))
        .with_argument("node", "a".into())
        .with_argument(
            "componentType",
            object([
                ("stableId", TURRET.to_string().into()),
                ("displayName", TURRET.to_string().into()),
            ]),
        )
        .with_argument("path", path.into())
}

fn turret_count(value: i64) -> EditorHostValue {
    object([
        ("kind", "Value".into()),
        ("value", object([("int", EditorHostValue::I64(value))])),
    ])
}

fn stored_turret(host: &EditorFixture) -> (i64, i64) {
    let snapshot = host.session.snapshot();
    let script = &snapshot.nodes[0].scripts["Game.Turret"];
    let field = |name: &str| script.get(name).and_then(acacia_binary::Value::as_integer);
    (field("Count").unwrap(), field("Doubled").unwrap())
}

/// GetValue and SetValue reach a script's top-level fields by its
/// descriptor key, and write them as the field's default row does: the
/// script's component editor validates and follows up the edit, which is
/// one undo step.
#[test]
fn set_value_on_a_script_field_runs_its_component_editor_in_one_undo_step() {
    let mut host = turret_host();
    let get = host.dispatch(turret_request("GetValue", "Count"));
    assert_eq!(get.value, Some(turret_count(1)), "{get:?}");

    let set = host.dispatch(turret_request("SetValue", "Count").with_argument("value", turret_count(4)));
    assert!(set.is_success(), "{set:?}");
    assert_eq!(stored_turret(&host), (4, 8));
    let get = host.dispatch(turret_request("GetValue", "Doubled"));
    assert_eq!(get.value, Some(turret_count(8)), "{get:?}");

    let refused = host.dispatch(turret_request("SetValue", "Count").with_argument("value", turret_count(-3)));
    assert!(!refused.is_success(), "Validate refuses a negative count");
    assert_eq!(stored_turret(&host), (4, 8));
    let structured = object([("kind", "Array".into()), ("items", EditorHostValue::List(Vec::new()))]);
    let nested = host.dispatch(turret_request("SetValue", "Count").with_argument("value", structured));
    assert!(!nested.is_success(), "a script field takes a single value");
    let missing = host.dispatch(turret_request("GetValue", "Count.x"));
    assert!(!missing.is_success(), "only top-level fields are reached");

    let undo = host.dispatch(EditorHostRequest::new("Acacia.Editor.Session.Undo.Undo"));
    assert!(undo.is_success(), "{undo:?}");
    assert_eq!(stored_turret(&host), (1, 2));
    assert!(!host.session.snapshot().can_undo, "one SetValue is one undo step");
}

/// A turret's component editor that refuses a `Count` above the node's own
/// `Limit`, and keeps `Doubled` at twice the count.
#[derive(Debug)]
struct LimitedTurretEditor;

impl crate::session::ComponentEditorHooks for LimitedTurretEditor {
    fn run(
        &mut self,
        hook: crate::session::ComponentEditorHook<'_>,
        target: &crate::session::ComponentEditorTarget<'_>,
    ) -> Result<crate::session::ComponentEditorOutcome, crate::session::ComponentEditorHookError> {
        use crate::session::{ComponentEditorHook, ComponentEditorRefusal, ComponentFieldEdit};
        let field = |name: &str| {
            target
                .values
                .get(name)
                .and_then(acacia_binary::Value::as_integer)
                .unwrap_or_default()
        };
        let mut outcome = crate::session::ComponentEditorOutcome::default();
        match hook {
            ComponentEditorHook::Validate { .. } if field("Count") > field("Limit") => {
                outcome.refusal = Some(ComponentEditorRefusal {
                    message: "Count is above the limit.".to_string(),
                    fixed: false,
                });
            }
            ComponentEditorHook::Changed { .. } => outcome.edits.push(ComponentFieldEdit {
                path: "Doubled".to_string(),
                value: crate::session::ComponentFieldEditValue::Text((field("Count") * 2).to_string()),
            }),
            _ => {}
        }
        Ok(outcome)
    }
}

/// A host whose nodes `a` and `b`, both selected, carry a turret with the
/// given limits and a component editor that supports multi-edit.
fn limited_turrets_host(limits: [i64; 2]) -> EditorFixture {
    let field = |name: &str| acacia_api_desc::FieldDescriptor::new(name, FieldType::I32).with_display_name(name);
    let mut turret =
        crate::state::ScriptBehaviorEntry::managed("Game.Turret", "Turret", 1, 0, crate::state::NodeDimension::General)
            .unwrap();
    turret.descriptor.fields = vec![field("Count"), field("Doubled"), field("Limit")];
    let mut state = EditorState::default();
    state.set_script_behavior_manifest(vec![turret], None);
    let nodes = [("a", "A", limits[0]), ("b", "B", limits[1])].map(|(id, name, limit)| {
        let mut node = Node::new(id, name);
        node.scripts.insert(
            "Game.Turret".to_string(),
            acacia_binary::Value::Table(acacia_binary::Table::from_iter([
                ("Count".to_string(), acacia_binary::Value::Integer(1)),
                ("Doubled".to_string(), acacia_binary::Value::Integer(2)),
                ("Limit".to_string(), acacia_binary::Value::Integer(limit)),
            ])),
        );
        node
    });
    state.set_nodes(nodes.to_vec());
    state.select_nodes(&["a".to_string(), "b".to_string()]);
    let mut session = EditorSession::from_state(state);
    session.replace_component_editors([(TURRET.to_string(), true)], Some(Box::new(LimitedTurretEditor)));
    EditorFixture::with_session(session)
}

fn set_turret_counts(nodes: &[&str], count: i64) -> EditorHostRequest {
    EditorHostRequest::new("Acacia.Editor.Session.Inspector.SetValue")
        .with_argument(
            "nodes",
            EditorHostValue::List(nodes.iter().map(|node| (*node).into()).collect()),
        )
        .with_argument("componentType", TURRET.into())
        .with_argument("path", "Count".into())
        .with_argument("value", turret_count(count))
}

/// Each node's (Count, Doubled).
fn stored_turrets(host: &EditorFixture) -> Vec<(i64, i64)> {
    host.session
        .snapshot()
        .nodes
        .iter()
        .map(|node| {
            let field = |name: &str| {
                node.scripts["Game.Turret"]
                    .get(name)
                    .and_then(acacia_binary::Value::as_integer)
            };
            (field("Count").unwrap(), field("Doubled").unwrap())
        })
        .collect()
}

/// SetValue on `nodes` writes every node as SetValue on each would, with
/// the component editor's hooks on each, as one undo step that keeps the
/// selection.
#[test]
fn set_value_on_several_nodes_runs_each_nodes_editor_in_one_undo_step() {
    let mut host = limited_turrets_host([10, 10]);
    let head = host.session.undo_history_head();
    let set = host.dispatch(set_turret_counts(&["a", "b"], 4));
    assert!(set.is_success(), "{set:?}");
    assert_eq!(stored_turrets(&host), [(4, 8), (4, 8)]);
    assert_eq!(host.session.snapshot().selected_node_ids, ["a", "b"]);

    let undo = host.dispatch(EditorHostRequest::new("Acacia.Editor.Session.Undo.Undo"));
    assert!(undo.is_success(), "{undo:?}");
    assert_eq!(stored_turrets(&host), [(1, 2), (1, 2)]);
    assert_eq!(
        host.session.undo_history_head().0,
        head.0,
        "one SetValue is one undo step"
    );
    assert_eq!(host.session.snapshot().selected_node_ids, ["a", "b"]);

    let one = host.dispatch(set_turret_counts(&["b"], 3));
    assert!(one.is_success(), "{one:?}");
    assert_eq!(stored_turrets(&host), [(1, 2), (3, 6)]);
    assert_eq!(set.refresh_hints, one.refresh_hints, "each refresh once");
}

/// A node whose component editor refuses the value without a fix rejects
/// the whole SetValue: no node changes and nothing is left to undo.
#[test]
fn set_value_on_several_nodes_changes_none_when_one_editor_refuses() {
    let mut host = limited_turrets_host([10, 3]);
    let head = host.session.undo_history_head();
    let refused = host.dispatch(set_turret_counts(&["a", "b"], 5));
    assert!(!refused.is_success(), "b's editor refuses a count above its limit");
    assert_eq!(stored_turrets(&host), [(1, 2), (1, 2)]);
    assert_eq!(host.session.undo_history_head(), head);
    assert_eq!(host.session.snapshot().selected_node_ids, ["a", "b"]);

    let both = set_turret_counts(&["a"], 5).with_argument("node", "a".into());
    assert!(!host.dispatch(both).is_success(), "node and nodes together are refused");
    assert!(
        !host.dispatch(set_turret_counts(&[], 5)).is_success(),
        "no node is refused"
    );
    assert_eq!(stored_turrets(&host), [(1, 2), (1, 2)]);
}

/// GetValue and SetValue speak a script enum field's names; the script holds
/// its member's value.
#[test]
fn a_script_enum_field_speaks_names_and_stores_values() {
    let mode_type: FieldType = serde_json::from_value(serde_json::json!({
        "kind": "enum",
        "variants": ["Run", "Back"],
        "values": [5, -3],
    }))
    .unwrap();
    let mut mover =
        crate::state::ScriptBehaviorEntry::managed("Game.Mover", "Mover", 1, 0, crate::state::NodeDimension::General)
            .unwrap();
    mover.descriptor.fields = vec![acacia_api_desc::FieldDescriptor::new("Mode", mode_type).with_display_name("Mode")];
    let mut state = EditorState::default();
    state.set_script_behavior_manifest(vec![mover], None);
    let mut node = Node::new("a", "A");
    node.scripts.insert(
        "Game.Mover".to_string(),
        acacia_binary::Value::Table(acacia_binary::Table::from_iter([(
            "Mode".to_string(),
            acacia_binary::Value::Integer(5),
        )])),
    );
    state.set_nodes(vec![node]);
    let mut host = EditorFixture::with_session(EditorSession::from_state(state));

    let request = |api: &str| {
        EditorHostRequest::new(format!("Acacia.Editor.Session.Inspector.{api}"))
            .with_argument("node", "a".into())
            .with_argument(
                "componentType",
                object([
                    ("stableId", "script://GameAssembly/Game.Mover".into()),
                    ("displayName", "Mover".into()),
                ]),
            )
            .with_argument("path", "Mode".into())
    };
    let enum_value = |name: &str| object([("kind", "Enum".into()), ("stringValue", name.to_string().into())]);
    let stored = |host: &EditorFixture| {
        host.session.snapshot().nodes[0].scripts["Game.Mover"]
            .get("Mode")
            .cloned()
    };

    let get = host.dispatch(request("GetValue"));
    assert_eq!(get.value, Some(enum_value("Run")), "{get:?}");

    let set = host.dispatch(request("SetValue").with_argument("value", enum_value("Back")));
    assert!(set.is_success(), "{set:?}");
    assert_eq!(stored(&host), Some(acacia_binary::Value::Integer(-3)));
    let get = host.dispatch(request("GetValue"));
    assert_eq!(get.value, Some(enum_value("Back")), "{get:?}");

    let refused = host.dispatch(request("SetValue").with_argument("value", enum_value("Sprint")));
    assert!(!refused.is_success(), "{refused:?}");
    assert_eq!(stored(&host), Some(acacia_binary::Value::Integer(-3)));
}

#[test]
fn narrow_integer_fields_expose_distinct_type_names_and_enforce_ranges_over_host() {
    let field = |name: &str, kind: &str| {
        let ty: FieldType = serde_json::from_value(serde_json::json!({ "kind": kind })).expect(kind);
        acacia_api_desc::FieldDescriptor::new(name, ty).with_display_name(name)
    };
    let fields = vec![
        field("SignedByte", "i8"),
        field("SignedShort", "i16"),
        field("UnsignedByte", "u8"),
        field("UnsignedShort", "u16"),
    ];
    let mut descriptor = acacia_api_desc::component_descriptor!(
        DescriptorKey::new("acacia.test.Narrow").unwrap(),
        "Narrow",
        "Narrow",
        ComponentCategory::Core,
        ComponentClassification::authoring(),
        ComponentDimension::Any,
    );
    descriptor.fields = fields.clone();
    let mut manifest = DescriptorManifest::new();
    manifest.components.push(descriptor);

    let mut mover =
        crate::state::ScriptBehaviorEntry::managed("Game.Narrow", "Narrow", 1, 0, crate::state::NodeDimension::General)
            .unwrap();
    mover.descriptor.fields = fields;

    let mut state = EditorState::default();
    state.set_component_manifest(manifest);
    state.set_script_behavior_manifest(vec![mover], None);
    let mut node = Node::new("a", "A");
    node.components.insert(
        "Narrow".to_string(),
        acacia_binary::Value::Table(acacia_binary::Table::new()),
    );
    node.scripts.insert(
        "Game.Narrow".to_string(),
        acacia_binary::Value::Table(acacia_binary::Table::new()),
    );
    state.set_nodes(vec![node]);
    let mut host = EditorFixture::with_session(EditorSession::from_state(state));

    let inspect = host
        .dispatch(EditorHostRequest::new("Acacia.Editor.Session.Inspector.Inspect").with_argument("node", "a".into()));
    assert!(inspect.is_success(), "{inspect:?}");
    let Some(EditorHostValue::Object(context)) = inspect.value else {
        panic!("expected inspector context: {inspect:?}");
    };
    let Some(EditorHostValue::List(components)) = context.get("components") else {
        panic!("expected components list");
    };
    let Some(EditorHostValue::Object(first_component)) = components.first() else {
        panic!("expected Narrow component state");
    };
    let Some(EditorHostValue::List(properties)) = first_component.get("properties") else {
        panic!("expected property list");
    };
    let schemas: Vec<(&str, &str)> = properties
        .iter()
        .map(|entry| {
            let EditorHostValue::Object(prop) = entry else {
                panic!("expected property state object");
            };
            let schema = prop.get("schema").expect("missing property schema");
            (string_field(schema, "kind"), string_field(schema, "typeName"))
        })
        .collect();
    assert_eq!(
        schemas,
        vec![("Int", "i8"), ("Int", "i16"), ("Int", "u8"), ("Int", "u16")]
    );

    for component in [
        object([
            ("stableId", "acacia.test.Narrow".into()),
            ("displayName", "Narrow".into()),
        ]),
        object([
            ("stableId", "script://GameAssembly/Game.Narrow".into()),
            ("displayName", "Narrow".into()),
        ]),
    ] {
        for (path, bad, expected_range) in [
            ("SignedByte", 128_i64, "from -128 to 127"),
            ("SignedShort", -32769_i64, "from -32768 to 32767"),
            ("UnsignedByte", 256_i64, "from 0 to 255"),
            ("UnsignedShort", 65536_i64, "from 0 to 65535"),
        ] {
            let refused = host.dispatch(
                EditorHostRequest::new("Acacia.Editor.Session.Inspector.SetValue")
                    .with_argument("node", "a".into())
                    .with_argument("componentType", component.clone())
                    .with_argument("path", path.into())
                    .with_argument("value", EditorHostValue::I64(bad)),
            );
            assert!(!refused.is_success(), "{path}: {refused:?}");
            let message = refused
                .error
                .as_ref()
                .map(|error| error.message.as_str())
                .unwrap_or_default();
            assert!(message.contains(expected_range), "{path}: {message}");
        }
    }
}

#[test]
fn set_value_refuses_finite_f64_outside_f32_range_for_f32_vectors_quat_and_color() {
    let mut comp = acacia_api_desc::component_descriptor!(
        DescriptorKey::new("acacia.test.FloatBounds").unwrap(),
        "FloatBounds",
        "Float Bounds",
        ComponentCategory::Custom("test".to_string()),
        ComponentClassification::authoring(),
        ComponentDimension::Any,
    );
    for (name, ty) in [
        ("Scalar", FieldType::F32),
        ("V2", FieldType::Vec2),
        ("V3", FieldType::Vec3),
        ("V4", FieldType::Vec4),
        ("Q", FieldType::Quat),
        ("Tint", FieldType::Color),
    ] {
        comp.fields.push(acacia_api_desc::field_descriptor!(name, name, ty));
    }
    let mut manifest = DescriptorManifest::new();
    manifest.components.push(comp);

    let mut state = EditorState::default();
    state.set_component_manifest(manifest);
    let mut node = Node::new("a", "Node");
    node.components.insert(
        "FloatBounds".to_string(),
        acacia_binary::Value::Table(acacia_binary::Table::new()),
    );
    state.set_nodes(vec![node]);
    let mut host = EditorFixture::with_session(EditorSession::from_state(state));
    let node_id = "a".to_string();

    let component_type = object([
        ("stableId", "acacia.test.FloatBounds".into()),
        ("displayName", "FloatBounds".into()),
    ]);
    let expected_range = format!("from {:e} to {:e}", f32::MIN, f32::MAX);
    let canonical = |key: &'static str, payload: EditorHostValue| {
        object([("kind", "Value".into()), ("value", object([(key, payload)]))])
    };
    let cases = [
        ("Scalar", EditorHostValue::F64(1e40)),
        ("Scalar", canonical("float", EditorHostValue::F64(-1e40))),
        (
            "V2",
            canonical(
                "vec2",
                EditorHostValue::List(vec![EditorHostValue::F64(1e40), EditorHostValue::F64(0.0)]),
            ),
        ),
        ("V2", EditorHostValue::String("1e40 0".into())),
        (
            "V3",
            canonical(
                "vec3",
                EditorHostValue::List(vec![
                    EditorHostValue::F64(0.0),
                    EditorHostValue::F64(-1e40),
                    EditorHostValue::F64(0.0),
                ]),
            ),
        ),
        (
            "V4",
            canonical(
                "vec4",
                EditorHostValue::List(vec![
                    EditorHostValue::F64(0.0),
                    EditorHostValue::F64(0.0),
                    EditorHostValue::F64(1e40),
                    EditorHostValue::F64(0.0),
                ]),
            ),
        ),
        (
            "Q",
            canonical(
                "quat",
                EditorHostValue::List(vec![
                    EditorHostValue::F64(0.0),
                    EditorHostValue::F64(0.0),
                    EditorHostValue::F64(0.0),
                    EditorHostValue::F64(-1e40),
                ]),
            ),
        ),
        (
            "Tint",
            canonical(
                "color",
                object([
                    ("r", EditorHostValue::F64(1e40)),
                    ("g", EditorHostValue::F64(0.0)),
                    ("b", EditorHostValue::F64(0.0)),
                    ("a", EditorHostValue::F64(1.0)),
                ]),
            ),
        ),
        ("Tint", EditorHostValue::String("1e40 0 0 1".into())),
    ];

    for (path, bad) in cases {
        let refused = host.dispatch(
            EditorHostRequest::new("Acacia.Editor.Session.Inspector.SetValue")
                .with_argument("node", node_id.clone().into())
                .with_argument("componentType", component_type.clone())
                .with_argument("path", path.into())
                .with_argument("value", bad),
        );
        assert!(!refused.is_success(), "{path}: {refused:?}");
        let message = refused
            .error
            .as_ref()
            .map(|error| error.message.as_str())
            .unwrap_or_default();
        assert!(
            message.contains(&expected_range),
            "{path}: expected '{expected_range}' in '{message}'"
        );
    }
}
