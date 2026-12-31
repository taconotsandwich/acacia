//! The Behavior Graph, authored through the linked graph package's editor like
//! any domain: its palette comes from the manifest the script build writes, and
//! what it authors goes through the real import to bytes the runtime runs.

use acacia_graph_editor::session::GraphEditing;
use std::path::{Path, PathBuf};

use acacia_asset::{ImportTarget, ProjectImportStore};
use acacia_behavior::authoring::{
    BEHAVIOR_GRAPH_DOMAIN_KEY, BEHAVIOR_TASK_MANIFEST_FILE, BEHAVIOR_TASK_MANIFEST_SCHEMA,
    BehaviorGraphDescriptorKeys as Keys,
};
use acacia_behavior::engine::{behavior_graph_from_runtime_bytes, behavior_graph_required_leaves};
use acacia_behavior::{BehaviorVm, LayerStatus, LeafKind, LeafResult, VmYield};
use acacia_binary::{binary_value, value::Value};
use acacia_core::AssetId;
use acacia_core::DiagnosticSeverity;
use acacia_editor::session::{AssetCreation, EditorSession};
use acacia_graph::{
    DescriptorKey, EdgeId, GraphAssetValue, GraphDocument, GraphElementId, GraphNode, GraphSourceDocument, GraphValue,
    NodeId,
};
use acacia_graph_editor::graph_authoring::GraphImportState;
use base64::Engine;

use super::graph_schemas::{BEHAVIOR_EDITOR, create, port, services};
use acacia_editor_host::editor_services::fixture::install_linked_editors;

const PACKAGES: [&str; 2] = ["acacia-graph", "acacia-behavior"];
const STRIKE: &str = "acacia.behavior.task.game.strike";
const PATROL: &str = "acacia.behavior.leaf.Game.Brain.Patrol";
const MANIFEST: &str = r#"{
  "tasks": [{
    "id": "game.strike", "fullName": "Game.Strike", "name": "Strike",
    "category": "Combat", "tooltip": "Swings",
    "fields": [
      {"name": "Graph", "kind": "assetRef",
       "assetType": "acacia.behavior.behaviorgraph", "required": true},
      {"name": "Label", "kind": "string", "required": true},
      {"name": "Mode", "kind": "choice", "enumType": "Game.Mode",
       "values": ["Fast", "Slow"], "required": false, "default": "Slow"},
      {"name": "Slot", "kind": "identifier", "identifierType": "Game.Slot",
       "required": false, "default": 0},
      {"name": "Speed", "kind": "float", "required": false, "default": 1.5}
    ]
  }],
  "leaves": [
    {"owner": "Game.Brain", "name": "Patrol", "kind": "task",
     "signature": "LayerStatus Patrol()", "category": "AI", "tooltip": null}
  ]
}"#;

fn manifest_path(project: &Path) -> PathBuf {
    project
        .join("builds/editor/debug/scripts-native")
        .join(BEHAVIOR_TASK_MANIFEST_FILE)
}

pub(super) fn write_manifest(project: &Path, text: &str) {
    let path = manifest_path(project);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

pub(super) fn write_current_manifest(project: &Path, body: &str) {
    let mut document: serde_json::Value = serde_json::from_str(body).unwrap();
    document["schemaVersion"] = BEHAVIOR_TASK_MANIFEST_SCHEMA.into();
    write_manifest(project, &document.to_string());
}

pub(super) fn field(name: &str) -> String {
    format!("{}{name}", Keys::TASK_FIELD_PREFIX)
}

pub(super) fn property_key(key: &str) -> DescriptorKey {
    DescriptorKey::new(key).unwrap()
}

fn palette(session: &EditorSession) -> Vec<String> {
    session
        .graphs()
        .graph_node_create_options()
        .into_iter()
        .map(|option| option.kind)
        .collect()
}

pub(super) fn errors(session: &EditorSession) -> Vec<String> {
    session
        .graphs()
        .graph_snapshot()
        .unwrap()
        .diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.severity == DiagnosticSeverity::Error)
        .map(|diagnostic| format!("{}: {}", diagnostic.code, diagnostic.message))
        .collect()
}

