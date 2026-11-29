//! The Behavior Inspector in the editor. Its window opens on the document the graph package embeds,
//! and what it reads and does runs here against a real Play session: a managed brain in the
//! compiled child, running a graph authored through this editor, answering the routes the window
//! uses.

use acacia_graph_editor::session::GraphEditing;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use acacia_behavior::authoring::{BehaviorGraphDescriptorKeys as Keys, authored_revision};
use acacia_behavior::inspection::BEHAVIOR_INSPECTION_DOMAIN;
use acacia_editor::host::EditorHost;
use acacia_editor::play::ipc_backend::IpcPlayBackend;
use acacia_editor::presentation::{
    asset_structure::AssetStructurePanel, inspector::InspectorPanel,
};
use acacia_editor::session::{AssetCreation, EditorSession};
use acacia_editor_protocol::{EditorHostRequest, EditorHostValue};
use acacia_graph::{GraphElementId, GraphNode, GraphValue, NodeId};
use acacia_graph_editor::{BehaviorInspection, InspectorRow, RowSelection};
use serde_json::{Value, json};

use super::behavior_graphs::{connect, enter, errors, imported, named, property_key, set_text};
use super::graph_schemas::{GRAPH_EDITOR, create, project_session, services};
use acacia_editor_host::editor_services::fixture::{
    install_linked_editors, update_extension_windows,
};

const WINDOW: &str = "acacia.behavior.inspector";
const DOCUMENT: &str = "package://acacia-graph/behavior-inspector.html";
const MENU: &str = "menu:Window/Behavior Inspector";
const PLAY_INSPECT: &str = "Acacia.Editor.Inspection.Play.Inspect";
const CHILD_TIMEOUT: Duration = Duration::from_secs(120);

const BRAIN: &str = r#"using Acacia.Engine;
using Acacia.Engine.Behavior;
using Acacia.Engine.Gameplay;

public sealed partial class InspectedBrain : AgentBrain
{
    [Condition]
    public bool Ready() => false;

    [Task]
    public LayerStatus Strike() => LayerStatus.Running;

    [Task]
    public LayerStatus Walk() => LayerStatus.Running;
}
"#;

#[test]
fn the_inspector_opens_on_the_document_its_package_embeds() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().join("inspector-project");
    let services = services(&project, &["acacia-graph", "acacia-behavior"]);
    install_linked_editors(&services, &project, &[GRAPH_EDITOR]);

    // The editor app decodes the window from the bytes its package embeds.
    acacia_ui_core::CompiledUiDocument::from_bytes(&services.package_asset(DOCUMENT).unwrap())
        .unwrap();

    services.execute_extension_command(MENU).unwrap();
    services.sync_extension_windows();

    assert_eq!(
        services
            .extension_window_content(WINDOW)
            .unwrap()
            .document
            .as_deref(),
        Some(DOCUMENT)
    );
    assert_eq!(services.extension_window_error(WINDOW), None);

    // Its refresh reads the routes from inside the window, with nothing in play.
    update_extension_windows(&services, Instant::now());
    update_extension_windows(&services, Instant::now() + Duration::from_secs(1));
    assert_eq!(services.extension_window_error(WINDOW), None);
    services.shutdown_with_host();
}

fn play_child() -> PathBuf {
    let child = std::env::var_os("ACACIA_PLAY_CHILD_PATH")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../target/acacia-dev/play-child-fixture/debug/acacia-play-child")
        });
    assert!(
        child.is_file(),
        "stage the compiled play child at {child:?}"
    );
    child
}

/// Answer the inspector as the window's editor context does, by dispatching each route.
fn routed(request: EditorHostRequest, session: &mut EditorSession) -> Result<Value, String> {
    let response = EditorHost::new().dispatch(session, request);
    if let Some(error) = response.error {
        return Err(error.message);
    }
    serde_json::to_value(response.value.unwrap_or(EditorHostValue::Null))
        .map_err(|error| error.to_string())
}

fn request(route: &str, arguments: Value) -> EditorHostRequest {
    let Value::Object(fields) = arguments else {
        panic!("route arguments are an object");
    };
    fields
        .into_iter()
        .fold(EditorHostRequest::new(route), |request, (name, value)| {
            request.with_argument(name, EditorHostValue::from_json(value))
        })
}

