//! Animation tasks authored through the Behavior Graph editor. The tasks here are
//! declared the way the engine's are, through the manifest; the real manifest
//! and engine tasks are checked in the managed script lifecycle tests. What
//! their fields offer comes from the assets they reference, read by the package
//! editor linked in like any other.

use acacia_animation3d::graph::authoring::AnimationGraphDescriptorKeys as AnimationKeys;
use acacia_behavior::BehaviorGraph;
use acacia_behavior::authoring::BehaviorGraphDescriptorKeys as Keys;
use acacia_core::AssetId;
use acacia_editor::host::EditorHost;
use acacia_editor::presentation::options::filter_assets_by_kind;
use acacia_editor::session::{AssetCreation, EditorSession};
use acacia_editor_protocol::{EditorHostRequest, EditorHostValue};
use acacia_graph::{DiagnosticSeverity, GraphValue};
use acacia_graph_editor::graph_authoring::GraphImportState;
use acacia_graph_editor::session::GraphEditing;

use super::behavior_graphs::{
    connect, enter, errors, field, imported, imported_runtime_bytes, named, property_key, set_text,
};
use super::graph_schemas::{GRAPH_EDITOR, create};
use acacia_editor_host::editor_services::fixture::install_linked_editors;

mod fixture;
use fixture::*;

#[test]
fn a_parameter_is_picked_from_the_graph_the_task_references_and_reaches_the_runtime() {
    crate::initialize_editor_registry();
    let project = Project::new();
    let (asset, authored, task) = {
        let mut session = project.services.session().borrow_mut();
        open_tree(&mut session, Keys::NODE_SEQUENCE);
        let task = create(&mut session, SET_FLOAT).id;

        // With nothing to read from, the field is plain text and nothing checks it.
        assert_eq!(row(&session, task, "Parameter").control_kind, "text");
        assert!(options(&session, task, "Parameter").is_empty());

        // A referenced graph turns it into a list of the parameters of that type:
        // `grounded` is a bool, and this task sets a float.
        pick_asset(&mut session, task, "Graph", project.graph);
        assert_eq!(row(&session, task, "Parameter").control_kind, "enum");
        assert_eq!(options(&session, task, "Parameter"), ["speed", "turn"]);

        pick(&mut session, task, "Parameter", "speed");
        imported(&session);
        assert_eq!(errors(&session), Vec::<String>::new());
        assert!(raised(&session, "graph.choice_missing").is_empty());
        assert_eq!(row(&session, task, "Parameter").value, "speed");

        // Undo takes the pick back from the document and the source, and redo
        // returns exactly what was picked.
        let authored = session.graphs().graph_snapshot().unwrap();
        assert_eq!(saved(&authored.source_path), authored.document);
        assert!(session.undo().is_success());
        let undone = session.graphs().graph_snapshot().unwrap();
        assert_ne!(
            held(&undone.document, task, "Parameter"),
            Some(GraphValue::String("speed".to_string()))
        );
        assert_eq!(saved(&undone.source_path), undone.document);
        assert!(session.redo().is_success());
        let redone = session.graphs().graph_snapshot().unwrap();
        assert_eq!(redone.document, authored.document);
        assert_eq!(saved(&redone.source_path), authored.document);
        imported(&session);

        (authored.asset_id, authored.document, task)
    };
    project.services.shutdown_with_host();

    // A new editor on the same project finds the binding as it was left, and
    // still reads its choices from the graph.
    let (session, _) = EditorSession::open_project(&project.root).unwrap();
    let reopened = acacia_editor_host::editor_services::fixture::services_for_session(session);
    install_linked_editors(&reopened, &project.root, &[GRAPH_EDITOR]);
    {
        let mut session = reopened.session().borrow_mut();
        let opened = session.graphs_mut().open_graph_asset(&asset.to_string());
        assert!(opened.is_success(), "{}", opened.message);
        assert_eq!(
            session.graphs().graph_snapshot().unwrap().document,
            authored
        );
        let offered = session
            .graphs()
            .graph_node_property_options(&task.to_string(), &field("Parameter"));
        let selected: Vec<_> = offered
            .iter()
            .filter(|option| option.selected)
            .map(|option| option.value.as_str())
            .collect();
        assert_eq!(selected, ["speed"]);
        assert_eq!(offered.len(), 2);
    }
    reopened.shutdown_with_host();

    // What the import committed carries the picked name and the reference in the
    // task's config, on the leaf the runtime calls.
    let graph =
        BehaviorGraph::from_runtime_bytes(&imported_runtime_bytes(&project.root, asset)).unwrap();
    let leaf = graph
        .required_leaves()
        .iter()
        .find(|leaf| leaf.name() == "game.set-float")
        .expect("the task's leaf");
    let config = leaf.config().expect("a typed task carries its config");
    assert!(holds_bytes(config, b"speed"));
    assert!(holds_bytes(config, project.graph.uuid().as_bytes()));
}

