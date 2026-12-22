//! A project for authoring animation tasks in: their declarations, the assets
//! they reference, and the rows and lists a user reads and picks from.

use acacia_graph_editor::session::GraphEditing;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use acacia_animation3d::SlotReplacement;
use acacia_animation3d::clip_source::AnimationClipSource;
use acacia_animation3d::graph::authoring::AnimationGraphDescriptorKeys as AnimationKeys;
use acacia_animation3d::montage::{
    BlendParams, MontageDescriptor, MontageEventDescriptor, MontageInterruption, MontageSectionDescriptor,
    MontageSource,
};
use acacia_behavior::authoring::BehaviorGraphDescriptorKeys as Keys;
use acacia_core::AssetId;
use acacia_core::playback::PlaybackStop;
use acacia_core::{DiagnosticSeverity, VariableScope};
use acacia_curve::Ease;
use acacia_editor::session::{AssetCreation, EditorSession};
use acacia_graph::{
    GraphAssetValue, GraphDocument, GraphElementId, GraphSourceDocument, GraphValue, GraphVariable, NodeId,
    OpaqueTable, VariableId, descriptor,
};

use super::super::behavior_graphs::{enter, field, named, property_key, set_text, write_current_manifest};
use super::super::graph_schemas::{ANIMATION_EDITOR, BEHAVIOR_EDITOR, create, services};
use acacia_editor_host::editor_services::EditorServices;
use acacia_editor_host::editor_services::fixture::install_linked_editors;
use acacia_graph_editor::graph_projection::{GraphProjector, GraphPropertyProjection};

const PACKAGES: [&str; 3] = ["acacia-graph", "acacia-behavior", "acacia-animation3d"];
pub(super) const SET_FLOAT: &str = "acacia.behavior.task.game.set-float";
pub(super) const PLAY_MONTAGE: &str = "acacia.behavior.task.game.play-montage";
pub(super) const WAIT_TAG: &str = "acacia.behavior.task.game.wait-tag";
pub(super) const IMMEDIATELY: &str = "acacia.behavior.task_enum.Game.Completion.Immediately";
pub(super) const CONFLICT: &str = "behavior.task_claim_conflict";
pub(super) const DEPENDENCIES: &str = "Acacia.Editor.Assets.EditorAssets.GetDependencies";
const MANIFEST: &str = r#"{
  "leaves": [],
  "tasks": [{
    "id": "game.set-float", "fullName": "Game.SetFloat", "name": "Set Float",
    "category": "Animation", "tooltip": null,
    "fields": [
      {"name": "Target", "kind": "identifier", "identifierType": "Game.Target",
       "required": false, "default": 0},
      {"name": "Parameter", "kind": "string", "required": true,
       "choices": {"domain": "acacia.animation3d", "source": "parameters",
                   "from": ["Graph"], "filter": "float"}},
      {"name": "Value", "kind": "float", "required": false, "default": 0.0},
      {"name": "Graph", "kind": "assetRef",
       "assetType": "acacia.animation3d.animationgraph",
       "required": false, "default": null}
    ]
  }, {
    "id": "game.play-montage", "fullName": "Game.PlayMontage", "name": "Play Montage",
    "category": "Animation", "tooltip": null,
    "fields": [
      {"name": "Target", "kind": "identifier", "identifierType": "Game.Target",
       "required": false, "default": 0},
      {"name": "Montage", "kind": "assetRef", "assetType": "acacia.animation3d.montage",
       "required": false, "default": null,
       "claim": {"group": "montage", "with": ["Target"]}},
      {"name": "Key", "kind": "identifier", "identifierType": "Game.Key",
       "required": false, "default": 0,
       "claim": {"group": "playback-key", "heldWhile": "Completion",
                 "heldValue": "WhenFinished", "zeroIsFree": true}},
      {"name": "Completion", "kind": "choice", "enumType": "Game.Completion",
       "values": ["Immediately", "WhenFinished"],
       "required": false, "default": "WhenFinished"}
    ]
  }, {
    "id": "game.wait-tag", "fullName": "Game.WaitTag", "name": "Wait Tag",
    "category": "Animation", "tooltip": null,
    "fields": [
      {"name": "Tag", "kind": "string", "required": true,
       "choices": {"domain": "acacia.animation3d", "source": "tags",
                   "from": ["Graph", "Montage"]}},
      {"name": "Graph", "kind": "assetRef",
       "assetType": "acacia.animation3d.animationgraph",
       "required": false, "default": null},
      {"name": "Montage", "kind": "assetRef", "assetType": "acacia.animation3d.montage",
       "required": false, "default": null}
    ]
  }]
}"#;