pub(super) fn imported(session: &EditorSession) {
    let snapshot = session.graphs().graph_snapshot().unwrap();
    assert_eq!(snapshot.import_state, GraphImportState::Imported);
}

pub(super) fn named(document: &GraphDocument, name: &str) -> GraphNode {
    document
        .nodes
        .iter()
        .find(|node| {
            node.properties.get(&property_key(Keys::PROPERTY_NAME)) == Some(&GraphValue::String(name.to_string()))
        })
        .unwrap_or_else(|| panic!("a node named {name}"))
        .clone()
}

/// Stand the view inside `node`, walking down from the top level as a user does.
pub(super) fn enter(session: &mut EditorSession, node: NodeId) {
    let document = session.graphs().graph_snapshot().unwrap().document;
    let mut path = vec![node];
    while let Some(parent) = document.node(path[path.len() - 1]).unwrap().parent {
        path.push(parent);
    }
    // Refuses as "no change" when the view already stands at the top level.
    let _ = session.graphs_mut().navigate_graph_region(0);
    for region in path.iter().rev() {
        let region = region.to_string();
        assert!(session.graphs().graph_node_holds_region(&region));
        let entered = session.graphs_mut().enter_graph_region(&region);
        assert!(entered.is_success(), "{}", entered.message);
    }
}

pub(super) fn set_text(session: &mut EditorSession, node: NodeId, property: &str, value: &str) {
    let (edited, _) = session.graphs_mut().set_graph_node_property(
        node,
        property_key(property),
        Some(GraphValue::String(value.to_string())),
    );
    assert!(edited.is_success(), "{}", edited.message);
}

pub(super) fn connect(session: &mut EditorSession, from: &GraphNode, to: &GraphNode) -> EdgeId {
    let (connected, outcome) = session
        .graphs_mut()
        .connect_graph_ports(&port(from, Keys::PORT_STATE_OUT), &port(to, Keys::PORT_STATE_IN));
    assert!(connected.is_success(), "{}", connected.message);
    outcome
        .unwrap()
        .created
        .into_iter()
        .find_map(|element| match element {
            GraphElementId::Edge(id) => Some(id),
            _ => None,
        })
        .unwrap()
}

fn missing_rows(session: &EditorSession, node: NodeId) -> Vec<String> {
    session
        .graphs()
        .graph_snapshot()
        .unwrap()
        .diagnostics
        .iter()
        .filter(|diagnostic| {
            diagnostic.code == "graph.required_property" && diagnostic.element == Some(GraphElementId::Node(node))
        })
        .map(|diagnostic| diagnostic.property.as_ref().unwrap().key.to_string())
        .collect()
}

/// The bytes the runtime loads, from the output the import committed.
pub(super) fn imported_runtime_bytes(project: &Path, asset: AssetId) -> Vec<u8> {
    let output = ProjectImportStore::open(project)
        .unwrap()
        .read_output(&ImportTarget::editor(), asset)
        .unwrap()
        .expect("the import wrote an output");
    let Value::Table(fields) = binary_value::decode(&output).unwrap() else {
        panic!("the output is a table");
    };
    let Some(Value::String(encoded)) = fields.get("runtime_bytes_base64") else {
        panic!("the output carries its runtime bytes");
    };
    base64::engine::general_purpose::STANDARD.decode(encoded).unwrap()
}

/// Ticks `vm` once, with `pressed` conditions true and every task still running.
fn tick(vm: &mut BehaviorVm, pressed: &[&str]) -> Vec<(String, Option<Vec<u8>>)> {
    let mut tasks = Vec::new();
    let mut yielded = vm.begin_tick(0.25).unwrap();
    loop {
        yielded = match yielded {
            VmYield::Complete(_) => return tasks,
            VmYield::Leaf(request) => {
                let leaf = &behavior_graph_required_leaves(vm.graph())[request.index as usize];
                let (name, config) = (leaf.name().to_string(), leaf.config().map(<[u8]>::to_vec));
                let result = match request.kind {
                    LeafKind::Condition => LeafResult::Condition(pressed.contains(&name.as_str())),
                    LeafKind::Action => LeafResult::Action,
                    LeafKind::Task => {
                        tasks.push((name, config));
                        LeafResult::Task(LayerStatus::Running)
                    }
                };
                vm.submit(result).unwrap()
            }
            _ => vm.continue_event().unwrap(),
        };
    }
}