fn leaf(name: &str) -> String {
    format!("acacia.behavior.leaf.InspectedBrain.{name}")
}

struct Authored {
    asset: String,
    gameplay: NodeId,
    idle: NodeId,
    attacking: NodeId,
    moving: NodeId,
    strike: NodeId,
    walk: NodeId,
}

/// The settled shape, through the editor: a root tree's `Parallel` running a gameplay machine and
/// a body machine, each state holding a tree whose task keeps running, and a transition waiting
/// on a condition the brain never makes true.
fn author(session: &mut EditorSession) -> Authored {
    let created = session.create_and_select_asset(AssetCreation::Template {
        kind: "graph",
        template: Keys::TEMPLATE_PARALLEL_REGIONS,
    });
    assert!(created.is_success(), "{}", created.message);
    let snapshot = session.graphs().graph_snapshot().unwrap();
    let state_of = |region: &GraphNode| -> GraphNode {
        snapshot.document.children(Some(region.id))[0].clone()
    };
    let gameplay = named(&snapshot.document, "Gameplay");
    let body = named(&snapshot.document, "Body");
    let idle = state_of(&gameplay);
    let moving = state_of(&body);

    enter(session, gameplay.id);
    let attacking = create(session, Keys::NODE_STATE);
    set_text(session, attacking.id, Keys::PROPERTY_NAME, "Attacking");
    let attack = connect(session, &idle, &attacking);
    let (edited, _) = session.graphs_mut().set_graph_edge_property(
        attack,
        property_key(Keys::PROPERTY_CONDITION),
        Some(GraphValue::String("Ready".to_string())),
    );
    assert!(edited.is_success(), "{}", edited.message);

    let tree_holding = |session: &mut EditorSession, state: NodeId, name: &str, task: &str| {
        enter(session, state);
        let tree = create(session, Keys::NODE_BT);
        set_text(session, tree.id, Keys::PROPERTY_NAME, name);
        enter(session, tree.id);
        create(session, &leaf(task)).id
    };
    let strike = tree_holding(session, idle.id, "IdleTree", "Strike");
    let walk = tree_holding(session, moving.id, "MovingTree", "Walk");

    imported(session);
    assert_eq!(errors(session), Vec::<String>::new());
    Authored {
        asset: session
            .graphs()
            .graph_snapshot()
            .unwrap()
            .asset_id
            .to_string(),
        gameplay: gameplay.id,
        idle: idle.id,
        attacking: attacking.id,
        moving: moving.id,
        strike,
        walk,
    }
}

/// A playing child runs frames on its own loop, so only a paused one steps when it is told to.
fn enter_paused(session: &mut EditorSession) {
    session.enter_play_mode().unwrap();
    session.pause_play_mode().unwrap();
    session.step_play_mode(2).unwrap();
}

pub(super) fn row<'a>(rows: &'a [InspectorRow], start: &str) -> &'a InspectorRow {
    rows.iter()
        .find(|row| row.text.contains(start))
        .unwrap_or_else(|| {
            panic!(
                "no row holding {start:?} in {:#?}",
                rows.iter().map(|row| &row.text).collect::<Vec<_>>()
            )
        })
}

pub(super) fn console(session: &EditorSession) -> Vec<String> {
    session
        .snapshot()
        .console_entries
        .iter()
        .map(|entry| entry.message.clone())
        .collect()
}

/// The inspector row a brain's graph is assigned through, and a default its engine base declares.
fn assert_inspector_assigns_the_graph(session: &mut EditorSession, asset: &str) {
    let selected = session.select_node("00000000-0000-0000-0000-0000000000a1");
    assert!(selected.is_success(), "{}", selected.message);
    let snapshot = session.snapshot();
    let panel =
        InspectorPanel::from_snapshot(&snapshot, &AssetStructurePanel::from_snapshot(&snapshot));
    let row = |field: &str| {
        panel
            .rows
            .iter()
            .find(|row| row.script && row.field_key == field)
            .unwrap_or_else(|| panic!("no script row for {field}: {:?}", panel.rows))
    };
    let graph = row("_graph");
    assert_eq!(graph.editor_kind, "asset", "{graph:?}");
    assert!(graph.editable, "{graph:?}");
    assert_eq!(graph.raw_value, asset, "{graph:?}");
    assert_eq!(row("_tickInterval").value, "1");
    // The graph view follows the selected asset, and the rest of the session reads that view.
    let reselected = session.select_asset(asset);
    assert!(reselected.is_success(), "{}", reselected.message);
}