#[test]
fn a_name_its_assets_no_longer_offer_is_located_on_its_row_and_stays_held() {
    let project = Project::new();
    let mut session = project.services.session().borrow_mut();
    open_tree(&mut session, Keys::NODE_SEQUENCE);
    let task = create(&mut session, SET_FLOAT).id;
    pick_asset(&mut session, task, "Graph", project.graph);
    pick(&mut session, task, "Parameter", "speed");
    assert!(raised(&session, "graph.choice_missing").is_empty());

    // The graph renames the parameter. Editing the behavior graph looks again.
    write_animation_graph(
        &project.root,
        project.stand_in,
        &[("rate", AnimationKeys::TYPE_FLOAT)],
    );
    pick(&mut session, task, "Value", "2");
    assert_eq!(
        raised(&session, "graph.choice_missing"),
        on_row(task, "Parameter", DiagnosticSeverity::Warning)
    );
    // What it holds stays in the list, marked, beside what the graph now offers.
    let offered = session
        .graphs()
        .graph_node_property_options(&task.to_string(), &field("Parameter"));
    assert_eq!(
        offered
            .iter()
            .map(|option| (option.value.as_str(), option.selected))
            .collect::<Vec<_>>(),
        [("rate", false), ("speed", true)]
    );
    // An animator may run another graph, so it warns and still imports.
    assert_eq!(errors(&session), Vec::<String>::new());
    imported(&session);

    pick(&mut session, task, "Parameter", "rate");
    assert!(raised(&session, "graph.choice_missing").is_empty());

    // The name of another type does not satisfy the filter either.
    write_animation_graph(
        &project.root,
        project.stand_in,
        &[("rate", AnimationKeys::TYPE_BOOL)],
    );
    pick(&mut session, task, "Value", "3");
    assert_eq!(
        raised(&session, "graph.choice_missing"),
        on_row(task, "Parameter", DiagnosticSeverity::Warning)
    );

    // A reference it cannot read says so, keeps what is held, and leaves the
    // field usable.
    std::fs::write(project.root.join(GRAPH_PATH), b"not a graph").unwrap();
    pick(&mut session, task, "Value", "4");
    assert_eq!(
        raised(&session, "graph.choice_unavailable"),
        on_row(task, "Parameter", DiagnosticSeverity::Warning)
    );
    assert_eq!(options(&session, task, "Parameter"), ["rate"]);
}

#[test]
fn tags_and_slots_read_from_every_asset_the_task_references() {
    let project = Project::new();
    let mut session = project.services.session().borrow_mut();
    open_tree(&mut session, Keys::NODE_SEQUENCE);
    let task = create(&mut session, WAIT_TAG).id;
    assert_eq!(row(&session, task, "Tag").control_kind, "text");

    pick_asset(&mut session, task, "Montage", project.montage);
    assert_eq!(row(&session, task, "Tag").control_kind, "enum");
    assert_eq!(options(&session, task, "Tag"), ["hit"]);
    pick(&mut session, task, "Tag", "hit");
    assert!(raised(&session, "graph.choice_missing").is_empty());

    pick(&mut session, task, "Tag", "dodge");
    assert_eq!(
        raised(&session, "graph.choice_missing"),
        on_row(task, "Tag", DiagnosticSeverity::Warning)
    );
}

#[test]
fn an_asset_field_offers_only_what_its_type_expects() {
    let project = Project::new();
    let mut session = project.services.session().borrow_mut();
    open_tree(&mut session, Keys::NODE_SEQUENCE);
    let behavior = session.graphs().graph_snapshot().unwrap().asset_id;
    let set_float = create(&mut session, SET_FLOAT).id;
    let play = create(&mut session, PLAY_MONTAGE).id;

    let offered = |session: &EditorSession, node, property| {
        let row = row(session, node, property);
        assert_eq!(row.control_kind, "asset");
        filter_assets_by_kind(&session.snapshot().assets, &row.asset_kind)
            .into_iter()
            .map(|asset| asset.id.parse::<AssetId>().unwrap())
            .collect::<Vec<_>>()
    };
    let montages = offered(&session, play, "Montage");
    assert_eq!(montages, [project.montage]);
    let graphs = offered(&session, set_float, "Graph");
    assert_eq!(graphs, [project.graph]);
    assert!(!graphs.contains(&behavior));
    assert!(!graphs.contains(&project.stand_in));
}

