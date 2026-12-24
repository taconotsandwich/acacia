use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use acacia_core::{PortCapacity, PortDirection};
use acacia_editor::host::EditorHost;
use acacia_editor::play::{PlayError, PlayModeBackend, PlaySessionStart, PlayStepResult, PlayViewport};
use acacia_editor::session::{AssetCreation, EditorSession};
use acacia_editor_protocol::{EditorHostErrorKind, EditorHostRequest, EditorHostValue};
use acacia_graph::{
    EdgeId, GraphCapabilities, GraphDocument, GraphEdge, GraphEdgeLiveState, GraphEndpoint, GraphId, GraphLiveContext,
    GraphLiveReading, GraphLiveStatus, GraphLiveTargetReading, GraphNode, GraphNodeLiveState, GraphPort, GraphSchema,
    GraphTemplate, NodeId, PortId, STALE_GRAPH_MESSAGE, descriptor,
};
use acacia_graph_editor::live::{GRAPH_LIVE_ADAPTERS, GraphLiveAdapter};
use acacia_graph_editor::routes::api;
use acacia_graph_editor::session::GraphEditing;
use acacia_inspection::{
    GraphRevision, InspectionIdentity, InspectionRecord, InspectionReply, InspectionRequest, InspectionSnapshot,
    InspectionTransport, InspectionUnavailable, PlaySessionId,
};
use acacia_node::NodeFile;
use uuid::Uuid;

const LIVE_DOMAIN: &str = "test.editor.authored";
const LIVE_INSPECTION_DOMAIN: &str = "test.editor.live.runtime";
const LIVE_TEMPLATE: &str = "test.editor.authored.template.live";
pub(crate) const AUTHORED_REVISION: u64 = 7;

#[derive(serde::Serialize, serde::Deserialize)]
struct MockLivePayload {
    nodes: BTreeMap<NodeId, GraphNodeLiveState>,
    edges: BTreeMap<EdgeId, GraphEdgeLiveState>,
}

struct MockLiveAdapter;

impl GraphLiveAdapter for MockLiveAdapter {
    fn graph_domain(&self) -> &'static str {
        LIVE_DOMAIN
    }

    fn inspection_domain(&self) -> &'static str {
        LIVE_INSPECTION_DOMAIN
    }

    fn map_snapshot(
        &self,
        context: &GraphLiveContext<'_>,
        snapshot: &InspectionSnapshot,
    ) -> Result<GraphLiveReading, String> {
        let mut targets = Vec::new();
        for record in &snapshot.records {
            let Some(revision) = record.identity.graph_revision else {
                continue;
            };
            if revision.graph != context.asset_id.value() {
                continue;
            }
            let payload: MockLivePayload =
                serde_json::from_slice(&record.payload).map_err(|error| error.to_string())?;
            let stale = revision.revision != AUTHORED_REVISION;
            targets.push(GraphLiveTargetReading {
                entity: record.identity.entity,
                running_revision: Some(revision.revision),
                stale,
                nodes: payload.nodes,
                edges: payload.edges,
                diagnostic: None,
            });
        }
        Ok(GraphLiveReading {
            authored_revision: Some(AUTHORED_REVISION),
            targets,
        })
    }
}

#[linkme::distributed_slice(GRAPH_LIVE_ADAPTERS)]
static MOCK_LIVE_ADAPTER: &'static dyn GraphLiveAdapter = &MockLiveAdapter;

#[derive(Debug, Default)]
pub(crate) struct MockGameState {
    pub(crate) session: Option<PlaySessionId>,
    pub(crate) frame: u64,
    pub(crate) records: Vec<InspectionRecord>,
    pub(crate) captures: usize,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct MockPlayBackend(pub(crate) Arc<Mutex<MockGameState>>);

impl PlayModeBackend for MockPlayBackend {
    fn set_viewport(&mut self, _viewport: PlayViewport) -> Result<(), PlayError> {
        Ok(())
    }

    fn enter(&mut self, _start: PlaySessionStart<'_>) -> Result<PlayStepResult, PlayError> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).session = Some(PlaySessionId::fresh());
        Ok(PlayStepResult::default())
    }

    fn step(&mut self, _frames: u32) -> Result<PlayStepResult, PlayError> {
        let mut state = self.0.lock().unwrap_or_else(|e| e.into_inner());
        state.frame += 1;
        Ok(PlayStepResult::default())
    }

