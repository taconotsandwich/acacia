//! End-to-end Play live-state tests through `EditorSession`, `EditorHost`,
//! `GRAPH_LIVE_ADAPTERS` (`acacia-animation3d-editor` and
//! `acacia-behavior-editor`), and `RuntimePlayBackend`.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::{Duration, Instant};

use acacia_animation3d::engine::{graph_revision, skeleton_new};
use acacia_animation3d::graph::authoring::{
    AnimationGraphDescriptorKeys as AnimKeys, animation_graph_domain, compile_authored_animation_graph,
};
use acacia_animation3d::skeleton::{BoneTransform, Skeleton3D};
use acacia_api_desc::{DescriptorKey, FieldId};
use acacia_asset::{
    AssetKey, ImportActionIdentity, ImportPrimaryInput, ImportRecord, ImportTarget, ImporterActionIdentity,
    ImporterImplementation, ImporterSettings, ManifestOutput, ProjectImportStore, hash_bytes,
};
use acacia_behavior::authoring::{
    BEHAVIOR_GRAPH_DOMAIN_VERSION, BehaviorGraphCompiler, BehaviorGraphDescriptorKeys as BehaviorKeys,
    BehaviorGraphSchema, BehaviorTaskCatalog, authored_revision, behavior_graph_domain,
};
use acacia_behavior::engine::behavior_graph_from_runtime_bytes;
use acacia_behavior::{
    BehaviorInstance, BehaviorOwner, BehaviorRuntimeSet, BehaviorVm, LayerStatus, LeafKind, LeafResult, VmYield,
};
use acacia_binary::value::Value;
use acacia_binary::{Table, binary_value};
use acacia_core::{Asset, AssetId, PortCapacity, PortDirection};
use acacia_ecs::World;
use acacia_editor::host::EditorHost;
use acacia_editor::session::EditorSession;
use acacia_editor_play::backend_contract::{minimal_node, minimal_world};
use acacia_editor_protocol::{EditorHostRequest, EditorHostValue};
use acacia_editor_runtime::{ControlledClock, RuntimePlayBackend};
use acacia_graph::{
    DescriptorRef, EdgeId, GraphAssetResolveError, GraphAssetResolver, GraphCompileContext, GraphCompiler,
    GraphDocument, GraphEdge, GraphEndpoint, GraphId, GraphListValue, GraphLiveStatus, GraphMapValue, GraphNode,
    GraphPort, GraphSchema, GraphSchemaProvider, GraphSourceDocument, GraphTargetProfile, GraphValue, NodeId, PortId,
    STALE_GRAPH_MESSAGE, descriptor,
};
use acacia_graph_editor::routes::api;
use acacia_graph_editor::session::GraphEditing;
use acacia_inspection::{
    InspectionProvider, InspectionProviderError, InspectionRecord, InspectionRequest, InspectionTransport,
};
use acacia_node::file::{NodeData, NodeFile};
use base64::Engine;
use glam::Mat4;
use uuid::Uuid;

use super::send_play_backend::SendRuntimePlayBackend;

const BRAIN_DRIVER_DOMAIN: &str = "fixture.graph_live.brain_driver";
const STEP_TIMEOUT: Duration = Duration::from_secs(30);

struct NoAssets;

impl GraphAssetResolver for NoAssets {
    fn resolve(
        &mut self,
        asset: AssetId,
        _expected: Option<&DescriptorRef>,
    ) -> Result<AssetId, GraphAssetResolveError> {
        Err(GraphAssetResolveError::Unresolved {
            asset,
            message: "fixture graph references no assets".to_owned(),
        })
    }
}

struct BrainDriver {
    entities: Vec<Uuid>,
    runtime_bytes: Vec<u8>,
}

impl InspectionProvider for BrainDriver {
    fn domain(&self) -> &str {
        BRAIN_DRIVER_DOMAIN
    }

    fn capture(&self, _world: &World, _query: &[u8]) -> Result<Vec<InspectionRecord>, InspectionProviderError> {
        Ok(Vec::new())
    }