/// A clip posing the output, without parameters; `variables` adds them.
const ANIMATION_GRAPH: &str = r#"type = "Graph"
schema = "{graph_schema}"
format_version = {graph_version}
graph_id = "11111111-1111-4111-8111-111111111111"
domain = "acacia.animation3d"
domain_version = {domain_version}

[settings."acacia.animation3d.property.skeleton"]
kind = "asset"

[settings."acacia.animation3d.property.skeleton".value]
asset = "STAND_IN"

[[nodes]]
id = "22222222-2222-4222-8222-222222222222"
kind = "acacia.animation3d.node.play_clip"
kind_version = {node_version}
position = [10.0, 20.0]

[nodes.properties."acacia.animation3d.property.clip"]
kind = "asset"

[nodes.properties."acacia.animation3d.property.clip".value]
asset = "STAND_IN"

[[nodes.ports]]
id = "33333333-3333-4333-8333-333333333333"
definition = "acacia.animation3d.port.play_clip.pose"
direction = "output"
data_type = "acacia.animation3d.type.pose"
capacity = "multi"
order = 0

[[nodes]]
id = "44444444-4444-4444-8444-444444444444"
kind = "acacia.animation3d.node.output"
kind_version = {node_version}
position = [300.0, 20.0]

[[nodes.ports]]
id = "55555555-5555-4555-8555-555555555555"
definition = "acacia.animation3d.port.output.input"
direction = "input"
data_type = "acacia.animation3d.type.pose"
capacity = "single"
order = 0

[[edges]]
id = "66666666-6666-4666-8666-666666666666"
kind = "acacia.animation3d.edge.pose"

[edges.from]
node = "22222222-2222-4222-8222-222222222222"
port = "33333333-3333-4333-8333-333333333333"

[edges.to]
node = "44444444-4444-4444-8444-444444444444"
port = "55555555-5555-4555-8555-555555555555"
"#;

/// A montage imports only with a clip it can measure its sections against.
const CLIP: &str = r#"type = "acacia.animation3d.animationclip3d"
schema = "acacia.animation_clip_3d"
duration = 1.0
sample_rate = 30.0

[[tracks]]
bone_index = 0

[tracks.translations]
interpolation = "Linear"

[[tracks.translations.keyframes]]
time = 0.0
value = [0.0, 0.0, 0.0]

[tracks.rotations]
interpolation = "Linear"

[[tracks.rotations.keyframes]]
time = 0.0
value = [0.0, 0.0, 0.0, 1.0]

[tracks.scales]
interpolation = "Linear"

[[tracks.scales.keyframes]]
time = 0.0
value = [1.0, 1.0, 1.0]
"#;

const CLIP_PATH: &str = "assets/swing.acaciadata";
pub(super) const GRAPH_PATH: &str = "assets/locomotion.acaciadata";
pub(super) const MONTAGE_PATH: &str = "assets/attack.acaciadata";

/// The Animation Graph compiler refuses a parameter without a default.
fn default_of(data_type: &str) -> GraphValue {
    if data_type == AnimationKeys::TYPE_BOOL {
        GraphValue::Bool(false)
    } else {
        GraphValue::F64(0.0)
    }
}