    fn exit(&mut self) -> Result<(), PlayError> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).session = None;
        Ok(())
    }

    fn snapshot(&self) -> Result<NodeFile, PlayError> {
        Err(PlayError::NotActive)
    }

    fn is_active(&self) -> bool {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).session.is_some()
    }

    fn scripts_loaded(&self) -> bool {
        false
    }

    fn inspection_session(&self) -> Option<PlaySessionId> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).session
    }

    fn inspect(&mut self, request: InspectionRequest) -> InspectionReply {
        let mut state = self.0.lock().unwrap_or_else(|e| e.into_inner());
        state.captures += 1;
        let session = state.session.ok_or(InspectionUnavailable::NoSession)?;
        if request.session != session {
            return Err(InspectionUnavailable::StaleSession {
                requested: request.session,
                answered_by: session,
            });
        }
        if request.domain != LIVE_INSPECTION_DOMAIN {
            return Err(InspectionUnavailable::UnknownDomain { domain: request.domain });
        }
        Ok(InspectionSnapshot {
            session,
            domain: request.domain,
            frame: state.frame,
            records: state.records.clone(),
        })
    }
}

struct MockRemoteTransport(Arc<Mutex<MockGameState>>);

impl InspectionTransport for MockRemoteTransport {
    fn session(&self) -> Option<PlaySessionId> {
        self.0.lock().unwrap().session
    }

    fn capture(&mut self, request: InspectionRequest) -> InspectionReply {
        MockPlayBackend(Arc::clone(&self.0)).inspect(request)
    }
}

fn live_schema() -> (GraphSchema, NodeId, EdgeId) {
    let mut document = GraphDocument::new(GraphId::new(), descriptor(LIVE_DOMAIN).unwrap(), 1);
    let node_a = GraphNode {
        id: NodeId::new(),
        kind: descriptor("test.editor.live.node.state").unwrap(),
        kind_version: 0,
        parent: None,
        order: None,
        position: [0.0, 0.0],
        authored_size: None,
        ports: vec![GraphPort {
            id: PortId::new(),
            definition: descriptor("test.editor.live.port.out").unwrap(),
            direction: PortDirection::Output,
            data_type: descriptor("test.editor.live.type.flow").unwrap(),
            capacity: PortCapacity::Multi,
            order: 0,
            default_value: None,
            extensions: BTreeMap::new(),
        }],
        properties: BTreeMap::new(),
        extensions: BTreeMap::new(),
    };
    let node_b = GraphNode {
        id: NodeId::new(),
        kind: descriptor("test.editor.live.node.state").unwrap(),
        kind_version: 0,
        parent: None,
        order: None,
        position: [260.0, 0.0],
        authored_size: None,
        ports: vec![GraphPort {
            id: PortId::new(),
            definition: descriptor("test.editor.live.port.in").unwrap(),
            direction: PortDirection::Input,
            data_type: descriptor("test.editor.live.type.flow").unwrap(),
            capacity: PortCapacity::Multi,
            order: 0,
            default_value: None,
            extensions: BTreeMap::new(),
        }],
        properties: BTreeMap::new(),
        extensions: BTreeMap::new(),
    };
    let edge = GraphEdge {
        id: EdgeId::new(),
        kind: descriptor("test.editor.live.edge.flow").unwrap(),
        from: GraphEndpoint {
            node: node_a.id,
            port: Some(node_a.ports[0].id),
        },
        to: GraphEndpoint {
            node: node_b.id,
            port: Some(node_b.ports[0].id),
        },
        order: None,
        properties: BTreeMap::new(),
        extensions: BTreeMap::new(),
    };
    let node_id = node_a.id;
    let edge_id = edge.id;
    document.nodes = vec![node_a, node_b];
    document.edges = vec![edge];

    let schema = GraphSchema {
        settings: Vec::new(),
        variable_types: Vec::new(),
        point_surfaces: Vec::new(),
        node_previews: Vec::new(),
        subgraphs: Vec::new(),
        domain: descriptor(LIVE_DOMAIN).unwrap(),
        version: 1,
        capabilities: GraphCapabilities::empty(),
        types: Vec::new(),
        edges: Vec::new(),
        nodes: Vec::new(),
        templates: vec![GraphTemplate {
            reference: descriptor(LIVE_TEMPLATE).unwrap(),
            display_name: "Live Test Graph".to_owned(),
            document,
            name_setting: None,
        }],
    };
    (schema, node_id, edge_id)
}

pub(crate) fn live_session() -> (tempfile::TempDir, EditorSession, MockPlayBackend, NodeId, EdgeId) {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("live-project");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let (schema, node_id, edge_id) = live_schema();
    session.graphs_mut().replace_graph_schemas(vec![schema], None);
    let backend = MockPlayBackend::default();
    session.new_world(Some("assets/worlds/live.acacia".to_owned()));
    session.install_play_backend(backend.clone()).unwrap();
    let created = session.create_and_select_asset(AssetCreation::Template {
        kind: "graph",
        template: LIVE_TEMPLATE,
    });
    assert!(created.is_success(), "{}", created.message);
    (temp, session, backend, node_id, edge_id)
}