    fn command(&self, world: &mut World, _command: &[u8]) -> Result<Vec<InspectionRecord>, InspectionProviderError> {
        for &entity_id in &self.entities {
            let entity = world
                .lookup_by_id(entity_id)
                .ok_or_else(|| InspectionProviderError::MissingState(format!("missing entity {entity_id}")))?;
            let graph = behavior_graph_from_runtime_bytes(&self.runtime_bytes)
                .map_err(|error| InspectionProviderError::MissingState(error.to_string()))?;
            let mut brains = BehaviorRuntimeSet::default();
            let instance = brains.insert(BehaviorInstance::new(
                BehaviorOwner::new(entity, 1, 1),
                BehaviorVm::new(graph),
            ));
            for _ in 0..2 {
                let mut brain = brains.get(instance).unwrap();
                let vm = brain.vm_mut();
                let mut yielded = vm.begin_tick(0.25).unwrap();
                loop {
                    yielded = match yielded {
                        VmYield::Complete(_) => break,
                        VmYield::Leaf(request) => vm
                            .submit(match request.kind {
                                LeafKind::Condition => LeafResult::Condition(false),
                                LeafKind::Action => LeafResult::Action,
                                LeafKind::Task => LeafResult::Task(LayerStatus::Running),
                            })
                            .unwrap(),
                        _ => vm.continue_event().unwrap(),
                    };
                }
            }
            world.add_component(entity, brains);
        }
        Ok(Vec::new())
    }
}

fn behavior_key(key: &str) -> DescriptorKey {
    descriptor(key).expect("valid behavior key").key
}

struct BehaviorAuthor {
    schema: GraphSchema,
    document: GraphDocument,
}

impl BehaviorAuthor {
    fn add(&mut self, kind: &str, parent: Option<NodeId>) -> NodeId {
        let parent = parent.map(|id| self.document.node(id).expect("parent exists"));
        let node = self
            .schema
            .node_kind(&behavior_key(kind))
            .expect("node kind declared")
            .instantiate([0.0, 0.0], parent)
            .expect("node instantiates");
        let id = node.id;
        self.document.nodes.push(node);
        id
    }

    fn set(&mut self, node: NodeId, property: &str, value: GraphValue) {
        self.document
            .nodes
            .iter_mut()
            .find(|candidate| candidate.id == node)
            .expect("node exists")
            .properties
            .insert(behavior_key(property), value);
    }

    fn named(&mut self, kind: &str, parent: NodeId, name: &str) -> NodeId {
        let node = self.add(kind, Some(parent));
        self.set(node, BehaviorKeys::PROPERTY_NAME, GraphValue::String(name.to_owned()));
        node
    }

    fn leaf(&mut self, kind: &str, parent: NodeId, leaf: &str, order: i32) -> NodeId {
        let node = self.add(kind, Some(parent));
        self.set(node, BehaviorKeys::PROPERTY_LEAF, GraphValue::String(leaf.to_owned()));
        self.document
            .nodes
            .iter_mut()
            .find(|candidate| candidate.id == node)
            .unwrap()
            .order = Some(order);
        node
    }

    fn run_state_machine(&mut self, parallel: NodeId, order: i32, name: &str, state: &str) -> (NodeId, NodeId) {
        let run = self.add(BehaviorKeys::NODE_RUN, Some(parallel));
        self.document
            .nodes
            .iter_mut()
            .find(|candidate| candidate.id == run)
            .unwrap()
            .order = Some(order);
        let machine = self.named(BehaviorKeys::NODE_FSM, run, name);
        let state_node = self.named(BehaviorKeys::NODE_STATE, machine, state);
        self.set(state_node, BehaviorKeys::PROPERTY_INITIAL, GraphValue::Bool(true));
        let tree = self.named(BehaviorKeys::NODE_BT, state_node, &format!("{state}Tree"));
        (state_node, tree)
    }
}

