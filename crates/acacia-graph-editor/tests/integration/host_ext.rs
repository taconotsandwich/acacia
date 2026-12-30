use std::collections::BTreeMap;
use std::sync::Arc;

use acacia_core::AssetId;
use acacia_editor::host::EditorHost;
use acacia_editor::session::EditorSession;
use acacia_editor_protocol::{EditorHostErrorKind, EditorHostRequest, EditorHostValue};
use acacia_graph::{
    DynamicPortPolicy, GraphActionError, GraphActionOutcome, GraphCapabilities, GraphCommand, GraphContextAction,
    GraphContextTarget, GraphDocument, GraphId, GraphLiveContext, GraphLiveReading, GraphLiveStatus,
    GraphLiveTargetReading, GraphNodeLiveState, GraphNodePreviewAnswer, GraphNodePreviewMode, GraphNodePreviewPayload,
    GraphNodePreviewProvider, GraphNodePreviewRequest, GraphNodePreviewSpec, GraphSchema, GraphSchemaProvider,
    GraphSessionId, GraphSourceDocument, GraphTemplate, GraphValue, NodeCapabilities, NodeKindDescriptor,
    VariableTypeDescriptor, descriptor,
};
use acacia_graph_editor::live::DynamicGraphLiveAdapter;
use acacia_graph_editor::routes::api;
use acacia_graph_editor::session::GraphEditing;
use acacia_inspection::InspectionSnapshot;
use uuid::Uuid;

use super::live::{AUTHORED_REVISION, MockPlayBackend, record_for};

const EXT_DOMAIN: &str = "test.editor.authored";
const EXT_NODE: &str = "test.editor.authored.node.sample";
const EXT_FLOAT: &str = "test.editor.authored.type.float";
const EXT_TEMPLATE: &str = "test.editor.authored.template.blank";

fn ext_node_kind(key: &str, title: &str) -> NodeKindDescriptor {
    NodeKindDescriptor {
        reference: descriptor(key).unwrap(),
        version: 0,
        title: title.to_string(),
        category: "Ext".to_string(),
        icon: None,
        search_terms: vec!["sample".to_string()],
        documentation: None,
        ports: Vec::new(),
        properties: Vec::new(),
        capabilities: NodeCapabilities::SELECTABLE | NodeCapabilities::MOVABLE | NodeCapabilities::DELETABLE,
        dynamic_ports: DynamicPortPolicy::None,
        semantic_parents: Vec::new(),
        view_key: None,
        instance_kind: None,
        ordered_children: false,
    }
}

fn ext_schema() -> GraphSchema {
    let template_doc = GraphDocument::new(GraphId::new(), descriptor(EXT_DOMAIN).unwrap(), 0);
    GraphSchema {
        domain: descriptor(EXT_DOMAIN).unwrap(),
        version: 0,
        capabilities: GraphCapabilities::VARIABLES | GraphCapabilities::SUBGRAPH_INTERFACE,
        types: Vec::new(),
        edges: Vec::new(),
        nodes: vec![ext_node_kind(EXT_NODE, "Sample")],
        templates: vec![GraphTemplate {
            reference: descriptor(EXT_TEMPLATE).unwrap(),
            display_name: "Ext Blank".to_string(),
            document: template_doc,
            name_setting: None,
        }],
        settings: Vec::new(),
        variable_types: vec![VariableTypeDescriptor {
            data_type: descriptor(EXT_FLOAT).unwrap(),
            display_name: "Float".to_string(),
            default_value: Some(GraphValue::F64(1.0)),
        }],
        point_surfaces: Vec::new(),
        node_previews: vec![GraphNodePreviewSpec {
            node_kind: descriptor(EXT_NODE).unwrap(),
            mode: GraphNodePreviewMode::Texture2D,
        }],
        subgraphs: Vec::new(),
    }
}

struct ExtSchemaProvider {
    open_target_asset: Option<AssetId>,
}

impl GraphSchemaProvider for ExtSchemaProvider {
    fn schema(&self) -> GraphSchema {
        ext_schema()
    }