pub(super) fn write_animation_graph(root: &Path, stand_in: AssetId, variables: &[(&str, &str)]) {
    let text = ANIMATION_GRAPH
        .replace("STAND_IN", &stand_in.to_string())
        .replace("{graph_schema}", acacia_graph::GRAPH_SCHEMA)
        .replace("{graph_version}", &acacia_graph::GRAPH_FORMAT_VERSION.to_string())
        .replace("{node_version}", &acacia_graph::BUILTIN_NODE_KIND_VERSION.to_string())
        .replace(
            "{domain_version}",
            &acacia_animation3d::graph::authoring::ANIMATION_GRAPH_DOMAIN_VERSION.to_string(),
        );
    let mut graph = GraphSourceDocument::parse(text.as_bytes()).unwrap().into_graph();
    graph.variables = variables
        .iter()
        .enumerate()
        .map(|(order, (name, data_type))| GraphVariable {
            id: VariableId::new(),
            name: (*name).to_string(),
            data_type: descriptor(data_type).unwrap(),
            scope: VariableScope::Input,
            default_value: Some(default_of(data_type)),
            order: order as i32,
            extensions: OpaqueTable::new(),
        })
        .collect();
    std::fs::write(
        root.join(GRAPH_PATH),
        GraphSourceDocument::from_graph(graph).unwrap().source_bytes(),
    )
    .unwrap();
}

fn write_montage(root: &Path, clip: AssetId) {
    let blend = BlendParams {
        duration: 0.1,
        curve: Ease::Linear,
    };
    let montage = MontageSource::new(MontageDescriptor {
        slot: "UpperBody".to_string(),
        root_motion: false,
        blend_in: blend,
        blend_out: blend,
        blend_out_trigger: 0.1,
        interruption: MontageInterruption {
            replacement: SlotReplacement::Cut,
            on_owner_exit: PlaybackStop::Immediate,
        },
        sections: vec![MontageSectionDescriptor {
            name: "Swing".to_string(),
            clip: AnimationClipSource::from(clip),
            clip_start: 0.0,
            clip_end: 1.0,
            next_section: None,
            speed: 1.0,
            events: vec![MontageEventDescriptor {
                name: "hit".to_string(),
                start: 0.5,
                end: 0.5,
            }],
        }],
    });
    std::fs::write(root.join(MONTAGE_PATH), toml::to_string(&montage).unwrap()).unwrap();
}

fn asset_at(session: &EditorSession, path: &str) -> AssetId {
    session
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path.ends_with(path))
        .unwrap_or_else(|| panic!("the project holds {path}"))
        .id
        .parse()
        .unwrap()
}

/// A project holding an imported Animation Graph and a registered montage, the
/// editor open on it.
pub(super) struct Project {
    _temp: tempfile::TempDir,
    pub(super) root: PathBuf,
    pub(super) services: Rc<EditorServices>,
    pub(super) stand_in: AssetId,
    pub(super) graph: AssetId,
    pub(super) montage: AssetId,
}

impl Project {
    pub(super) fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("bindings-project");
        let services = services(&root, &PACKAGES);
        write_current_manifest(&root, MANIFEST);
        install_linked_editors(&services, &root, &[ANIMATION_EDITOR, BEHAVIOR_EDITOR]);
        let (stand_in, graph, montage) = {
            let mut session = services.session().borrow_mut();
            let created = session.create_and_select_asset(AssetCreation::Material);
            assert!(created.is_success(), "{}", created.message);
            let stand_in = asset_at(&session, "Material.acaciadata");
            write_animation_graph(
                &root,
                stand_in,
                &[
                    ("speed", AnimationKeys::TYPE_FLOAT),
                    ("grounded", AnimationKeys::TYPE_BOOL),
                    ("turn", AnimationKeys::TYPE_FLOAT),
                ],
            );
            let registered = session.register_asset(GRAPH_PATH);
            assert!(registered.is_success(), "{}", registered.message);
            let compiled = session.import_asset(GRAPH_PATH);
            assert!(compiled.is_success(), "{}", compiled.message);
            std::fs::write(root.join(CLIP_PATH), CLIP).unwrap();
            let registered = session.register_asset(CLIP_PATH);
            assert!(registered.is_success(), "{}", registered.message);
            let compiled = session.import_asset(CLIP_PATH);
            assert!(compiled.is_success(), "{}", compiled.message);
            write_montage(&root, asset_at(&session, CLIP_PATH));
            let registered = session.register_asset(MONTAGE_PATH);
            assert!(registered.is_success(), "{}", registered.message);
            (
                stand_in,
                asset_at(&session, GRAPH_PATH),
                asset_at(&session, MONTAGE_PATH),
            )
        };
        Self {
            _temp: temp,
            root,
            services,
            stand_in,
            graph,
            montage,
        }
    }
}