fn behavior_graph_fixture() -> (GraphDocument, NodeId, NodeId, NodeId, Vec<u8>) {
    let mut author = BehaviorAuthor {
        schema: BehaviorGraphSchema::new(BehaviorTaskCatalog::absent()).schema(),
        document: GraphDocument::new(GraphId::new(), behavior_graph_domain(), BEHAVIOR_GRAPH_DOMAIN_VERSION),
    };
    let root = author.add(BehaviorKeys::NODE_ROOT, None);
    let tree = author.named(BehaviorKeys::NODE_BT, root, "Root");
    let parallel = author.add(BehaviorKeys::NODE_PARALLEL, Some(tree));

    let (grounded, grounded_tree) = author.run_state_machine(parallel, 0, "Gameplay", "Grounded");
    let sequence = author.add(BehaviorKeys::NODE_SEQUENCE, Some(grounded_tree));
    author.leaf(BehaviorKeys::NODE_CONDITION, sequence, "Ready", 0);
    author.leaf(BehaviorKeys::NODE_TASK, sequence, "Strike", 1);

    let (locomotion, locomotion_tree) = author.run_state_machine(parallel, 1, "Body", "Locomotion");
    let walk = author.leaf(BehaviorKeys::NODE_TASK, locomotion_tree, "Walk", 0);

    let target = GraphTargetProfile::default();
    let mut resolver = NoAssets;
    let mut context = GraphCompileContext::new(&target, &mut resolver);
    let output = BehaviorGraphCompiler::new()
        .compile(&author.document, &mut context)
        .unwrap_or_else(|failure| panic!("behavior graph compiles: {:?}", failure.diagnostics));
    let Value::Table(fields) = binary_value::decode(&output.bytes).unwrap() else {
        panic!("expected table payload");
    };
    let Some(Value::String(encoded)) = fields.get("runtime_bytes_base64") else {
        panic!("expected runtime_bytes_base64");
    };
    let runtime_bytes = base64::engine::general_purpose::STANDARD.decode(encoded).unwrap();
    (author.document, grounded, locomotion, walk, runtime_bytes)
}

fn open_project_with_packages(packages: &[&str]) -> (tempfile::TempDir, std::path::PathBuf, EditorSession) {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("project");
    EditorSession::create_project(&root, None).unwrap();
    let (host, mut session) = acacia_editor_host::project_init::open_project(&root).unwrap();
    let enabled = packages
        .iter()
        .map(|pkg| EditorHostValue::String((*pkg).to_owned()))
        .collect();
    let pkg = host.dispatch(
        &mut session,
        EditorHostRequest::new("Acacia.Project.EnginePackages.SetEnabled")
            .with_argument("enabled", EditorHostValue::List(enabled)),
    );
    assert!(pkg.is_success(), "{pkg:?}");
    acacia_gpu_test_support::play_project_on_linked_gpu(&root);
    (temp, root, session)
}

fn write_and_open_graph(session: &mut EditorSession, root: &Path, rel: &str, document: &GraphDocument) -> AssetId {
    let source = GraphSourceDocument::from_graph(document.clone()).unwrap();
    let full = root.join(rel);
    std::fs::create_dir_all(full.parent().unwrap()).unwrap();
    std::fs::write(&full, source.source_bytes()).unwrap();
    let registered = session.register_asset(rel);
    assert!(registered.is_success(), "{registered:?}");
    let imported = session.import_asset(rel);
    assert!(imported.is_success(), "{imported:?}");
    let asset = session
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == rel)
        .unwrap()
        .id
        .clone();
    assert!(session.select_asset(&asset).is_success());
    session.graphs().graph_snapshot().unwrap().asset_id
}

fn component(key: &str, fields: &[(&str, Value)]) -> (String, Value) {
    let key = DescriptorKey::new(key).unwrap();
    let mut encoded = Table::new();
    for (field, value) in fields {
        encoded.insert(FieldId::from_component_field(&key, field).to_string(), value.clone());
    }
    let mut payload = Table::new();
    payload.insert(
        acacia_node::file::COMPONENT_FIELDS_FIELD.to_string(),
        Value::Table(encoded),
    );
    (key.descriptor_id().to_string(), Value::Table(payload))
}