#[test]
fn a_behavior_graph_is_authored_saved_reopened_and_run() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().join("behavior-project");
    let services_a = services(&project, &PACKAGES);
    write_current_manifest(&project, MANIFEST);
    install_linked_editors(&services_a, &project, &[BEHAVIOR_EDITOR]);

    let (asset, authored, linked) = {
        let mut session = services_a.session().borrow_mut();
        let labels: Vec<_> = session
            .graphs()
            .graph_templates()
            .into_iter()
            .map(|template| (template.key, template.label))
            .collect();
        for (key, label) in [
            (Keys::TEMPLATE_STATE_MACHINE, "Behavior State Machine"),
            (Keys::TEMPLATE_PARALLEL_REGIONS, "Behavior Parallel Regions"),
        ] {
            assert!(labels.contains(&(key.to_string(), label.to_string())));
        }

        // Each template opens, compiles and shows no problem.
        let created = session.create_and_select_asset(AssetCreation::Template {
            kind: "graph",
            template: Keys::TEMPLATE_STATE_MACHINE,
        });
        assert!(created.is_success(), "{}", created.message);
        imported(&session);
        assert_eq!(errors(&session), Vec::<String>::new());
        let linked = session.graphs().graph_snapshot().unwrap().asset_id;

        let created = session.create_and_select_asset(AssetCreation::Template {
            kind: "graph",
            template: Keys::TEMPLATE_PARALLEL_REGIONS,
        });
        assert!(created.is_success(), "{}", created.message);
        imported(&session);
        assert_eq!(errors(&session), Vec::<String>::new());
        let snapshot = session.graphs().graph_snapshot().unwrap();
        assert_eq!(snapshot.document.domain.key.as_str(), BEHAVIOR_GRAPH_DOMAIN_KEY);
        assert_eq!(palette(&session), [Keys::NODE_ROOT]);

        // A state machine's region offers states, and no tree nodes.
        let gameplay = named(&snapshot.document, "Gameplay");
        enter(&mut session, gameplay.id);
        let offered = palette(&session);
        assert!(offered.iter().any(|kind| kind == Keys::NODE_STATE));
        assert!(offered.iter().any(|kind| kind == Keys::NODE_ANY_STATE));
        assert!(!offered.iter().any(|kind| kind == STRIKE || kind == Keys::NODE_TASK));

        // States and two transitions, one each way.
        let attacking = create(&mut session, Keys::NODE_STATE);
        set_text(&mut session, attacking.id, Keys::PROPERTY_NAME, "Attacking");
        let idle = named(&snapshot.document, "Idle");
        let attack = connect(&mut session, &idle, &attacking);
        let (edited, _) = session.graphs_mut().set_graph_edge_property(
            attack,
            property_key(Keys::PROPERTY_CONDITION),
            Some(GraphValue::String("AttackPressed".to_string())),
        );
        assert!(edited.is_success(), "{}", edited.message);
        connect(&mut session, &attacking, &idle);
        // A second transition out of one state: the port takes several.
        let again = connect(&mut session, &idle, &attacking);
        let (edited, _) = session.graphs_mut().set_graph_edge_property(
            again,
            property_key(Keys::PROPERTY_CONDITION),
            Some(GraphValue::String("AttackHeld".to_string())),
        );
        assert!(edited.is_success(), "{}", edited.message);

        // A state's nested region holds a tree, and a tree holds tree nodes.
        enter(&mut session, attacking.id);
        let tree = create(&mut session, Keys::NODE_BT);
        set_text(&mut session, tree.id, Keys::PROPERTY_NAME, "AttackTree");
        enter(&mut session, tree.id);
        let sequence = create(&mut session, Keys::NODE_SEQUENCE);
        enter(&mut session, sequence.id);

        // The task and its rows come from the manifest, not from code here.
        let options = session.graphs().graph_node_create_options();
        let strike_option = options.iter().find(|option| option.kind == STRIKE).unwrap();
        assert_eq!(
            (strike_option.label.as_str(), strike_option.category.as_str()),
            ("Strike", "Combat")
        );
        assert!(options.iter().any(|option| option.kind == PATROL));
        let strike = create(&mut session, STRIKE);
        assert_eq!(
            strike.properties.get(&property_key(&field("Speed"))),
            Some(&GraphValue::F64(1.5))
        );
        assert_eq!(missing_rows(&session, strike.id), [field("Graph"), field("Label")]);
        let enum_values: Vec<_> = session
            .graphs()
            .graph_node_property_options(&strike.id.to_string(), &field("Mode"))
            .into_iter()
            .map(|option| option.label)
            .collect();
        assert_eq!(enum_values, ["Fast", "Slow"]);

        let patrol = create(&mut session, PATROL);
        assert_eq!(patrol.kind.key.as_str(), Keys::NODE_TASK);
        assert_eq!(strike.order, Some(0));
        assert_eq!(patrol.order, Some(1));

        set_text(&mut session, strike.id, &field("Label"), "hit");
        let (edited, _) =
            session
                .graphs_mut()
                .set_graph_node_property_by_text(&strike.id.to_string(), &field("Slot"), "7");
        assert!(edited.is_success(), "{}", edited.message);
        assert_eq!(
            session
                .graphs()
                .graph_snapshot()
                .unwrap()
                .document
                .node(strike.id)
                .unwrap()
                .properties
                .get(&property_key(&field("Slot"))),
            Some(&GraphValue::U64(7))
        );

        // An asset the project does not hold is located on the node, and one it
        // does hold is accepted.
        let set_graph = |session: &mut EditorSession, id: AssetId| {
            session.graphs_mut().set_graph_node_property(
                strike.id,
                property_key(&field("Graph")),
                Some(GraphValue::Asset(GraphAssetValue {
                    asset: id,
                    expected: None,
                })),
            )
        };
        let _ = set_graph(&mut session, AssetId::new());
        let refused = session.graphs().graph_snapshot().unwrap();
        let GraphImportState::Failed(failure) = refused.import_state else {
            panic!("an asset nothing holds fails the import");
        };
        assert!(failure.contains("behavior.task_asset"), "{failure}");
        assert!(failure.contains(&strike.id.to_string()), "{failure}");
        let (accepted, _) = set_graph(&mut session, linked);
        assert!(accepted.is_success(), "{}", accepted.message);
        imported(&session);
        assert_eq!(errors(&session), Vec::<String>::new());
        assert!(missing_rows(&session, strike.id).is_empty());

        // Undo takes the last gesture back from the document and the source, and
        // redo returns exactly what was authored.
        let authored = session.graphs().graph_snapshot().unwrap();
        let saved = |path: &Path| {
            GraphSourceDocument::parse(&std::fs::read(path).unwrap())
                .unwrap()
                .into_graph()
        };
        assert_eq!(saved(&authored.source_path), authored.document);
        assert!(session.undo().is_success());
        let undone = session.graphs().graph_snapshot().unwrap();
        assert_ne!(undone.document, authored.document);
        assert_eq!(saved(&undone.source_path), undone.document);
        assert!(session.redo().is_success());
        let redone = session.graphs().graph_snapshot().unwrap();
        assert_eq!(redone.document, authored.document);
        assert_eq!(saved(&redone.source_path), authored.document);
        imported(&session);

        (authored.asset_id, authored.document, linked)
    };
    services_a.shutdown_with_host();

    // A new editor on the same project finds the graph as it was left.
    let (session, _) = EditorSession::open_project(&project, None).unwrap();
    let services_b = acacia_editor_host::editor_services::fixture::services_for_session(session);
    install_linked_editors(&services_b, &project, &[BEHAVIOR_EDITOR]);
    {
        let mut session = services_b.session().borrow_mut();
        let opened = session.graphs_mut().open_graph_asset(&asset.to_string());
        assert!(opened.is_success(), "{}", opened.message);
        let reopened = session.graphs().graph_snapshot().unwrap();
        assert_eq!(reopened.document, authored);
        assert_eq!(errors(&session), Vec::<String>::new());
    }
    services_b.shutdown_with_host();

    // What the real import compiled runs: both machines, then the authored
    // transition into the state whose tree holds the typed task and its config.
    let graph = behavior_graph_from_runtime_bytes(&imported_runtime_bytes(&project, asset)).unwrap();
    let mut vm = BehaviorVm::new(graph);
    tick(&mut vm, &[]);
    assert_eq!(
        vm.capture_snapshot().active_path(),
        ["Root:bt", "Gameplay:Idle", "Body:Idle"]
    );
    tick(&mut vm, &["AttackPressed"]);
    assert_eq!(
        vm.capture_snapshot().active_path(),
        ["Root:bt", "Gameplay:Attacking", "AttackTree:bt", "Body:Idle"]
    );
    let tasks = tick(&mut vm, &[]);
    assert_eq!(tasks[0].0, "game.strike");
    let config = tasks[0].1.as_deref().expect("a typed task carries its config");
    assert!(config.windows(3).any(|window| window == b"hit"));
    assert!(config.windows(16).any(|window| window == linked.value().as_bytes()));
    // The method task keeps its place behind it, without a config.
    let method = behavior_graph_required_leaves(vm.graph())
        .iter()
        .find(|leaf| leaf.name() == "Patrol")
        .expect("the preset's leaf");
    assert_eq!(method.config(), None);
}

