use acacia_core::AssetId;
use acacia_core::DiagnosticSeverity;
use acacia_graph::{
    ConnectionDecision, ConnectionEnd, GraphAssetValue, GraphCapabilities, GraphDiagnostics, GraphDocument,
    GraphElementId, GraphSchemaProvider, GraphValue, NodeId, PortId,
};

use super::super::keys::key_ref;
use super::super::{BehaviorGraphDescriptorKeys as Keys, BehaviorGraphSchema, BehaviorTaskCatalog};
use super::{Author, MANIFEST, STRIKE, field, load_current_manifest, load_manifest, text};

fn validate(catalog: BehaviorTaskCatalog, document: &GraphDocument) -> GraphDiagnostics {
    let mut out = GraphDiagnostics::new();
    BehaviorGraphSchema::new(catalog).validate(document, &mut out);
    out
}

fn codes(diagnostics: &GraphDiagnostics, node: NodeId) -> Vec<String> {
    diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.element == Some(GraphElementId::Node(node)))
        .map(|diagnostic| diagnostic.code.clone())
        .collect()
}

/// Root, tree, sequence, one typed task with its required fields set.
fn typed_graph() -> (Author, NodeId) {
    let mut author = Author::new();
    let root = author.root();
    let tree = author.named(Keys::NODE_BT, root, "Tree");
    let task = author.add(STRIKE, Some(tree));
    author.set(task, &field("Label"), text("hit"));
    author.set(
        task,
        &field("Graph"),
        GraphValue::Asset(GraphAssetValue {
            asset: AssetId::new(),
            expected: None,
        }),
    );
    (author, task)
}

#[test]
fn the_schema_is_valid_with_and_without_a_catalog() {
    for catalog in [load_current_manifest(MANIFEST), BehaviorTaskCatalog::absent()] {
        BehaviorGraphSchema::new(catalog)
            .schema()
            .validate()
            .expect("the schema is valid");
    }
}

#[test]
fn a_typed_task_kind_and_its_rows_come_from_the_manifest() {
    let schema = BehaviorGraphSchema::new(load_current_manifest(MANIFEST)).schema();
    let kind = schema.node_kind(&key_ref(STRIKE).key).expect("the kind");

    assert_eq!(kind.title, "Strike");
    assert_eq!(kind.category, "Combat");
    assert_eq!(kind.documentation.as_deref(), Some("Swings"));
    assert_eq!(kind.search_terms, vec!["Game.Strike".to_string()]);
    let row = |name: &str| {
        kind.properties
            .iter()
            .find(|property| property.reference.key.as_str() == field(name))
            .unwrap_or_else(|| panic!("a row for {name}"))
    };
    assert_eq!(kind.properties.len(), 7);
    assert_eq!(row("Speed").default_value, Some(GraphValue::F64(1.5)));
    assert!(!row("Speed").required);
    assert_eq!(row("Slot").default_value, Some(GraphValue::U64(0)));
    assert!(row("Label").required);
    assert_eq!(row("Label").default_value, None);
    assert_eq!(row("Label").field_value(), Some(text("")));
    let members: Vec<_> = row("Mode")
        .choices
        .iter()
        .map(|choice| choice.display_name.as_str())
        .collect();
    assert_eq!(members, ["Fast", "Slow"]);
    let Some(GraphValue::Asset(blank)) = &row("Graph").blank else {
        panic!("an asset field edits from a nil reference");
    };
    assert_eq!(blank.asset, AssetId::NIL);
    assert_eq!(
        blank.expected.as_ref().map(|expected| expected.key.as_str()),
        Some("acacia.behavior.behaviorgraph")
    );
}

#[test]
fn a_project_without_a_manifest_offers_no_typed_kinds() {
    let schema = BehaviorGraphSchema::new(BehaviorTaskCatalog::absent()).schema();

    assert!(schema.node_kind(&key_ref(STRIKE).key).is_none());
    assert!(schema.node_kind(&key_ref(Keys::NODE_SEQUENCE).key).is_some());
}