fn animation_channel_graph() -> (GraphDocument, NodeId, NodeId, EdgeId) {
    let mut document = GraphDocument::new(GraphId::new(), animation_graph_domain(), 0);
    let idle = GraphNode {
        id: NodeId::new(),
        kind: descriptor(AnimKeys::NODE_REST_POSE).unwrap(),
        kind_version: 0,
        parent: None,
        order: None,
        position: [0.0, 0.0],
        authored_size: None,
        ports: vec![GraphPort {
            id: PortId::new(),
            definition: descriptor(AnimKeys::PORT_REST_POSE_POSE).unwrap(),
            direction: PortDirection::Output,
            data_type: descriptor(AnimKeys::TYPE_POSE).unwrap(),
            capacity: PortCapacity::Multi,
            order: 0,
            default_value: None,
            extensions: BTreeMap::new(),
        }],
        properties: BTreeMap::new(),
        extensions: BTreeMap::new(),
    };
    let jump = GraphNode {
        id: NodeId::new(),
        kind: descriptor(AnimKeys::NODE_REST_POSE).unwrap(),
        kind_version: 0,
        parent: None,
        order: None,
        position: [0.0, 140.0],
        authored_size: None,
        ports: vec![GraphPort {
            id: PortId::new(),
            definition: descriptor(AnimKeys::PORT_REST_POSE_POSE).unwrap(),
            direction: PortDirection::Output,
            data_type: descriptor(AnimKeys::TYPE_POSE).unwrap(),
            capacity: PortCapacity::Multi,
            order: 0,
            default_value: None,
            extensions: BTreeMap::new(),
        }],
        properties: BTreeMap::new(),
        extensions: BTreeMap::new(),
    };
    let channel = GraphNode {
        id: NodeId::new(),
        kind: descriptor(AnimKeys::NODE_PLAYBACK_CHANNEL).unwrap(),
        kind_version: 0,
        parent: None,
        order: None,
        position: [260.0, 60.0],
        authored_size: None,
        ports: vec![
            GraphPort {
                id: PortId::new(),
                definition: descriptor(AnimKeys::PORT_PLAYBACK_CHANNEL_STATES_POSE).unwrap(),
                direction: PortDirection::Input,
                data_type: descriptor(AnimKeys::TYPE_POSE).unwrap(),
                capacity: PortCapacity::Multi,
                order: 0,
                default_value: None,
                extensions: BTreeMap::new(),
            },
            GraphPort {
                id: PortId::new(),
                definition: descriptor(AnimKeys::PORT_PLAYBACK_CHANNEL_POSE).unwrap(),
                direction: PortDirection::Output,
                data_type: descriptor(AnimKeys::TYPE_POSE).unwrap(),
                capacity: PortCapacity::Multi,
                order: 1,
                default_value: None,
                extensions: BTreeMap::new(),
            },
        ],
        properties: BTreeMap::from([(
            descriptor(AnimKeys::PROPERTY_STATES).unwrap().key,
            GraphValue::List(GraphListValue {
                element_type: descriptor(AnimKeys::TYPE_STATE).unwrap(),
                values: vec![
                    GraphValue::Map(GraphMapValue {
                        value_type: descriptor(AnimKeys::TYPE_STATE).unwrap(),
                        values: BTreeMap::from([("name".to_owned(), GraphValue::String("Idle".to_owned()))]),
                    }),
                    GraphValue::Map(GraphMapValue {
                        value_type: descriptor(AnimKeys::TYPE_STATE).unwrap(),
                        values: BTreeMap::from([("name".to_owned(), GraphValue::String("Jump".to_owned()))]),
                    }),
                ],
            }),
        )]),
        extensions: BTreeMap::new(),
    };
    let output = GraphNode {
        id: NodeId::new(),
        kind: descriptor(AnimKeys::NODE_OUTPUT).unwrap(),
        kind_version: 0,
        parent: None,
        order: None,
        position: [520.0, 60.0],
        authored_size: None,
        ports: vec![GraphPort {
            id: PortId::new(),
            definition: descriptor(AnimKeys::PORT_OUTPUT_INPUT).unwrap(),
            direction: PortDirection::Input,
            data_type: descriptor(AnimKeys::TYPE_POSE).unwrap(),
            capacity: PortCapacity::Single,
            order: 0,
            default_value: None,
            extensions: BTreeMap::new(),
        }],
        properties: BTreeMap::new(),
        extensions: BTreeMap::new(),
    };
    let edge_idle = GraphEdge {
        id: EdgeId::new(),
        kind: descriptor(AnimKeys::EDGE_POSE).unwrap(),
        from: GraphEndpoint {
            node: idle.id,
            port: Some(idle.ports[0].id),
        },
        to: GraphEndpoint {
            node: channel.id,
            port: Some(channel.ports[0].id),
        },
        order: Some(0),
        properties: BTreeMap::new(),
        extensions: BTreeMap::new(),
    };
    let edge_jump = GraphEdge {
        id: EdgeId::new(),
        kind: descriptor(AnimKeys::EDGE_POSE).unwrap(),
        from: GraphEndpoint {
            node: jump.id,
            port: Some(jump.ports[0].id),
        },
        to: GraphEndpoint {
            node: channel.id,
            port: Some(channel.ports[0].id),
        },
        order: Some(1),
        properties: BTreeMap::new(),
        extensions: BTreeMap::new(),
    };
    let edge_out = GraphEdge {
        id: EdgeId::new(),
        kind: descriptor(AnimKeys::EDGE_POSE).unwrap(),
        from: GraphEndpoint {
            node: channel.id,
            port: Some(channel.ports[1].id),
        },
        to: GraphEndpoint {
            node: output.id,
            port: Some(output.ports[0].id),
        },
        order: None,
        properties: BTreeMap::new(),
        extensions: BTreeMap::new(),
    };
    let (idle_id, channel_id, edge_idle_id) = (idle.id, channel.id, edge_idle.id);
    document.nodes = vec![idle, jump, channel, output];
    document.edges = vec![edge_idle, edge_jump, edge_out];
    (document, idle_id, channel_id, edge_idle_id)
}