pub(crate) fn record_for(
    entity: Uuid,
    asset: acacia_core::AssetId,
    revision: u64,
    nodes: BTreeMap<NodeId, GraphNodeLiveState>,
    edges: BTreeMap<EdgeId, GraphEdgeLiveState>,
) -> InspectionRecord {
    InspectionRecord {
        identity: InspectionIdentity {
            entity,
            graph_revision: Some(GraphRevision {
                graph: asset.value(),
                revision,
            }),
            execution: None,
            source_node: None,
        },
        payload: serde_json::to_vec(&MockLivePayload { nodes, edges }).unwrap(),
    }
}

#[test]
fn live_state_route_is_inactive_and_captures_nothing_outside_play() {
    let (_temp, mut session, backend, _, _) = live_session();
    let host = EditorHost::new();

    let response = host.dispatch(
        &mut session,
        EditorHostRequest::new(api::EDITOR_SESSION_GRAPH_LIVE_STATE),
    );
    assert!(response.is_success(), "{response:?}");
    let EditorHostValue::Object(fields) = response.value.unwrap() else {
        panic!("expected object");
    };
    assert_eq!(fields.get("active"), Some(&EditorHostValue::Bool(false)));
    assert_eq!(fields.get("target"), Some(&EditorHostValue::Null));
    assert_eq!(backend.0.lock().unwrap().captures, 0);
}

#[test]
fn live_state_prefers_hierarchy_selection_then_first_and_honors_pin() {
    let (_temp, mut session, backend, node_id, edge_id) = live_session();
    let asset = session.graphs().graph_snapshot().unwrap().asset_id;
    let host = EditorHost::new();

    let entity_a = session.create_node();
    let entity_b = session.create_node();
    assert!(entity_a.is_success() && entity_b.is_success());
    assert!(session.graphs_mut().open_graph_asset(&asset.to_string()).is_success());
    let mut entity_ids: Vec<Uuid> = session
        .snapshot()
        .nodes
        .iter()
        .filter_map(|node| node.id.parse::<Uuid>().ok())
        .collect();
    entity_ids.sort();
    assert!(entity_ids.len() >= 2);
    let first = entity_ids[0];
    let second = entity_ids[1];

    {
        let mut state = backend.0.lock().unwrap();
        state.frame = 5;
        state.records = vec![
            record_for(
                first,
                asset,
                AUTHORED_REVISION,
                BTreeMap::from([(
                    node_id,
                    GraphNodeLiveState {
                        status: GraphLiveStatus::Active,
                        progress: Some(0.25),
                        value: Some("first".to_owned()),
                        diagnostic: None,
                    },
                )]),
                BTreeMap::from([(
                    edge_id,
                    GraphEdgeLiveState {
                        active: true,
                        progress: Some(0.4),
                    },
                )]),
            ),
            record_for(
                second,
                asset,
                AUTHORED_REVISION,
                BTreeMap::from([(
                    node_id,
                    GraphNodeLiveState {
                        status: GraphLiveStatus::Succeeded,
                        progress: Some(1.0),
                        value: Some("second".to_owned()),
                        diagnostic: None,
                    },
                )]),
                BTreeMap::new(),
            ),
        ];
    }

    assert!(session.enter_play_mode().unwrap().is_success());
    assert!(session.clear_selection().is_success());

    let live = session.graphs_mut().graph_live_state();
    assert!(live.active);
    assert_eq!(live.frame, 5);
    assert_eq!(live.target, Some(first));
    assert_eq!(live.pinned_target, None);
    assert_eq!(live.targets.len(), 2);
    assert!(!live.stale);
    assert_eq!(live.nodes.get(&node_id).unwrap().status, GraphLiveStatus::Active);
    assert!(live.edges.get(&edge_id).unwrap().active);
    assert_eq!(backend.0.lock().unwrap().captures, 1);

    assert!(session.select_node(&second.to_string()).is_success());
    let live = session.graphs_mut().graph_live_state();
    assert_eq!(live.target, Some(second));
    assert_eq!(live.nodes.get(&node_id).unwrap().value.as_deref(), Some("second"));

    let pin = host.dispatch(
        &mut session,
        EditorHostRequest::new(api::EDITOR_SESSION_GRAPH_SET_DEBUG_TARGET)
            .with_argument("entity", EditorHostValue::String(first.to_string())),
    );
    assert!(pin.is_success(), "{pin:?}");
    let live_response = host.dispatch(
        &mut session,
        EditorHostRequest::new(api::EDITOR_SESSION_GRAPH_LIVE_STATE),
    );
    assert!(live_response.is_success(), "{live_response:?}");
    let EditorHostValue::Object(fields) = live_response.value.unwrap() else {
        panic!("expected object");
    };
    assert_eq!(fields.get("target"), Some(&EditorHostValue::String(first.to_string())));
    assert_eq!(
        fields.get("pinnedTarget"),
        Some(&EditorHostValue::String(first.to_string()))
    );

    let unpin = host.dispatch(
        &mut session,
        EditorHostRequest::new(api::EDITOR_SESSION_GRAPH_SET_DEBUG_TARGET)
            .with_argument("entity", EditorHostValue::Null),
    );
    assert!(unpin.is_success(), "{unpin:?}");
    let live = session.graphs_mut().graph_live_state();
    assert_eq!(live.target, Some(second));
    assert_eq!(live.pinned_target, None);

    let invalid = host.dispatch(
        &mut session,
        EditorHostRequest::new(api::EDITOR_SESSION_GRAPH_SET_DEBUG_TARGET)
            .with_argument("entity", EditorHostValue::String("not-a-uuid".to_owned())),
    );
    assert_eq!(invalid.error.unwrap().kind, EditorHostErrorKind::Validation);
}