    fn context_actions(&self, _graph: &GraphDocument, target: &GraphContextTarget) -> Vec<GraphContextAction> {
        match target {
            GraphContextTarget::Canvas { .. } => vec![GraphContextAction {
                id: "ext.add_and_reveal".to_string(),
                label: "Add Sample".to_string(),
                category: Some("Ext".to_string()),
                shortcut: Some("Ctrl+Shift+A".to_string()),
                enabled: true,
            }],
            GraphContextTarget::Node(_) => vec![GraphContextAction {
                id: "ext.open_linked".to_string(),
                label: "Open Linked Graph".to_string(),
                category: Some("Subgraph".to_string()),
                shortcut: None,
                enabled: self.open_target_asset.is_some(),
            }],
            _ => Vec::new(),
        }
    }

    fn execute_context_action(
        &self,
        graph: &GraphDocument,
        action_id: &str,
        target: &GraphContextTarget,
    ) -> Result<GraphActionOutcome, GraphActionError> {
        match (action_id, target) {
            ("ext.add_and_reveal", GraphContextTarget::Canvas { position }) => {
                let node = ext_node_kind(EXT_NODE, "Sample").instantiate(*position, None).unwrap();
                let node_id = node.id;
                Ok(GraphActionOutcome::new()
                    .with_command(GraphCommand::CreateNode { node })
                    .with_reveal_node(graph.id, node_id)
                    .with_message("Added and revealed sample node"))
            }
            ("ext.open_linked", GraphContextTarget::Node(_)) => {
                let Some(asset_id) = self.open_target_asset else {
                    return Err(GraphActionError::Unsupported {
                        reason: "no linked asset configured".to_string(),
                    });
                };
                Ok(GraphActionOutcome::new()
                    .with_open_asset(asset_id)
                    .with_message("Opened linked graph"))
            }
            _ => Err(GraphActionError::UnknownAction {
                id: action_id.to_owned(),
            }),
        }
    }

    fn search_entries(&self, _graph: &GraphDocument, query: &str) -> Vec<NodeKindDescriptor> {
        if query.eq_ignore_ascii_case("dynamic") || query.is_empty() {
            vec![ext_node_kind("test.editor.authored.node.dynamic", "Dynamic Entry")]
        } else {
            Vec::new()
        }
    }
}

struct ExtPreviewProvider;

impl GraphNodePreviewProvider for ExtPreviewProvider {
    fn graph_domain(&self) -> &str {
        EXT_DOMAIN
    }

    fn preview(&self, request: &GraphNodePreviewRequest) -> GraphNodePreviewAnswer {
        GraphNodePreviewAnswer {
            node: request.node,
            payload: GraphNodePreviewPayload::Rgba8 {
                width: 1,
                height: 1,
                pixels: vec![12, 34, 56, 255],
            },
        }
    }
}

struct DynamicExtLiveAdapter;

impl DynamicGraphLiveAdapter for DynamicExtLiveAdapter {
    fn graph_domain(&self) -> &str {
        EXT_DOMAIN
    }

    fn inspection_domain(&self) -> &str {
        "test.editor.live.runtime"
    }

    fn map_snapshot(
        &self,
        context: &GraphLiveContext<'_>,
        snapshot: &InspectionSnapshot,
    ) -> Result<GraphLiveReading, String> {
        let mut targets = Vec::new();
        for record in &snapshot.records {
            if record
                .identity
                .graph_revision
                .is_none_or(|revision| revision.graph != context.asset_id.value())
            {
                continue;
            }
            let mut nodes = BTreeMap::new();
            if let Some(first_node) = context.document.nodes.first() {
                nodes.insert(
                    first_node.id,
                    GraphNodeLiveState {
                        status: GraphLiveStatus::Active,
                        progress: Some(0.5),
                        value: Some("dynamic-adapter".to_string()),
                        diagnostic: None,
                    },
                );
            }
            targets.push(GraphLiveTargetReading {
                entity: record.identity.entity,
                running_revision: Some(AUTHORED_REVISION),
                stale: false,
                nodes,
                edges: BTreeMap::new(),
                diagnostic: None,
            });
        }
        Ok(GraphLiveReading {
            authored_revision: Some(AUTHORED_REVISION),
            targets,
        })
    }
}