fn publish_skeleton(root: &Path, path: &str, bytes: Vec<u8>) -> AssetId {
    let target = ImportTarget::editor();
    let mut write = ProjectImportStore::begin_write(root).unwrap();
    let skeleton_id = write
        .registry_mut()
        .register_authored_source(path, Skeleton3D::TYPE_NAME)
        .unwrap();
    let savepoint = write.begin_savepoint().unwrap();
    let staged = savepoint.output_dir().join(format!("{skeleton_id}.bin"));
    std::fs::write(&staged, &bytes).unwrap();
    let prepared = savepoint.prepare(&[staged]).unwrap();
    let object_sha256 = prepared.outputs().next().unwrap().object_sha256().clone();
    write
        .manifest_mut(&target)
        .upsert(ImportRecord {
            action: ImportActionIdentity::new(
                ImportPrimaryInput::new(
                    skeleton_id,
                    AssetKey::project(path).unwrap(),
                    hash_bytes(b"graph-live-skeleton"),
                )
                .unwrap(),
                Vec::new(),
                Vec::new(),
                ImporterSettings::empty(),
                target.clone(),
                ImporterActionIdentity::new(
                    "test-fixture",
                    "1",
                    "1",
                    "acacia-graph-live-tests",
                    "acacia-test-engine",
                    ImporterImplementation::BuiltIn,
                )
                .unwrap(),
            )
            .unwrap(),
            outputs: vec![ManifestOutput {
                asset_id: skeleton_id,
                subasset: None,
                type_name: Skeleton3D::TYPE_NAME.to_owned(),
                object_sha256,
                dependencies: Vec::new(),
                references: Vec::new(),
            }],
        })
        .unwrap();
    write.publish_savepoint(prepared).unwrap();
    write.commit().unwrap();
    skeleton_id
}