#[test]
fn live_state_marks_stale_revision_and_clears_on_play_stop() {
    let (_temp, mut session, backend, node_id, _) = live_session();
    let asset = session.graphs().graph_snapshot().unwrap().asset_id;
    let entity = Uuid::new_v4();
    {
        let mut state = backend.0.lock().unwrap();
        state.frame = 9;
        state.records = vec![record_for(
            entity,
            asset,
            AUTHORED_REVISION + 1,
            BTreeMap::from([(
                node_id,
                GraphNodeLiveState {
                    status: GraphLiveStatus::Active,
                    progress: None,
                    value: None,
                    diagnostic: None,
                },
            )]),
            BTreeMap::new(),
        )];
    }

    assert!(session.enter_play_mode().unwrap().is_success());
    let live = session.graphs_mut().graph_live_state();
    assert!(live.active);
    assert!(live.stale);
    assert_eq!(live.running_revision, Some(AUTHORED_REVISION + 1));
    assert_eq!(live.authored_revision, Some(AUTHORED_REVISION));
    assert_eq!(live.diagnostic.as_deref(), Some(STALE_GRAPH_MESSAGE));

    assert!(session.exit_play_mode().unwrap().is_success());
    let captures_before = backend.0.lock().unwrap().captures;
    let stopped = session.graphs_mut().graph_live_state();
    assert!(!stopped.active);
    assert!(stopped.targets.is_empty());
    assert_eq!(backend.0.lock().unwrap().captures, captures_before);
}

#[test]
fn the_panel_shows_live_inspection_as_the_last_publish_found_it() {
    let (_temp, mut session, _, _, _) = live_session();
    let game = Arc::new(Mutex::new(MockGameState {
        session: Some(PlaySessionId::fresh()),
        frame: 1,
        records: Vec::new(),
        captures: 0,
    }));
    let live = |session: &EditorSession| {
        let snapshot = session.snapshot();
        let panel = snapshot
            .extensions
            .get::<acacia_graph_editor::snapshot::GraphPanelSnapshot>();
        panel.expect("the graph editor has a panel").live_inspection_active
    };
    assert!(!live(&session));

    session.connect_remote_inspection_transport("127.0.0.1:4242", MockRemoteTransport(Arc::clone(&game)));
    assert!(live(&session));

    game.lock().unwrap().session = None;
    assert!(live(&session), "no snapshot of one tick differs from another");
    session.publish_snapshot();
    assert!(!live(&session));
}

#[test]
fn live_state_works_identically_over_remote_inspection_transport() {
    let (_temp, mut session, _, node_id, _) = live_session();
    let asset = session.graphs().graph_snapshot().unwrap().asset_id;
    let entity = Uuid::new_v4();
    let remote = Arc::new(Mutex::new(MockGameState {
        session: Some(PlaySessionId::fresh()),
        frame: 42,
        records: vec![record_for(
            entity,
            asset,
            AUTHORED_REVISION,
            BTreeMap::from([(
                node_id,
                GraphNodeLiveState {
                    status: GraphLiveStatus::Failed,
                    progress: Some(0.5),
                    value: Some("remote".to_owned()),
                    diagnostic: Some("timed out".to_owned()),
                },
            )]),
            BTreeMap::new(),
        )],
        captures: 0,
    }));

    session.connect_remote_inspection_transport("127.0.0.1:4242", MockRemoteTransport(Arc::clone(&remote)));
    let live = session.graphs_mut().graph_live_state();
    assert!(live.active);
    assert_eq!(live.frame, 42);
    assert_eq!(live.target, Some(entity));
    let node = live.nodes.get(&node_id).unwrap();
    assert_eq!(node.status, GraphLiveStatus::Failed);
    assert_eq!(node.value.as_deref(), Some("remote"));
    assert_eq!(node.diagnostic.as_deref(), Some("timed out"));
}