fn object_field<'a>(value: &'a EditorHostValue, key: &str) -> &'a EditorHostValue {
    let EditorHostValue::Object(map) = value else {
        panic!("expected object, got {value:?}");
    };
    map.get(key)
        .unwrap_or_else(|| panic!("missing field '{key}' in {map:?}"))
}

fn create_graph_file(session: &mut EditorSession, project_dir: &std::path::Path, rel_path: &str) -> String {
    let file = project_dir.join(rel_path);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let doc = GraphDocument::new(GraphId::new(), descriptor(EXT_DOMAIN).unwrap(), 0);
    let source = GraphSourceDocument::from_graph(doc).unwrap();
    std::fs::write(&file, source.source_bytes()).unwrap();
    assert!(session.refresh_assets().is_success());
    session
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == rel_path)
        .unwrap()
        .id
        .clone()
}

#[test]
fn multi_session_routes_open_list_activate_edit_and_close_independently() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("route-multi");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    session
        .graphs_mut()
        .register_graph_schema_provider(Arc::new(ExtSchemaProvider {
            open_target_asset: None,
        }));
    let host = EditorHost::new();

    let created = host.dispatch(
        &mut session,
        EditorHostRequest::new(api::EDITOR_SESSION_GRAPH_CREATE_FROM_TEMPLATE)
            .with_argument("template", EXT_TEMPLATE.into())
            .with_argument("name", "First".into()),
    );
    assert!(created.is_success(), "{created:?}");
    let created_val = created.value.unwrap();
    let session_a = object_field(&created_val, "sessionId").as_str().unwrap().to_owned();
    assert!(session_a.parse::<GraphSessionId>().is_ok());

    let asset_b = create_graph_file(&mut session, &project_dir, "assets/graphs/second.acaciadata");
    let opened_b = host.dispatch(
        &mut session,
        EditorHostRequest::new(api::EDITOR_SESSION_GRAPH_OPEN_NEW).with_argument("asset", asset_b.clone().into()),
    );
    assert!(opened_b.is_success(), "{opened_b:?}");
    let session_b = object_field(opened_b.value.as_ref().unwrap(), "sessionId")
        .as_str()
        .unwrap()
        .to_owned();
    assert_ne!(session_a, session_b);

    let listed = host.dispatch(
        &mut session,
        EditorHostRequest::new(api::EDITOR_SESSION_GRAPH_LIST_SESSIONS),
    );
    assert!(listed.is_success(), "{listed:?}");
    let listed_val = listed.value.unwrap();
    assert_eq!(
        object_field(&listed_val, "activeSessionId").as_str(),
        Some(session_b.as_str())
    );
    let EditorHostValue::List(items) = object_field(&listed_val, "sessions") else {
        panic!("expected list");
    };
    assert_eq!(items.len(), 2);

    // Create a node specifically inside session_a while session_b stays active.
    let created_node = host.dispatch(
        &mut session,
        EditorHostRequest::new(api::EDITOR_SESSION_GRAPH_CREATE_NODE)
            .with_argument("kind", EXT_NODE.into())
            .with_argument(
                "position",
                EditorHostValue::List(vec![EditorHostValue::F64(12.0), EditorHostValue::F64(24.0)]),
            )
            .with_argument("session", session_a.clone().into()),
    );
    assert!(created_node.is_success(), "{created_node:?}");

    let snap_a = host.dispatch(
        &mut session,
        EditorHostRequest::new(api::EDITOR_SESSION_GRAPH_SNAPSHOT).with_argument("session", session_a.clone().into()),
    );
    assert!(snap_a.is_success(), "{snap_a:?}");
    let doc_a = object_field(snap_a.value.as_ref().unwrap(), "document");
    let EditorHostValue::List(nodes_a) = object_field(doc_a, "nodes") else {
        panic!("expected nodes list");
    };
    assert_eq!(nodes_a.len(), 1);

    let snap_b = host.dispatch(&mut session, EditorHostRequest::new(api::EDITOR_SESSION_GRAPH_SNAPSHOT));
    assert!(snap_b.is_success(), "{snap_b:?}");
    let doc_b = object_field(snap_b.value.as_ref().unwrap(), "document");
    let EditorHostValue::List(nodes_b) = object_field(doc_b, "nodes") else {
        panic!("expected nodes list");
    };
    assert!(nodes_b.is_empty());

    // Switch active session to A and close B explicitly.
    let activated = host.dispatch(
        &mut session,
        EditorHostRequest::new(api::EDITOR_SESSION_GRAPH_SET_ACTIVE_SESSION)
            .with_argument("session", session_a.clone().into()),
    );
    assert!(activated.is_success(), "{activated:?}");
    assert_eq!(
        object_field(activated.value.as_ref().unwrap(), "sessionId").as_str(),
        Some(session_a.as_str())
    );

    // Embed session A into a custom window id via the EmbedInWindow route.
    let embedded = host.dispatch(
        &mut session,
        EditorHostRequest::new(api::EDITOR_SESSION_GRAPH_EMBED_IN_WINDOW)
            .with_argument("session", session_a.clone().into())
            .with_argument("window", "ext.shader.window".into()),
    );
    assert!(embedded.is_success(), "{embedded:?}");
    assert_eq!(
        object_field(embedded.value.as_ref().unwrap(), "sessionId").as_str(),
        Some(session_a.as_str())
    );
    assert_eq!(
        session.graphs().embedded_session_for_window("ext.shader.window"),
        Some(session_a.parse::<GraphSessionId>().unwrap())
    );

    let closed_b = host.dispatch(
        &mut session,
        EditorHostRequest::new(api::EDITOR_SESSION_GRAPH_CLOSE).with_argument("session", session_b.clone().into()),
    );
    assert!(closed_b.is_success(), "{closed_b:?}");

    let missing_b = host.dispatch(
        &mut session,
        EditorHostRequest::new(api::EDITOR_SESSION_GRAPH_SNAPSHOT).with_argument("session", session_b.into()),
    );
    assert_eq!(missing_b.error.unwrap().kind, EditorHostErrorKind::State);
}