#[test]
fn play_session_drives_behavior_graph_live_state_and_detects_stale_edits() {
    let (_temp, root, mut session) =
        open_project_with_packages(&["acacia-rendering2d", "acacia-graph", "acacia-behavior"]);
    let (document, grounded, locomotion, walk, runtime_bytes) = behavior_graph_fixture();
    let expected_revision = authored_revision(&document).unwrap();

    session.new_world(Some("assets/worlds/live.acacia".to_owned()));
    assert!(session.create_node().is_success());
    assert!(session.create_node().is_success());
    let mut entities: Vec<Uuid> = session
        .snapshot()
        .nodes
        .iter()
        .filter_map(|node| node.id.parse::<Uuid>().ok())
        .collect();
    entities.sort();
    assert!(entities.len() >= 2);
    let first = entities[0];
    let second = entities[1];

    let _asset = write_and_open_graph(&mut session, &root, "assets/graphs/brain.acaciadata", &document);
    let backend = SendRuntimePlayBackend::new(move || {
        RuntimePlayBackend::new(&["acacia-behavior", "acacia-graph", "acacia-rendering2d"]).with_inspection_provider(
            BrainDriver {
                entities: vec![first, second],
                runtime_bytes,
            },
        )
    });
    session.install_play_backend(backend).unwrap();
    assert!(session.enter_play_mode().unwrap().is_success());
    assert!(session.clear_selection().is_success());

    let inspection_session = session.active_inspection_session().unwrap();
    InspectionTransport::command(
        &mut session,
        InspectionRequest {
            session: inspection_session,
            domain: BRAIN_DRIVER_DOMAIN.to_owned(),
            query: Vec::new(),
        },
    )
    .unwrap();
    assert!(session.step_play_mode(1).unwrap().is_success());

    let host = EditorHost::new();
    let response = host.dispatch(
        &mut session,
        EditorHostRequest::new(api::EDITOR_SESSION_GRAPH_LIVE_STATE),
    );
    assert!(response.is_success(), "{response:?}");
    let EditorHostValue::Object(fields) = response.value.unwrap() else {
        panic!("expected live state object");
    };
    assert_eq!(fields.get("active"), Some(&EditorHostValue::Bool(true)));
    assert_eq!(fields.get("stale"), Some(&EditorHostValue::Bool(false)));
    assert_eq!(fields.get("target"), Some(&EditorHostValue::String(first.to_string())));

    let live = session.graphs_mut().graph_live_state();
    assert!(live.active);
    assert!(!live.stale);
    assert_eq!(live.targets.len(), 2);
    assert_eq!(live.target, Some(first));
    assert_eq!(live.authored_revision, Some(expected_revision));
    assert_eq!(live.running_revision, Some(expected_revision));
    assert_eq!(live.nodes.get(&grounded).unwrap().status, GraphLiveStatus::Active);
    assert_eq!(live.nodes.get(&locomotion).unwrap().status, GraphLiveStatus::Active);
    assert_eq!(live.nodes.get(&walk).unwrap().status, GraphLiveStatus::Active);

    let pin = host.dispatch(
        &mut session,
        EditorHostRequest::new(api::EDITOR_SESSION_GRAPH_SET_DEBUG_TARGET)
            .with_argument("entity", EditorHostValue::String(second.to_string())),
    );
    assert!(pin.is_success(), "{pin:?}");
    let pinned_live = session.graphs_mut().graph_live_state();
    assert_eq!(pinned_live.target, Some(second));
    assert_eq!(pinned_live.pinned_target, Some(second));

    let edit =
        session
            .graphs_mut()
            .set_graph_node_property_by_text(&walk.to_string(), BehaviorKeys::PROPERTY_LEAF, "Run");
    assert!(edit.0.is_success(), "{:?}", edit.0);
    let stale_live = session.graphs_mut().graph_live_state();
    assert!(stale_live.active);
    assert!(stale_live.stale);
    assert_eq!(stale_live.running_revision, Some(expected_revision));
    assert_ne!(stale_live.authored_revision, Some(expected_revision));
    assert_eq!(stale_live.diagnostic.as_deref(), Some(STALE_GRAPH_MESSAGE));

    assert!(session.exit_play_mode().unwrap().is_success());
    assert!(!session.graphs_mut().graph_live_state().active);
}