#[test]
fn tree_nodes_only_stand_in_trees_and_states_only_in_state_machines() {
    let schema = BehaviorGraphSchema::new(load_current_manifest(MANIFEST)).schema();
    let kind = |key: &str| schema.node_kind(&key_ref(key).key).expect("the kind");
    let parent = |key: &str| key_ref(key);
    let strike = kind(STRIKE);

    assert!(strike.allows_parent(Some(&parent(Keys::NODE_BT))));
    assert!(strike.allows_parent(Some(&parent(Keys::NODE_PARALLEL))));
    assert!(!strike.allows_parent(Some(&parent(Keys::NODE_FSM))));
    assert!(!strike.allows_parent(None));
    assert!(kind(Keys::NODE_STATE).allows_parent(Some(&parent(Keys::NODE_FSM))));
    assert!(!kind(Keys::NODE_STATE).allows_parent(Some(&parent(Keys::NODE_BT))));
    assert!(kind(Keys::NODE_FSM).allows_parent(Some(&parent(Keys::NODE_RUN))));
    assert!(kind(Keys::NODE_FSM).allows_parent(Some(&parent(Keys::NODE_STATE))));
    assert!(kind(Keys::NODE_ROOT).allows_parent(None));
    assert!(kind(Keys::NODE_SEQUENCE).ordered_children);
    assert!(kind(Keys::NODE_SELECTOR).ordered_children);
    assert!(kind(Keys::NODE_PARALLEL).ordered_children);
    assert!(!kind(Keys::NODE_INVERT).ordered_children);
}

#[test]
fn method_leaves_become_presets_of_plain_nodes_and_actions_do_not() {
    let schema = BehaviorGraphSchema::new(load_current_manifest(MANIFEST)).schema();
    let preset = |name: &str| schema.node_kind(&key_ref(&format!("{}Game.Brain.{name}", Keys::LEAF_PRESET_PREFIX)).key);

    let grounded = preset("IsGrounded").expect("a condition preset");
    let tree = schema
        .node_kind(&key_ref(Keys::NODE_BT).key)
        .expect("the kind")
        .instantiate([0.0, 0.0], None);
    assert!(tree.is_err(), "a tree needs a parent");
    let mut author = Author::new();
    let root = author.root();
    let tree = author.named(Keys::NODE_BT, root, "Tree");
    let node = grounded
        .instantiate([0.0, 0.0], author.document.node(tree))
        .expect("the preset stands in a tree");
    assert_eq!(node.kind.key.as_str(), Keys::NODE_CONDITION);
    assert_eq!(
        node.properties.get(&key_ref(Keys::PROPERTY_LEAF).key),
        Some(&text("IsGrounded"))
    );
    assert_eq!(preset("Patrol").expect("a task preset").category, "AI");
    assert!(preset("Shout").is_none());
}

#[test]
fn a_duplicate_or_unspellable_leaf_does_not_cost_the_whole_schema() {
    let catalog = load_current_manifest(
        r#"{"tasks":[],"leaves":[
        {"owner":"B","name":"Go","kind":"task","signature":"","category":null,"tooltip":null},
        {"owner":"B","name":"Go","kind":"task","signature":"","category":null,"tooltip":null},
        {"owner":"B","name":"é","kind":"task","signature":"","category":null,"tooltip":null}
        ]}"#,
    );

    let schema = BehaviorGraphSchema::new(catalog).schema();

    schema.validate().expect("the schema is valid");
    let presets = schema.nodes.iter().filter(|kind| kind.instance_kind.is_some()).count();
    assert_eq!(presets, 1);
}

fn decide(
    author: &Author,
    output_node: NodeId,
    output_port: PortId,
    input_node: NodeId,
    input_port: PortId,
) -> ConnectionDecision {
    let end = |node: NodeId, port: PortId| {
        let node = author.document.node(node).expect("the node");
        ConnectionEnd {
            node,
            port: node
                .ports
                .iter()
                .find(|candidate| candidate.id == port)
                .expect("the port"),
        }
    };
    BehaviorGraphSchema::new(BehaviorTaskCatalog::absent()).connection_policy(
        &author.document,
        end(output_node, output_port),
        end(input_node, input_port),
    )
}