#[test]
fn blackboard_variable_routes_commit_atomically_and_undo_cleanly() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("route-vars");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    session
        .graphs_mut()
        .register_graph_schema_provider(Arc::new(ExtSchemaProvider {
            open_target_asset: None,
        }));
    let host = EditorHost::new();

    let asset = create_graph_file(&mut session, &project_dir, "assets/graphs/vars.acaciadata");
    let opened = host.dispatch(
        &mut session,
        EditorHostRequest::new(api::EDITOR_SESSION_GRAPH_OPEN).with_argument("asset", asset.into()),
    );
    assert!(opened.is_success(), "{opened:?}");
    let session_id = object_field(opened.value.as_ref().unwrap(), "sessionId")
        .as_str()
        .unwrap()
        .to_owned();

    let added = host.dispatch(
        &mut session,
        EditorHostRequest::new(api::EDITOR_SESSION_GRAPH_ADD_VARIABLE)
            .with_argument("dataType", EXT_FLOAT.into())
            .with_argument("name", "Speed".into())
            .with_argument("defaultValue", "2.5".into())
            .with_argument("session", session_id.clone().into()),
    );
    assert!(added.is_success(), "{added:?}");
    let var_id = session.graphs().graph_snapshot().unwrap().document.variables[0]
        .id
        .to_string();
    assert_eq!(
        session.graphs().graph_snapshot().unwrap().document.variables[0].name,
        "Speed"
    );
    assert_eq!(
        session.graphs().graph_snapshot().unwrap().document.variables[0].default_value,
        Some(GraphValue::F64(2.5))
    );

    let renamed = host.dispatch(
        &mut session,
        EditorHostRequest::new(api::EDITOR_SESSION_GRAPH_RENAME_VARIABLE)
            .with_argument("variable", var_id.clone().into())
            .with_argument("name", "Velocity".into())
            .with_argument("session", session_id.clone().into()),
    );
    assert!(renamed.is_success(), "{renamed:?}");
    assert_eq!(
        session.graphs().graph_snapshot().unwrap().document.variables[0].name,
        "Velocity"
    );

    let set_default = host.dispatch(
        &mut session,
        EditorHostRequest::new(api::EDITOR_SESSION_GRAPH_SET_VARIABLE_DEFAULT)
            .with_argument("variable", var_id.clone().into())
            .with_argument("value", "7.25".into())
            .with_argument("session", session_id.clone().into()),
    );
    assert!(set_default.is_success(), "{set_default:?}");
    assert_eq!(
        session.graphs().graph_snapshot().unwrap().document.variables[0].default_value,
        Some(GraphValue::F64(7.25))
    );

    let cleared_default = host.dispatch(
        &mut session,
        EditorHostRequest::new(api::EDITOR_SESSION_GRAPH_SET_VARIABLE_DEFAULT)
            .with_argument("variable", var_id.clone().into())
            .with_argument("value", EditorHostValue::Null)
            .with_argument("session", session_id.clone().into()),
    );
    assert!(cleared_default.is_success(), "{cleared_default:?}");
    assert_eq!(
        session.graphs().graph_snapshot().unwrap().document.variables[0].default_value,
        None
    );

    let removed = host.dispatch(
        &mut session,
        EditorHostRequest::new(api::EDITOR_SESSION_GRAPH_REMOVE_VARIABLE)
            .with_argument("variable", var_id.into())
            .with_argument("session", session_id.into()),
    );
    assert!(removed.is_success(), "{removed:?}");
    assert!(session.graphs().graph_snapshot().unwrap().document.variables.is_empty());

    // Undo restores the variable, then its default, then its prior default, then its name.
    assert!(session.undo().is_success());
    assert_eq!(session.graphs().graph_snapshot().unwrap().document.variables.len(), 1);
    assert!(session.undo().is_success());
    assert_eq!(
        session.graphs().graph_snapshot().unwrap().document.variables[0].default_value,
        Some(GraphValue::F64(7.25))
    );
    assert!(session.redo().is_success());
    assert_eq!(
        session.graphs().graph_snapshot().unwrap().document.variables[0].default_value,
        None
    );
}

