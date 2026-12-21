use std::sync::Arc;

use acacia_graph::{
    DynamicPortPolicy, GraphActionError, GraphActionOutcome, GraphCapabilities, GraphCommand, GraphContextAction,
    GraphContextTarget, GraphDocument, GraphElementId, GraphId, GraphLiveContext, GraphLiveReading,
    GraphNodePreviewAnswer, GraphNodePreviewMode, GraphNodePreviewPayload, GraphNodePreviewProvider,
    GraphNodePreviewRequest, GraphNodePreviewSpec, GraphSchema, GraphSchemaProvider, GraphSourceDocument,
    NodeCapabilities, NodeKindDescriptor, descriptor,
};
use acacia_inspection::InspectionSnapshot;
use uuid::Uuid;

use crate::live::DynamicGraphLiveAdapter;
use crate::session::GraphEditing;

use super::*;

const MULTI_DOMAIN: &str = "test.editor.graph";
const MULTI_NODE: &str = "test.editor.graph.node.item";

fn multi_schema() -> GraphSchema {
    GraphSchema {
        domain: descriptor(MULTI_DOMAIN).unwrap(),
        version: 0,
        capabilities: GraphCapabilities::VARIABLES,
        types: Vec::new(),
        edges: Vec::new(),
        nodes: vec![NodeKindDescriptor {
            reference: descriptor(MULTI_NODE).unwrap(),
            version: 0,
            title: "Item".to_string(),
            category: "Multi".to_string(),
            icon: None,
            search_terms: Vec::new(),
            documentation: None,
            ports: Vec::new(),
            properties: Vec::new(),
            capabilities: NodeCapabilities::SELECTABLE | NodeCapabilities::MOVABLE | NodeCapabilities::DELETABLE,
            dynamic_ports: DynamicPortPolicy::None,
            semantic_parents: Vec::new(),
            view_key: None,
            instance_kind: None,
            ordered_children: false,
        }],
        templates: Vec::new(),
        settings: Vec::new(),
        variable_types: Vec::new(),
        point_surfaces: Vec::new(),
        node_previews: vec![GraphNodePreviewSpec {
            node_kind: descriptor(MULTI_NODE).unwrap(),
            mode: GraphNodePreviewMode::Summary,
        }],
        subgraphs: Vec::new(),
    }
}

fn write_graph_asset(session: &mut EditorSession, project_dir: &std::path::Path, rel_path: &str) -> String {
    let file = project_dir.join(rel_path);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let document = GraphDocument::new(GraphId::new(), descriptor(MULTI_DOMAIN).unwrap(), 0);
    let source = GraphSourceDocument::from_graph(document).unwrap();
    std::fs::write(&file, source.source_bytes()).unwrap();
    let refreshed = session.refresh_assets();
    assert!(refreshed.is_success(), "{refreshed:?}");
    session
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == rel_path)
        .unwrap()
        .id
        .clone()
}

struct DummyLiveAdapter;

impl DynamicGraphLiveAdapter for DummyLiveAdapter {
    fn graph_domain(&self) -> &str {
        MULTI_DOMAIN
    }

    fn inspection_domain(&self) -> &str {
        "test.multi.inspect"
    }

    fn map_snapshot(
        &self,
        _context: &GraphLiveContext<'_>,
        _snapshot: &InspectionSnapshot,
    ) -> Result<GraphLiveReading, String> {
        Ok(GraphLiveReading::default())
    }
}

struct DummyPreviewProvider;

impl GraphNodePreviewProvider for DummyPreviewProvider {
    fn graph_domain(&self) -> &str {
        MULTI_DOMAIN
    }

    fn preview(&self, request: &GraphNodePreviewRequest) -> GraphNodePreviewAnswer {
        GraphNodePreviewAnswer {
            node: request.node,
            payload: GraphNodePreviewPayload::Summary {
                text: "Preview".to_string(),
                detail: request.session.to_string(),
            },
        }
    }
}

struct TestProvider;

impl GraphSchemaProvider for TestProvider {
    fn schema(&self) -> GraphSchema {
        multi_schema()
    }

    fn context_actions(&self, _graph: &GraphDocument, target: &GraphContextTarget) -> Vec<GraphContextAction> {
        match target {
            GraphContextTarget::Canvas { .. } => vec![GraphContextAction {
                id: "multi.spawn".to_string(),
                label: "Spawn Item".to_string(),
                category: Some("Multi".to_string()),
                shortcut: None,
                enabled: true,
            }],
            _ => Vec::new(),
        }
    }

    fn execute_context_action(
        &self,
        _graph: &GraphDocument,
        action_id: &str,
        target: &GraphContextTarget,
    ) -> Result<GraphActionOutcome, GraphActionError> {
        match (action_id, target) {
            ("multi.spawn", GraphContextTarget::Canvas { position }) => {
                let node = multi_schema().nodes[0].instantiate(*position, None).unwrap();
                Ok(GraphActionOutcome::new()
                    .with_command(GraphCommand::CreateNode { node })
                    .with_message("Spawned item"))
            }
            _ => Err(GraphActionError::UnknownAction {
                id: action_id.to_string(),
            }),
        }
    }

    fn search_entries(&self, _graph: &GraphDocument, query: &str) -> Vec<NodeKindDescriptor> {
        if query.is_empty() || "item".contains(&query.to_ascii_lowercase()) {
            multi_schema().nodes
        } else {
            Vec::new()
        }
    }
}