#[test]
fn a_transition_may_return_to_its_state_but_not_cross_state_machines() {
    let mut author = Author::new();
    let root = author.root();
    let tree = author.named(Keys::NODE_BT, root, "Tree");
    let run = author.add(Keys::NODE_RUN, Some(tree));
    let first = author.named(Keys::NODE_FSM, run, "First");
    let a = author.initial_state(first, "A");
    let b = author.named(Keys::NODE_STATE, first, "B");
    let other_run = author.add(Keys::NODE_RUN, Some(tree));
    let second = author.named(Keys::NODE_FSM, other_run, "Second");
    let c = author.initial_state(second, "C");
    let out = |author: &Author, node: NodeId| author.document.node(node).expect("node").ports[1].id;
    let input = |author: &Author, node: NodeId| author.document.node(node).expect("node").ports[0].id;

    assert!(matches!(
        decide(&author, a, out(&author, a), b, input(&author, b)),
        ConnectionDecision::Allowed
    ));
    assert!(matches!(
        decide(&author, a, out(&author, a), a, input(&author, a)),
        ConnectionDecision::Allowed
    ));
    match decide(&author, a, out(&author, a), c, input(&author, c)) {
        ConnectionDecision::Rejected { code, .. } => {
            assert_eq!(code, "behavior.transition_region")
        }
        ConnectionDecision::Allowed => panic!("a transition cannot cross state machines"),
    }
}

#[test]
fn a_graph_naming_an_absent_task_keeps_the_node_and_says_why() {
    let (author, task) = typed_graph();
    let without = load_current_manifest(r#"{"tasks":[],"leaves":[]}"#);

    let diagnostics = validate(without, &author.document);

    assert!(author.document.node(task).is_some());
    assert!(codes(&diagnostics, task).iter().any(|i| i == "behavior.task_absent"));
    let message = &diagnostics
        .iter()
        .find(|diagnostic| diagnostic.code == "behavior.task_absent")
        .expect("the diagnostic")
        .message;
    assert!(message.contains("game.strike"), "{message}");
}

#[test]
fn an_absent_engine_task_blames_the_packages_and_not_the_scripts() {
    let (mut author, task) = typed_graph();
    let node = author.document.nodes.iter_mut().find(|node| node.id == task);
    node.expect("the task node").kind = key_ref(&format!("{}acacia.test.play", Keys::TASK_KIND_PREFIX));

    for catalog in [BehaviorTaskCatalog::absent(), load_current_manifest(MANIFEST)] {
        let diagnostics = validate(catalog.with_native_tasks(&[]), &author.document);

        let absent = diagnostics
            .iter()
            .find(|diagnostic| diagnostic.code == "behavior.task_absent")
            .expect("the diagnostic");
        assert_eq!(absent.element, Some(GraphElementId::Node(task)));
        assert_eq!(
            absent.message,
            "no engine package of this project has task 'acacia.test.play'"
        );
    }
}

#[test]
fn absent_and_broken_manifests_name_their_reason_on_the_node() {
    let (author, task) = typed_graph();

    let absent = validate(BehaviorTaskCatalog::absent(), &author.document);
    assert!(codes(&absent, task).iter().any(|i| i == "behavior.task_absent"));
    assert!(absent.iter().any(|d| d.message.contains("are built")));

    let broken = validate(load_manifest("{ not json"), &author.document);
    assert!(codes(&broken, task).iter().any(|i| i == "behavior.task_absent"));
    let document_level = broken
        .iter()
        .find(|diagnostic| diagnostic.code == "behavior.task_manifest_broken")
        .expect("the manifest is reported");
    assert_eq!(document_level.severity, DiagnosticSeverity::Error);
    assert!(document_level.message.contains("behavior_task_manifest.json"));
}

#[test]
fn a_task_the_catalog_left_out_is_reported_on_the_document() {
    let (author, _) = typed_graph();
    let engine_row = r#"{"leaves":[],"tasks":[{"id":"acacia.test.play","fullName":"Acacia.Play",
        "name":"Play","category":null,"tooltip":null,"fields":[]}]}"#;
    let catalog = load_current_manifest(engine_row).with_native_tasks(&[]);

    let diagnostics = validate(catalog, &author.document);

    let problem = diagnostics
        .iter()
        .find(|diagnostic| diagnostic.code == "behavior.task_catalog_problem")
        .expect("the left-out row is reported");
    assert_eq!(problem.severity, DiagnosticSeverity::Error);
    assert!(problem.message.contains("'acacia.test.play'"), "{}", problem.message);
}