#[test]
fn a_referenced_asset_that_is_gone_or_of_another_type_is_located_on_its_row() {
    let project = Project::new();
    let mut session = project.services.session().borrow_mut();
    open_tree(&mut session, Keys::NODE_SEQUENCE);
    let task = create(&mut session, PLAY_MONTAGE).id;

    pick_asset(&mut session, task, "Montage", AssetId::new());
    assert_eq!(
        raised(&session, "graph.asset_missing"),
        on_row(task, "Montage", DiagnosticSeverity::Error)
    );

    pick_asset(&mut session, task, "Montage", project.graph);
    assert!(raised(&session, "graph.asset_missing").is_empty());
    assert_eq!(
        raised(&session, "graph.asset_type"),
        on_row(task, "Montage", DiagnosticSeverity::Error)
    );

    pick_asset(&mut session, task, "Montage", project.montage);
    assert!(raised(&session, "graph.asset_type").is_empty());
    assert_eq!(
        row(&session, task, "Montage").value,
        project.montage.to_string()
    );
    assert_eq!(errors(&session), Vec::<String>::new());

    std::fs::remove_file(project.root.join(MONTAGE_PATH)).unwrap();
    assert!(session.refresh_assets().is_success());
    pick(&mut session, task, "Key", "1");
    assert_eq!(
        raised(&session, "graph.asset_missing"),
        on_row(task, "Montage", DiagnosticSeverity::Error)
    );
}

#[test]
fn a_target_no_runtime_id_can_name_fails_the_import_on_its_row() {
    let project = Project::new();
    let mut session = project.services.session().borrow_mut();
    open_tree(&mut session, Keys::NODE_SEQUENCE);
    let task = create(&mut session, PLAY_MONTAGE).id;

    pick(&mut session, task, "Target", "7");
    imported(&session);
    assert_eq!(errors(&session), Vec::<String>::new());

    let (_, _) = session.graphs_mut().set_graph_node_property(
        task,
        property_key(&field("Target")),
        Some(GraphValue::U64(u64::from(u32::MAX) + 1)),
    );
    let GraphImportState::Failed(failure) = session.graphs().graph_snapshot().unwrap().import_state
    else {
        panic!("a target no id can name fails the import");
    };
    assert!(failure.contains("behavior.task_value"), "{failure}");
    assert!(failure.contains(&task.to_string()), "{failure}");
}

#[test]
fn tasks_of_one_parallel_claiming_one_thing_warn_on_the_later_one() {
    let project = Project::new();
    let mut session = project.services.session().borrow_mut();
    open_tree(&mut session, Keys::NODE_PARALLEL);
    let first = create(&mut session, PLAY_MONTAGE).id;
    let second = create(&mut session, PLAY_MONTAGE).id;

    pick_asset(&mut session, first, "Montage", project.montage);
    assert!(raised(&session, CONFLICT).is_empty());
    pick_asset(&mut session, second, "Montage", project.montage);
    assert_eq!(
        raised(&session, CONFLICT),
        on_row(second, "Montage", DiagnosticSeverity::Warning)
    );

    // Another target is another animator as far as the document can tell.
    pick(&mut session, second, "Target", "7");
    assert!(raised(&session, CONFLICT).is_empty());
    pick(&mut session, second, "Target", "0");
    assert!(session.undo().is_success());
    assert!(session.undo().is_success());
    assert!(session.undo().is_success());
    assert!(raised(&session, CONFLICT).is_empty());

    // A playback key is held only while the earlier task waits on it.
    pick(&mut session, first, "Key", "3");
    pick(&mut session, second, "Key", "3");
    assert_eq!(
        raised(&session, CONFLICT),
        on_row(second, "Key", DiagnosticSeverity::Warning)
    );
    pick(&mut session, first, "Completion", IMMEDIATELY);
    assert!(raised(&session, CONFLICT).is_empty());
}