#[test]
fn context_actions_search_entries_node_previews_and_dynamic_live_adapter_routes_work() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("route-ext");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let host = EditorHost::new();

    let linked_asset = create_graph_file(&mut session, &project_dir, "assets/graphs/linked.acaciadata");
    let main_asset = create_graph_file(&mut session, &project_dir, "assets/graphs/main.acaciadata");

    session
        .graphs_mut()
        .register_graph_schema_provider(Arc::new(ExtSchemaProvider {
            open_target_asset: Some(linked_asset.parse().unwrap()),
        }));
    let opened = host.dispatch(
        &mut session,
        EditorHostRequest::new(api::EDITOR_SESSION_GRAPH_OPEN).with_argument("asset", main_asset.into()),
    );
    assert!(opened.is_success(), "{opened:?}");

    // 1. SearchEntries returns dynamic domain entries.
    let search = host.dispatch(
        &mut session,
        EditorHostRequest::new(api::EDITOR_SESSION_GRAPH_SEARCH_ENTRIES).with_argument("query", "dynamic".into()),
    );
    assert!(search.is_success(), "{search:?}");
    let EditorHostValue::List(entries) = search.value.unwrap() else {
        panic!("expected search entries list");
    };
    assert_eq!(entries.len(), 1);
    assert_eq!(object_field(&entries[0], "title").as_str(), Some("Dynamic Entry"));

    // 2. ContextActions + ExecuteContextAction applies commands, reveals node, returns message.
    let canvas_target = EditorHostValue::from_json(
        serde_json::to_value(GraphContextTarget::Canvas { position: [50.0, 60.0] }).unwrap(),
    );
    let actions = host.dispatch(
        &mut session,
        EditorHostRequest::new(api::EDITOR_SESSION_GRAPH_CONTEXT_ACTIONS)
            .with_argument("target", canvas_target.clone()),
    );
    assert!(actions.is_success(), "{actions:?}");
    let EditorHostValue::List(action_list) = actions.value.unwrap() else {
        panic!("expected action list");
    };
    assert_eq!(action_list.len(), 1);
    assert_eq!(object_field(&action_list[0], "id").as_str(), Some("ext.add_and_reveal"));

    let executed = host.dispatch(
        &mut session,
        EditorHostRequest::new(api::EDITOR_SESSION_GRAPH_EXECUTE_CONTEXT_ACTION)
            .with_argument("action", "ext.add_and_reveal".into())
            .with_argument("target", canvas_target),
    );
    assert!(executed.is_success(), "{executed:?}");
    let exec_val = executed.value.unwrap();
    assert_eq!(
        object_field(&exec_val, "message").as_str(),
        Some("Added and revealed sample node")
    );
    assert!(matches!(object_field(&exec_val, "edit"), EditorHostValue::Object(_)));
    assert!(matches!(
        object_field(&exec_val, "revealNode"),
        EditorHostValue::Object(_)
    ));
    let snapshot = session.graphs().graph_snapshot().unwrap();
    assert_eq!(snapshot.document.nodes.len(), 1);
    let created_node_id = snapshot.document.nodes[0].id;

    // 3. NodePreviews returns Unavailable before provider registration, and Rgba8 after.
    let unavailable = host.dispatch(
        &mut session,
        EditorHostRequest::new(api::EDITOR_SESSION_GRAPH_NODE_PREVIEWS),
    );
    assert!(unavailable.is_success(), "{unavailable:?}");
    let EditorHostValue::List(unavail_list) = unavailable.value.unwrap() else {
        panic!("expected preview list");
    };
    assert_eq!(unavail_list.len(), 1);
    assert_eq!(
        object_field(object_field(&unavail_list[0], "payload"), "kind").as_str(),
        Some("unavailable")
    );

    session
        .graphs_mut()
        .register_node_preview_provider(Arc::new(ExtPreviewProvider));
    let previews = host.dispatch(
        &mut session,
        EditorHostRequest::new(api::EDITOR_SESSION_GRAPH_NODE_PREVIEWS),
    );
    assert!(previews.is_success(), "{previews:?}");
    let EditorHostValue::List(preview_list) = previews.value.unwrap() else {
        panic!("expected preview list");
    };
    assert_eq!(preview_list.len(), 1);
    let payload = object_field(&preview_list[0], "payload");
    assert_eq!(object_field(payload, "kind").as_str(), Some("rgba8"));
    assert_eq!(object_field(payload, "width").as_u64(), Some(1));
    assert_eq!(object_field(payload, "height").as_u64(), Some(1));

    // 4. Dynamic live adapter overrides static GRAPH_LIVE_ADAPTERS entry for EXT_DOMAIN.
    let backend = MockPlayBackend::default();
    let entity = Uuid::new_v4();
    let main_asset_id = session.graphs().graph_snapshot().unwrap().asset_id;
    session.new_world(Some("assets/worlds/ext.acacia".to_owned()));
    session.install_play_backend(backend.clone()).unwrap();
    {
        let mut state = backend.0.lock().unwrap();
        state.frame = 11;
        state.records = vec![record_for(
            entity,
            main_asset_id,
            AUTHORED_REVISION,
            BTreeMap::new(),
            BTreeMap::new(),
        )];
    }
    assert!(session.enter_play_mode().unwrap().is_success());

    // Static MockLiveAdapter handles EXT_DOMAIN with empty node overlays.
    let live_static = session.graphs_mut().graph_live_state();
    assert!(live_static.active);
    assert!(live_static.nodes.is_empty());

    // Registering a dynamic adapter overrides the static adapter for EXT_DOMAIN.
    session
        .graphs_mut()
        .register_live_adapter(Arc::new(DynamicExtLiveAdapter));
    let live_dynamic = session.graphs_mut().graph_live_state();
    assert!(live_dynamic.active);
    assert_eq!(
        live_dynamic.nodes.get(&created_node_id).unwrap().value.as_deref(),
        Some("dynamic-adapter")
    );

    // Removing the dynamic adapter restores fallback to static GRAPH_LIVE_ADAPTERS.
    assert!(session.graphs_mut().remove_live_adapter(EXT_DOMAIN).is_some());
    let live_fallback = session.graphs_mut().graph_live_state();
    assert!(live_fallback.active);
    assert!(live_fallback.nodes.is_empty());

    // 5. ExecuteContextAction with open_asset opens the linked graph asset.
    let node_target =
        EditorHostValue::from_json(serde_json::to_value(GraphContextTarget::Node(created_node_id)).unwrap());
    let opened_linked = host.dispatch(
        &mut session,
        EditorHostRequest::new(api::EDITOR_SESSION_GRAPH_EXECUTE_CONTEXT_ACTION)
            .with_argument("action", "ext.open_linked".into())
            .with_argument("target", node_target),
    );
    assert!(opened_linked.is_success(), "{opened_linked:?}");
    assert_eq!(
        session.graphs().graph_snapshot().unwrap().asset_id.to_string(),
        linked_asset
    );
}