#[test]
fn a_known_task_passes_and_stale_values_are_reported_on_their_property() {
    let (mut author, task) = typed_graph();
    let clean = validate(load_current_manifest(MANIFEST), &author.document);
    assert!(codes(&clean, task).is_empty(), "{clean:#?}");

    author.set(task, &field("Retired"), GraphValue::Bool(true));
    author.set(task, &field("Speed"), text("fast"));
    let stale = validate(load_current_manifest(MANIFEST), &author.document);

    let property = |code: &str| {
        stale
            .iter()
            .find(|diagnostic| diagnostic.code == code)
            .and_then(|diagnostic| diagnostic.property.as_ref())
            .map(|property| property.key.as_str().to_string())
    };
    assert_eq!(property("behavior.task_field_unknown"), Some(field("Retired")));
    assert_eq!(property("behavior.task_field_kind"), Some(field("Speed")));
}

#[test]
fn validation_reports_what_the_compiler_would() {
    let mut author = Author::new();
    let root = author.root();
    let fsm = author.named(Keys::NODE_FSM, root, "Main");
    author.named(Keys::NODE_STATE, fsm, "NotInitial");

    let diagnostics = validate(load_current_manifest(MANIFEST), &author.document);

    assert!(codes(&diagnostics, fsm).iter().any(|i| i == "behavior.initial_state"));
}

#[test]
fn a_sourced_field_declares_its_source_on_its_row() {
    let manifest = r#"{"leaves":[],"tasks":[{"id":"a","fullName":"A","name":"A",
        "category":null,"tooltip":null,"fields":[
        {"name":"Source","kind":"assetRef","assetType":"game.source","required":false},
        {"name":"Channel","kind":"identifier","identifierType":"C","required":false,"default":0},
        {"name":"Name","kind":"string","required":false,
         "choices":{"domain":"game.domain","source":"names","from":["Source"],
                    "filter":"float","filterFrom":"Channel"}}]}]}"#;
    let schema = BehaviorGraphSchema::new(load_current_manifest(manifest)).schema();
    let kind = schema
        .node_kind(&key_ref("acacia.behavior.task.a").key)
        .expect("the kind");

    let row = |name: &str| {
        kind.properties
            .iter()
            .find(|property| property.reference.key.as_str() == field(name))
            .expect("the row")
    };

    let source = row("Name").choice_source.as_ref().expect("a choice source");
    assert_eq!(source.domain, "game.domain");
    assert_eq!(source.source, "names");
    assert_eq!(
        source
            .from
            .iter()
            .map(|key| key.as_str().to_string())
            .collect::<Vec<_>>(),
        [field("Source")]
    );
    assert_eq!(source.filter.as_deref(), Some("float"));
    assert_eq!(
        source.filter_from.as_ref().map(|key| key.as_str().to_string()),
        Some(field("Channel"))
    );
    assert_eq!(row("Source").choice_source, None);
}

#[test]
fn choice_properties_default_to_their_first_choice() {
    let schema = BehaviorGraphSchema::new(BehaviorTaskCatalog::absent()).schema();
    let root = schema.node_kind(&key_ref(Keys::NODE_ROOT).key).expect("root kind");
    let completion = root
        .properties
        .iter()
        .find(|property| property.reference.key.as_str() == Keys::PROPERTY_COMPLETION)
        .expect("completion property");
    assert_eq!(
        completion.default_value,
        Some(GraphValue::Enum(key_ref(Keys::COMPLETION_REPEAT).key))
    );
}

#[test]
fn schema_advertises_groups_and_notes_capabilities() {
    let schema = BehaviorGraphSchema::new(BehaviorTaskCatalog::absent()).schema();
    assert_eq!(
        schema.capabilities,
        GraphCapabilities::GROUPS | GraphCapabilities::NOTES
    );
}

#[test]
fn transition_edge_schema_exposes_all_transition_properties() {
    let schema = BehaviorGraphSchema::new(BehaviorTaskCatalog::absent()).schema();
    let edge = schema
        .edges
        .iter()
        .find(|edge| edge.reference == key_ref(Keys::EDGE_TRANSITION))
        .expect("transition edge descriptor");
    let keys: Vec<&str> = edge
        .properties
        .iter()
        .map(|property| property.reference.key.as_str())
        .collect();
    assert_eq!(
        keys,
        [
            Keys::PROPERTY_CONDITION,
            Keys::PROPERTY_GUARD,
            Keys::PROPERTY_PRIORITY,
            Keys::PROPERTY_DELAY,
            Keys::PROPERTY_ON_STATUS,
        ]
    );
}