/// Stand the view in a `composite` of a new behavior graph's one state.
pub(super) fn open_tree(session: &mut EditorSession, composite: &str) {
    let created = session.create_and_select_asset(AssetCreation::Template {
        kind: "graph",
        template: Keys::TEMPLATE_STATE_MACHINE,
    });
    assert!(created.is_success(), "{}", created.message);
    let document = session.graphs().graph_snapshot().unwrap().document;
    enter(session, named(&document, "Idle").id);
    let tree = create(session, Keys::NODE_BT);
    set_text(session, tree.id, Keys::PROPERTY_NAME, "Tree");
    enter(session, tree.id);
    let composite = create(session, composite);
    enter(session, composite.id);
}

pub(super) fn row(session: &EditorSession, node: NodeId, property: &str) -> GraphPropertyProjection {
    let snapshot = session.graphs().graph_snapshot().unwrap();
    let selected = HashSet::from([GraphElementId::Node(node)]);
    GraphProjector::new(snapshot.schema.as_deref())
        .project(&snapshot.region_document(), &selected)
        .properties
        .into_iter()
        .find(|row| row.owner == node.value() && row.property == field(property))
        .unwrap_or_else(|| panic!("a row for {property}"))
}

pub(super) fn options(session: &EditorSession, node: NodeId, property: &str) -> Vec<String> {
    session
        .graphs()
        .graph_node_property_options(&node.to_string(), &field(property))
        .into_iter()
        .map(|option| option.value)
        .collect()
}

pub(super) fn pick(session: &mut EditorSession, node: NodeId, property: &str, value: &str) {
    let (picked, _) = session
        .graphs_mut()
        .set_graph_node_property_by_text(&node.to_string(), &field(property), value);
    assert!(picked.is_success(), "{}", picked.message);
}

pub(super) fn pick_asset(session: &mut EditorSession, node: NodeId, property: &str, asset: AssetId) {
    let (picked, _) = session.graphs_mut().set_graph_node_property(
        node,
        property_key(&field(property)),
        Some(GraphValue::Asset(GraphAssetValue { asset, expected: None })),
    );
    assert!(picked.is_success(), "{}", picked.message);
}

/// Every diagnostic of `code`, as where it stands and how bad it is.
pub(super) fn raised(
    session: &EditorSession,
    code: &str,
) -> Vec<(Option<GraphElementId>, Option<String>, DiagnosticSeverity)> {
    session
        .graphs()
        .graph_snapshot()
        .unwrap()
        .diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.code == code)
        .map(|diagnostic| {
            (
                diagnostic.element,
                diagnostic.property.as_ref().map(|property| property.key.to_string()),
                diagnostic.severity,
            )
        })
        .collect()
}

pub(super) fn on_row(
    node: NodeId,
    property: &str,
    severity: DiagnosticSeverity,
) -> Vec<(Option<GraphElementId>, Option<String>, DiagnosticSeverity)> {
    vec![(Some(GraphElementId::Node(node)), Some(field(property)), severity)]
}

pub(super) fn saved(path: &Path) -> GraphDocument {
    GraphSourceDocument::parse(&std::fs::read(path).unwrap())
        .unwrap()
        .into_graph()
}

pub(super) fn held(document: &GraphDocument, node: NodeId, property: &str) -> Option<GraphValue> {
    document
        .node(node)
        .unwrap()
        .properties
        .get(&property_key(&field(property)))
        .cloned()
}

pub(super) fn holds_bytes(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|window| window == needle)
}