#[test]
fn gameplay_and_body_regions_or_sibling_states_claiming_one_thing_do_not_warn() {
    let project = Project::new();
    let mut session = project.services.session().borrow_mut();
    let created = session.create_and_select_asset(AssetCreation::Template {
        kind: "graph",
        template: Keys::TEMPLATE_PARALLEL_REGIONS,
    });
    assert!(created.is_success(), "{}", created.message);

    let document = session.graphs().graph_snapshot().unwrap().document;
    for name in ["Gameplay", "Body"] {
        let machine = named(&document, name).id;
        let idle = document
            .children(Some(machine))
            .into_iter()
            .find(|node| {
                node.properties.get(&property_key(Keys::PROPERTY_NAME))
                    == Some(&GraphValue::String("Idle".to_string()))
            })
            .unwrap()
            .id;
        // A second state beside it: sibling states never run together.
        for (index, state) in [Some(idle), None].into_iter().enumerate() {
            enter(&mut session, machine);
            let state = state.unwrap_or_else(|| create(&mut session, Keys::NODE_STATE).id);
            enter(&mut session, state);
            let tree = create(&mut session, Keys::NODE_BT);
            let region = format!("{name} Tree {index}");
            set_text(&mut session, tree.id, Keys::PROPERTY_NAME, &region);
            enter(&mut session, tree.id);
            let parallel = create(&mut session, Keys::NODE_PARALLEL);
            enter(&mut session, parallel.id);
            let task = create(&mut session, PLAY_MONTAGE).id;
            pick_asset(&mut session, task, "Montage", project.montage);
            pick(&mut session, task, "Key", "3");
        }
    }
    assert!(raised(&session, CONFLICT).is_empty());
    assert_eq!(errors(&session), Vec::<String>::new());
    imported(&session);
}

#[test]
fn a_completion_policy_and_a_failure_transition_are_authored_on_their_rows() {
    let project = Project::new();
    let mut session = project.services.session().borrow_mut();
    let created = session.create_and_select_asset(AssetCreation::Template {
        kind: "graph",
        template: Keys::TEMPLATE_STATE_MACHINE,
    });
    assert!(created.is_success(), "{}", created.message);
    let document = session.graphs().graph_snapshot().unwrap().document;
    let idle = named(&document, "Idle");
    enter(&mut session, idle.id);
    let tree = create(&mut session, Keys::NODE_BT);
    set_text(&mut session, tree.id, Keys::PROPERTY_NAME, "Tree");
    enter(&mut session, tree.id);
    let task = create(&mut session, PLAY_MONTAGE).id;

    // The palette a tree offers is where the task came from.
    assert_eq!(row(&session, task, "Completion").control_kind, "enum");
    assert_eq!(
        options(&session, task, "Completion"),
        [
            "acacia.behavior.task_enum.Game.Completion.Immediately",
            "acacia.behavior.task_enum.Game.Completion.WhenFinished",
        ]
    );
    pick(&mut session, task, "Completion", IMMEDIATELY);
    assert_eq!(row(&session, task, "Completion").value, "Immediately");
    imported(&session);

    // A state machine leaves the state the moment its tree fails.
    enter(&mut session, named(&document, "Main").id);
    let failed = create(&mut session, Keys::NODE_STATE);
    set_text(&mut session, failed.id, Keys::PROPERTY_NAME, "Failed");
    let edge = connect(&mut session, &idle, &failed);
    let (edited, _) = session.graphs_mut().set_graph_edge_property(
        edge,
        property_key(Keys::PROPERTY_ON_STATUS),
        Some(GraphValue::Enum(property_key(Keys::STATUS_FAILURE))),
    );
    assert!(edited.is_success(), "{}", edited.message);
    imported(&session);
    assert_eq!(errors(&session), Vec::<String>::new());
}

#[test]
fn an_asset_lists_the_behavior_graph_that_references_it() {
    let project = Project::new();
    let mut session = project.services.session().borrow_mut();
    open_tree(&mut session, Keys::NODE_SEQUENCE);
    let task = create(&mut session, PLAY_MONTAGE).id;
    pick_asset(&mut session, task, "Montage", project.montage);
    imported(&session);
    let behavior = session
        .graphs()
        .graph_snapshot()
        .unwrap()
        .asset_id
        .to_string();

    let dependencies = |session: &mut EditorSession, asset: String| {
        let response = EditorHost::new().dispatch(
            session,
            EditorHostRequest::new(DEPENDENCIES).with_argument("id", asset.into()),
        );
        assert!(response.error.is_none(), "{:?}", response.error);
        serde_json::to_value(response.value.unwrap_or(EditorHostValue::Null)).unwrap()
    };
    let referenced = dependencies(&mut session, project.montage.to_string());
    assert!(
        referenced["referencedBy"]
            .as_array()
            .unwrap()
            .iter()
            .any(|asset| asset == &serde_json::Value::String(behavior.clone())),
        "{referenced}"
    );
    let depends = dependencies(&mut session, behavior);
    assert!(
        depends["directDependencies"]
            .as_array()
            .unwrap()
            .iter()
            .any(|asset| asset == &serde_json::Value::String(project.montage.to_string())),
        "{depends}"
    );
}