#[test]
#[ignore = "builds C# scripts and runs them in the compiled play child"]
fn a_running_session_answers_for_the_authored_parallel_graph() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().join("inspected-project");
    let session = project_session(
        &project,
        &["acacia-graph", "acacia-behavior", "acacia-script-cs"],
    );
    acacia_gpu_test_support::play_project_on_linked_gpu(&project);
    let services = acacia_editor_host::editor_services::fixture::services_for_session(session);
    std::fs::create_dir_all(project.join("assets/scripts/csharp")).unwrap();
    std::fs::write(
        project.join("assets/scripts/csharp/InspectedBrain.cs"),
        BRAIN,
    )
    .unwrap();
    {
        let mut session = services.session().borrow_mut();
        let built = session.build_scripts();
        assert!(built.is_success(), "{}", built.message);
    }
    // The palette holds the leaves of the build it reads.
    install_linked_editors(&services, &project, &[GRAPH_EDITOR]);

    let authored = {
        let mut session = services.session().borrow_mut();
        let authored = author(&mut session);
        std::fs::write(
            project.join("assets/worlds/inspected.acacia"),
            format!(
                r#"[node_file]
id = "00000000-0000-0000-0000-0000000000aa"
name = "Inspected"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-0000000000a1"
name = "Brain"
dimension = "general"
order = 0

[node.scripts.InspectedBrain]
_graph = "{}"
"#,
                authored.asset
            ),
        )
        .unwrap();
        let opened = session.open_world("assets/worlds/inspected.acacia");
        assert!(opened.is_success(), "{}", opened.message);
        assert_inspector_assigns_the_graph(&mut session, &authored.asset);
        session
            .install_play_backend(
                IpcPlayBackend::spawn_with_timeout(&play_child(), CHILD_TIMEOUT).unwrap(),
            )
            .unwrap();
        enter_paused(&mut session);
        authored
    };
    let document = services
        .session()
        .borrow()
        .graphs()
        .graph_snapshot()
        .unwrap()
        .document;
    let revision = authored_revision(&document).expect("the document compiles");

    let routes = |route: &str, arguments: Value| {
        routed(
            request(route, arguments),
            &mut services.session().borrow_mut(),
        )
    };
    let step = |frames: u32| {
        services
            .session()
            .borrow_mut()
            .step_play_mode(frames)
            .unwrap();
    };
    let view = || {
        services
            .session()
            .borrow()
            .graphs()
            .graph_snapshot()
            .unwrap()
            .view
    };

    // Both machines of the one graph answer: states and tasks, each with its execution, its
    // authored node and the revision it was compiled from.
    let mut inspection = BehaviorInspection::default();
    inspection.refresh(&routes).unwrap();
    assert!(
        inspection.rows().len() > 1,
        "{} {:?}",
        inspection.status(),
        console(&services.session().borrow())
    );
    let idle = row(inspection.rows(), "Gameplay: Idle").clone();
    assert!(idle.execution.unwrap() > 0, "{idle:?}");
    assert_eq!(idle.source_node(), Some(authored.idle.to_string().as_str()));
    let moving = row(inspection.rows(), "Body: Idle").clone();
    assert_eq!(
        moving.source_node(),
        Some(authored.moving.to_string().as_str())
    );
    assert_ne!(moving.execution, idle.execution);
    let strike = row(inspection.rows(), "Strike running").clone();
    assert_eq!(
        strike.source_node(),
        Some(authored.strike.to_string().as_str())
    );
    assert!(strike.execution.unwrap() > 0);
    let walk = row(inspection.rows(), "Walk running").clone();
    assert_eq!(walk.source_node(), Some(authored.walk.to_string().as_str()));
    assert!(row(inspection.rows(), "Brain ").text.contains("Running"));
    // Trees under `Run` report the statuses of their nodes too.
    row(inspection.rows(), "IdleTree 0: Task Running");
    row(inspection.rows(), "MovingTree 0: Task Running");
    let started = row(inspection.history(), "task_started MovingTree: Walk").clone();

    // Selecting a row stands the graph view where it was authored.
    assert_eq!(inspection.select(&strike, &routes), Ok(RowSelection::Shown));
    assert_eq!(
        view().selection,
        BTreeSet::from([GraphElementId::Node(authored.strike)])
    );
    assert_eq!(
        inspection.select(&started, &routes),
        Ok(RowSelection::Shown)
    );
    assert_eq!(
        view().selection,
        BTreeSet::from([GraphElementId::Node(authored.walk)])
    );

    // Forcing the condition takes the transition the brain's own answer never would.
    let ready = inspection
        .conditions()
        .iter()
        .position(|condition| condition.name == "Ready")
        .expect("the panel offers the condition");
    assert_eq!(inspection.conditions()[ready].forced, None);
    inspection.toggle_condition(ready, &routes).unwrap();
    assert_eq!(inspection.conditions()[ready].forced, Some(true));
    step(2);
    inspection.refresh(&routes).unwrap();
    let attacking = row(inspection.rows(), "Gameplay: Attacking").clone();
    assert_eq!(
        attacking.source_node(),
        Some(authored.attacking.to_string().as_str())
    );
    row(
        inspection.history(),
        "transition Gameplay: Idle -> Attacking",
    );
    // The state's task left with the transition, and says why.
    let left = row(inspection.history(), "task_exited IdleTree: Strike").clone();
    assert!(left.text.contains("Preempted"), "{}", left.text);
    assert_eq!(
        left.source_node(),
        Some(authored.strike.to_string().as_str())
    );
    // The other machine went on undisturbed.
    assert_eq!(
        row(inspection.rows(), "Walk running").execution,
        walk.execution
    );

    assert_eq!(
        inspection.select(&attacking, &routes),
        Ok(RowSelection::Shown)
    );
    assert_eq!(view().region.last(), Some(&authored.gameplay));
    assert_eq!(
        view().selection,
        BTreeSet::from([GraphElementId::Node(authored.attacking)])
    );

    // An edit makes what the brain runs an older revision of the document, and an entry read from
    // it no longer navigates. Taking the edit back by hand makes it current again; history replay
    // is refused during Play.
    {
        let mut session = services.session().borrow_mut();
        set_text(
            &mut session,
            authored.attacking,
            Keys::PROPERTY_NAME,
            "Swinging",
        );
        imported(&session);
        assert_ne!(
            authored_revision(&session.graphs().graph_snapshot().unwrap().document),
            Some(revision)
        );
    }
    let stood_at = view();
    assert_eq!(
        inspection.select(&idle, &routes),
        Ok(RowSelection::OldRevision)
    );
    assert_eq!(view().selection, stood_at.selection);
    {
        let mut session = services.session().borrow_mut();
        set_text(
            &mut session,
            authored.attacking,
            Keys::PROPERTY_NAME,
            "Attacking",
        );
        imported(&session);
    }
    assert_eq!(inspection.select(&idle, &routes), Ok(RowSelection::Shown));

    // A new session makes everything read from the old one stale, at the route and in the panel,
    // and starts clean: nothing it forced carries over.
    let old = routes("Acacia.Editor.Inspection.Play.Session", json!({})).unwrap()["session"]
        .as_str()
        .unwrap()
        .to_owned();
    {
        let mut session = services.session().borrow_mut();
        session.exit_play_mode().unwrap();
        assert_eq!(
            routed(
                request("Acacia.Editor.Inspection.Play.Session", json!({})),
                &mut session
            )
            .unwrap()["session"],
            Value::Null
        );
        enter_paused(&mut session);
    }
    assert_eq!(
        inspection.select(&idle, &routes),
        Ok(RowSelection::OldSession)
    );
    let stale = routes(
        PLAY_INSPECT,
        json!({ "session": old, "domain": BEHAVIOR_INSPECTION_DOMAIN }),
    )
    .unwrap();
    assert_eq!(stale["status"], "unavailable");
    assert_eq!(stale["reason"], "stale_session");

    inspection.refresh(&routes).unwrap();
    row(inspection.rows(), "Gameplay: Idle");
    assert_eq!(inspection.conditions()[ready].forced, None);

    services.session().borrow_mut().exit_play_mode().unwrap();
    services.shutdown_with_host();
}