#[test]
fn play_session_drives_animation3d_graph_live_state_and_detects_stale_edits() {
    let (_temp, root, mut session) =
        open_project_with_packages(&["acacia-rendering2d", "acacia-graph", "acacia-animation3d"]);
    let (document, idle_id, channel_id, edge_idle_id) = animation_channel_graph();
    let compiled = compile_authored_animation_graph(&document).unwrap();
    let expected_revision = graph_revision(&compiled.graph).unwrap();
    let graph_asset_id = write_and_open_graph(&mut session, &root, "assets/graphs/walker.acaciadata", &document);
    let skeleton_id = publish_skeleton(
        &root,
        "assets/walker.skeleton",
        acacia_animation3d::asset_codec::encode(&skeleton_new(
            vec!["root".into()],
            vec![-1],
            vec![BoneTransform::IDENTITY],
            vec![Mat4::IDENTITY],
        ))
        .unwrap(),
    );

    let walker = Uuid::new_v4();
    let walker_components: Table = [
        component(
            "acacia.animation.SkeletonRef",
            &[("Skeleton", Value::String(skeleton_id.to_string()))],
        ),
        component(
            "acacia.animation.Animator3D",
            &[
                ("Graph", Value::String(graph_asset_id.to_string())),
                ("Speed", Value::Float(1.0)),
                ("LodLevel", Value::Integer(0)),
            ],
        ),
        component("acacia.animation.PoseOutput", &[("BoneCount", Value::Integer(1))]),
        component("acacia.animation.SkinningData", &[("BoneCount", Value::Integer(1))]),
    ]
    .into_iter()
    .collect();
    let world = NodeFile {
        nodes: vec![NodeData {
            id: walker,
            name: "Walker".into(),
            order: 0,
            dimension: Some("3d".into()),
            components: walker_components,
            ..minimal_node()
        }],
        ..minimal_world()
    };
    let world_path = root.join("assets/worlds/walker.acacia");
    std::fs::create_dir_all(world_path.parent().unwrap()).unwrap();
    acacia_node::save::write_node_file(&world_path, &world).unwrap();
    assert!(session.open_world("assets/worlds/walker.acacia").is_success());
    assert!(
        session
            .graphs_mut()
            .open_graph_asset(&graph_asset_id.to_string())
            .is_success()
    );

    let backend = SendRuntimePlayBackend::new(|| {
        let mut backend = RuntimePlayBackend::new(&["acacia-animation3d", "acacia-graph", "acacia-rendering2d"]);
        backend
            .set_controlled_clock(ControlledClock {
                frame_delta: 1.0 / 30.0,
                fixed_delta: None,
            })
            .unwrap();
        backend
    });
    session.install_play_backend(backend).unwrap();
    assert!(session.enter_play_mode().unwrap().is_success());

    let deadline = Instant::now() + STEP_TIMEOUT;
    let live = loop {
        assert!(session.step_play_mode(1).unwrap().is_success());
        let state = session.graphs_mut().graph_live_state();
        if state.target == Some(walker) && !state.nodes.is_empty() {
            break state;
        }
        assert!(
            Instant::now() < deadline,
            "animator never reported live graph state: {state:?}"
        );
    };

    assert!(live.active);
    assert!(!live.stale);
    assert_eq!(live.target, Some(walker));
    assert_eq!(live.running_revision, Some(expected_revision));
    assert_eq!(live.authored_revision, Some(expected_revision));
    assert_eq!(live.nodes.get(&idle_id).unwrap().status, GraphLiveStatus::Active);
    assert_eq!(live.nodes.get(&channel_id).unwrap().status, GraphLiveStatus::Active);
    assert!(live.edges.get(&edge_idle_id).unwrap().active);

    let host = EditorHost::new();
    let response = host.dispatch(
        &mut session,
        EditorHostRequest::new(api::EDITOR_SESSION_GRAPH_LIVE_STATE),
    );
    assert!(response.is_success(), "{response:?}");

    let edit = session.graphs_mut().apply_graph_commands(
        "Rename animation state",
        vec![acacia_graph::GraphCommand::SetNodeProperty {
            node: channel_id,
            property: descriptor(AnimKeys::PROPERTY_STATES).unwrap().key,
            value: Some(GraphValue::List(GraphListValue {
                element_type: descriptor(AnimKeys::TYPE_STATE).unwrap(),
                values: vec![
                    GraphValue::Map(GraphMapValue {
                        value_type: descriptor(AnimKeys::TYPE_STATE).unwrap(),
                        values: BTreeMap::from([("name".to_owned(), GraphValue::String("Idle".to_owned()))]),
                    }),
                    GraphValue::Map(GraphMapValue {
                        value_type: descriptor(AnimKeys::TYPE_STATE).unwrap(),
                        values: BTreeMap::from([("name".to_owned(), GraphValue::String("Sprint".to_owned()))]),
                    }),
                ],
            })),
        }],
    );
    assert!(edit.0.is_success(), "{:?}", edit.0);
    let stale_live = session.graphs_mut().graph_live_state();
    assert!(stale_live.active);
    assert!(stale_live.stale);
    assert_eq!(stale_live.running_revision, Some(expected_revision));
    assert_ne!(stale_live.authored_revision, Some(expected_revision));
    assert_eq!(stale_live.diagnostic.as_deref(), Some(STALE_GRAPH_MESSAGE));

    assert!(session.exit_play_mode().unwrap().is_success());
    assert!(!session.graphs_mut().graph_live_state().active);
}