#[test]
fn concurrent_sessions_isolate_edits_selection_and_debug_targets() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("multi-project");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    session
        .graphs_mut()
        .register_graph_schema_provider(Arc::new(TestProvider));

    let asset_a = write_graph_asset(&mut session, &project_dir, "assets/graphs/a.acaciadata");
    let asset_b = write_graph_asset(&mut session, &project_dir, "assets/graphs/b.acaciadata");

    let (open_a, session_a) = session.graphs_mut().open_graph_in_new_session(&asset_a);
    assert!(open_a.is_success(), "{}", open_a.message);
    let session_a = session_a.unwrap();

    let (open_b, session_b) = session.graphs_mut().open_graph_in_new_session(&asset_b);
    assert!(open_b.is_success(), "{}", open_b.message);
    let session_b = session_b.unwrap();

    assert_ne!(session_a, session_b);
    assert_eq!(session.graphs().active_session_id(), Some(session_b));
    assert_eq!(session.graphs().open_sessions().len(), 2);

    // Edit session A while session B stays active.
    let (created_a, outcome_a) = session
        .graphs_mut()
        .create_graph_node_in_session(session_a, MULTI_NODE, 10.0, 20.0);
    assert!(created_a.is_success(), "{}", created_a.message);
    let node_a = outcome_a
        .unwrap()
        .created
        .into_iter()
        .find_map(|el| match el {
            GraphElementId::Node(id) => Some(id),
            _ => None,
        })
        .unwrap();

    assert_eq!(session.graphs().active_session_id(), Some(session_b));
    assert_eq!(
        session
            .graphs()
            .snapshot_for_session(session_a)
            .unwrap()
            .document
            .nodes
            .len(),
        1
    );
    assert!(
        session
            .graphs()
            .snapshot_for_session(session_b)
            .unwrap()
            .document
            .nodes
            .is_empty()
    );

    // Debug targets stay independent per session.
    let entity_a = Uuid::new_v4();
    let entity_b = Uuid::new_v4();
    assert!(
        session
            .graphs_mut()
            .set_debug_target_for_session(session_a, Some(&entity_a.to_string()))
            .is_success()
    );
    assert!(
        session
            .graphs_mut()
            .set_debug_target_for_session(session_b, Some(&entity_b.to_string()))
            .is_success()
    );
    assert_eq!(session.graphs().debug_target_for_session(session_a), Some(entity_a));
    assert_eq!(session.graphs().debug_target_for_session(session_b), Some(entity_b));

    // Switch active back to A and copy/paste across to B through shared clipboard.
    assert!(session.graphs_mut().set_active_session(session_a).is_success());
    assert_eq!(session.graphs().active_session_id(), Some(session_a));
    assert_eq!(session.graphs().graph_debug_target(), Some(entity_a));
    assert!(
        session
            .graphs_mut()
            .select_graph_element(Some(GraphElementId::Node(node_a)), false)
            .is_success()
    );
    assert!(session.graphs_mut().copy_graph_selection().is_success());

    assert!(session.graphs_mut().set_active_session(session_b).is_success());
    let (pasted, _) = session.graphs_mut().paste_graph_clipboard([40.0, 40.0]);
    assert!(pasted.is_success(), "{}", pasted.message);
    assert_eq!(
        session
            .graphs()
            .snapshot_for_session(session_b)
            .unwrap()
            .document
            .nodes
            .len(),
        1
    );

    // Embedding binds a window id to a session and clears on close.
    assert!(
        session
            .graphs_mut()
            .embed_session_in_window(session_b, "custom.graph.window")
            .is_success()
    );
    assert_eq!(
        session.graphs().embedded_session_for_window("custom.graph.window"),
        Some(session_b)
    );
    assert_eq!(session.graphs().active_session_id(), Some(session_b));

    // Closing session B leaves session A open, activates A, and clears the window binding.
    assert!(session.graphs_mut().close_session(session_b).is_success());
    assert_eq!(
        session.graphs().embedded_session_for_window("custom.graph.window"),
        None
    );
    assert_eq!(session.graphs().open_sessions().len(), 1);
    assert_eq!(session.graphs().active_session_id(), Some(session_a));
    assert!(session.graphs().snapshot_for_session(session_b).is_none());
    assert!(session.graphs().snapshot_for_session(session_a).is_some());
}

#[test]
fn project_reset_clears_sessions_and_dynamic_registries() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let project_a = temp.path().join("project-a");
    let project_b = temp.path().join("project-b");
    let (mut session, _) = EditorSession::create_project(&project_a, None).unwrap();
    let asset = write_graph_asset(&mut session, &project_a, "assets/graphs/only.acaciadata");

    session.graphs_mut().register_live_adapter(Arc::new(DummyLiveAdapter));
    session
        .graphs_mut()
        .register_node_preview_provider(Arc::new(DummyPreviewProvider));
    let (opened, session_id) = session.graphs_mut().open_graph_in_new_session(&asset);
    assert!(opened.is_success());
    assert!(session_id.is_some());
    assert!(session.graphs().has_live_adapter(MULTI_DOMAIN));
    assert!(session.graphs().node_preview_provider(MULTI_DOMAIN).is_some());

    let (_next, _) = EditorSession::create_project(&project_b, None).unwrap();
    session.replace_project(&project_b).unwrap();

    assert!(session.graphs().open_sessions().is_empty());
    assert_eq!(session.graphs().active_session_id(), None);
    assert!(!session.graphs().has_live_adapter(MULTI_DOMAIN));
    assert!(session.graphs().node_preview_provider(MULTI_DOMAIN).is_none());
}