#[test]
fn a_graph_keeps_and_names_a_task_the_manifest_does_not_declare() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().join("behavior-project");
    let services = services(&project, &PACKAGES);
    write_current_manifest(&project, MANIFEST);
    install_linked_editors(&services, &project, &[BEHAVIOR_EDITOR]);

    let strike = {
        let mut session = services.session().borrow_mut();
        let created = session.create_and_select_asset(AssetCreation::Template {
            kind: "graph",
            template: Keys::TEMPLATE_STATE_MACHINE,
        });
        assert!(created.is_success(), "{}", created.message);
        let idle = named(&session.graphs().graph_snapshot().unwrap().document, "Idle");
        enter(&mut session, idle.id);
        let tree = create(&mut session, Keys::NODE_BT);
        set_text(&mut session, tree.id, Keys::PROPERTY_NAME, "Tree");
        enter(&mut session, tree.id);
        let strike = create(&mut session, STRIKE);
        set_text(&mut session, strike.id, &field("Label"), "hit");
        strike.id
    };
    let reason = |services: &std::rc::Rc<acacia_editor_host::editor_services::EditorServices>| {
        let session = services.session().borrow();
        let snapshot = session.graphs().graph_snapshot().unwrap();
        assert!(snapshot.document.node(strike).is_some(), "the node is kept");
        assert!(!palette(&session).iter().any(|kind| kind == STRIKE));
        snapshot
            .diagnostics
            .iter()
            .find(|diagnostic| {
                diagnostic.code == "behavior.task_absent"
                    && diagnostic.element == Some(GraphElementId::Node(strike))
                    && diagnostic.severity == DiagnosticSeverity::Error
            })
            .expect("the node's problem is reported")
            .message
            .clone()
    };

    // The manifest the next build wrote no longer lists the task.
    write_current_manifest(&project, r#"{"tasks":[],"leaves":[]}"#);
    install_linked_editors(&services, &project, &[BEHAVIOR_EDITOR]);
    let dropped = reason(&services);
    assert!(dropped.contains("game.strike"), "{dropped}");

    // No build has written one.
    std::fs::remove_file(manifest_path(&project)).unwrap();
    install_linked_editors(&services, &project, &[BEHAVIOR_EDITOR]);
    let absent = reason(&services);
    assert!(absent.contains("are built"), "{absent}");

    // One a build left broken says so about the file as well as the node.
    write_manifest(&project, "{ not json");
    install_linked_editors(&services, &project, &[BEHAVIOR_EDITOR]);
    reason(&services);
    assert!(
        services
            .session()
            .borrow()
            .graphs()
            .graph_snapshot()
            .unwrap()
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == "behavior.task_manifest_broken")
    );

    // The task's return clears every one of them.
    write_current_manifest(&project, MANIFEST);
    install_linked_editors(&services, &project, &[BEHAVIOR_EDITOR]);
    let session = services.session().borrow();
    assert!(
        !session
            .graphs()
            .graph_snapshot()
            .unwrap()
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code.starts_with("behavior.task_"))
    );
    drop(session);
    services.shutdown_with_host();
}