#[test]
fn register_graph_schema_provider_refuses_invalid_schema() {
    crate::initialize_editor_registry();
    let mut session = EditorSession::new();

    struct InvalidPortTypeProvider;
    impl GraphSchemaProvider for InvalidPortTypeProvider {
        fn schema(&self) -> GraphSchema {
            let mut schema = ext_schema();
            schema.nodes[0].ports.push(acacia_graph::PortDescriptor {
                reference: descriptor("test.editor.authored.port.bad").unwrap(),
                display_name: "Bad".to_string(),
                direction: acacia_core::PortDirection::Input,
                data_type: descriptor("test.editor.authored.type.undeclared").unwrap(),
                capacity: acacia_core::PortCapacity::Single,
                order: 0,
                orientation: acacia_graph::PortOrientation::Horizontal,
                default_value: None,
                flags: acacia_graph::PortFlags::empty(),
            });
            schema
        }
    }

    let result = session
        .graphs_mut()
        .register_graph_schema_provider(Arc::new(InvalidPortTypeProvider));
    assert!(
        !result.is_success(),
        "register_graph_schema_provider must refuse a schema with an undeclared port type"
    );
    assert!(
        session.graphs().graph_templates().is_empty(),
        "invalid schema must not be installed"
    );
}

#[test]
fn install_graph_extensions_validates_schemas_and_refuses_domains_without_compiler() {
    use acacia_editor_host::editor_services::{EditorServiceInputs, EditorServices};
    use acacia_editor_host::managed_editor::fixture::{build_fixture_assembly, managed_editor_dir};
    use acacia_editor_host::managed_editor::{
        CoreClrDeclarationProducer, DeclarationProducer, ExtensionProvider, LoadedEditorDeclarations,
    };

    let _turn = crate::managed_editor_turn();
    crate::initialize_editor_registry();
    let fixture = tempfile::tempdir().unwrap();
    let source = r#"
using Acacia.Editor.Graphs;
using Acacia.Engine;

[GraphSchema("acme.uncompilable")]
public sealed class UncompilableSchemaProvider : GraphSchemaProvider
{
    public override GraphSchema Schema() =>
        new()
        {
            Domain = "acme.uncompilable",
            Version = 0,
            Capabilities = GraphCapabilities.Variables,
            Templates =
            [
                new GraphTemplate
                {
                    Reference = "acme.uncompilable.template.blank",
                    DisplayName = "Uncompilable Blank",
                    Document = new GraphDocument(GraphId.New(), "acme.uncompilable", 0),
                },
            ],
        };
}

[GraphLiveAdapter("acme.uncompilable")]
public sealed class UncompilableLiveAdapter : GraphLiveAdapter
{
    public override string GraphDomain => "acme.uncompilable";
    public override string InspectionDomain => "acme.uncompilable.live";
    public override GraphLiveReading MapSnapshot(GraphLiveContext context, GraphLiveSnapshot snapshot) => new();
}

[GraphNodePreviewProvider("acme.uncompilable")]
public sealed class UncompilablePreviewProvider : GraphNodePreviewProvider
{
    public override string GraphDomain => "acme.uncompilable";
    public override GraphNodePreviewAnswer Preview(GraphNodePreviewRequest request) =>
        new() { Node = request.Node, Payload = new GraphNodePreviewPayload.Pending() };
}

[GraphSchema("test.editor.authored")]
public sealed class UndeclaredPortTypeSchemaProvider : GraphSchemaProvider
{
    public override GraphSchema Schema() =>
        new()
        {
            Domain = "test.editor.authored",
            Version = 0,
            Nodes =
            [
                new NodeKindDescriptor
                {
                    Reference = "test.editor.authored.node.bad",
                    Version = 0,
                    Title = "Bad",
                    Category = "Test",
                    Capabilities = NodeCapabilities.Selectable,
                    Ports =
                    [
                        new PortDescriptor
                        {
                            Reference = "test.editor.authored.port.in",
                            DisplayName = "In",
                            Direction = PortDirection.Input,
                            DataType = "test.editor.authored.type.missing",
                            Capacity = PortCapacity.Single,
                            Order = 0,
                            Orientation = PortOrientation.Horizontal,
                        },
                    ],
                },
            ],
            Templates =
            [
                new GraphTemplate
                {
                    Reference = "test.editor.authored.template.bad",
                    DisplayName = "Bad Blank",
                    Document = new GraphDocument(GraphId.New(), "test.editor.authored", 0),
                },
            ],
        };
}

[GraphSchema("test.editor.graph")]
public sealed class ValidCompiledSchemaProvider : GraphSchemaProvider
{
    public override GraphSchema Schema() =>
        new()
        {
            Domain = "test.editor.graph",
            Version = 0,
            Types = [new GraphTypeDescriptor { Reference = "test.editor.graph.type.float", DisplayName = "Float" }],
            Edges =
            [
                new EdgeKindDescriptor
                {
                    Reference = "test.editor.graph.edge.data",
                    DisplayName = "Data",
                    PortTypes = ["test.editor.graph.type.float"],
                },
            ],
            Nodes =
            [
                new NodeKindDescriptor
                {
                    Reference = "test.editor.graph.node.ok",
                    Version = 0,
                    Title = "Ok",
                    Category = "Test",
                    Capabilities = NodeCapabilities.Selectable,
                    Ports =
                    [
                        new PortDescriptor
                        {
                            Reference = "test.editor.graph.port.out",
                            DisplayName = "Out",
                            Direction = PortDirection.Output,
                            DataType = "test.editor.graph.type.float",
                            Capacity = PortCapacity.Multi,
                            Order = 0,
                            Orientation = PortOrientation.Horizontal,
                        },
                    ],
                },
            ],
            Templates =
            [
                new GraphTemplate
                {
                    Reference = "test.editor.graph.template.blank",
                    DisplayName = "Compiled Blank",
                    Document = new GraphDocument(GraphId.New(), "test.editor.graph", 0),
                },
            ],
        };
}
"#;
    let assembly = build_fixture_assembly(&managed_editor_dir(), fixture.path(), &[("GraphFixture.cs", source)]);
    let (_, logs) = acacia_console::LogCollector::channel();
    let services = std::rc::Rc::new(
        EditorServices::new(EditorServiceInputs {
            session: std::rc::Rc::new(std::cell::RefCell::new(EditorSession::new())),
            managed_editor: Default::default(),
            dock: acacia_editor::dock::controller::DockState::new(),
            world_views: None,
            logs,
        })
        .unwrap(),
    );
    {
        let _host = services.extension_scope();
        let document = CoreClrDeclarationProducer
            .startup_declarations(Some(&assembly), None, &[], &|_| Ok(()))
            .unwrap();
        services
            .install_extensions(LoadedEditorDeclarations::from_provider(
                document,
                ExtensionProvider::CoreClr,
            ))
            .unwrap();
    }

    let session = services.session().borrow();
    let templates: Vec<String> = session
        .graphs()
        .graph_templates()
        .into_iter()
        .map(|template| template.key)
        .collect();
    assert_eq!(
        templates,
        vec!["test.editor.graph.template.blank".to_string()],
        "only the valid schema with a registered compiler must be installed"
    );
    assert!(
        !session.graphs().has_live_adapter("acme.uncompilable"),
        "live adapter for uncompilable domain must not be installed"
    );
    assert!(
        !session.graphs().has_node_preview_provider("acme.uncompilable"),
        "preview provider for uncompilable domain must not be installed"
    );
    let console: Vec<String> = session
        .snapshot()
        .console_entries
        .iter()
        .map(|entry| entry.message.clone())
        .collect();
    assert!(
        console
            .iter()
            .any(|msg| msg.contains("acme.uncompilable") && msg.to_ascii_lowercase().contains("compiler")),
        "expected compiler refusal message for acme.uncompilable in Console: {console:?}"
    );
    assert!(
        console
            .iter()
            .any(|msg| msg.contains("test.editor.authored") && msg.contains("test.editor.authored.type.missing")),
        "expected acacia-graph port type validation failure in Console: {console:?}"
    );
    drop(session);
    services.shutdown_with_host();
}
