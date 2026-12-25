//! What the skeletal milestone authors: its character, graphs, montages and world, through the
//! session commands the panels issue.

use acacia_graph_editor::session::GraphEditing;
use std::path::{Path, PathBuf};

use acacia_animation_core::SlotReplacement;
use acacia_animation3d::clip::AnimationClip3D;
use acacia_animation3d::graph::authoring::AnimationGraphDescriptorKeys as AnimationKeys;
use acacia_animation3d::montage::{BlendParams, MontageInterruption};
use acacia_animation3d::skeleton::Skeleton3D;
use acacia_animation3d_editor::montage_authoring::MontageEdit;
use acacia_animation3d_editor::session::{MontageEditing, PosePreviewing};
use acacia_behavior::authoring::BehaviorGraphDescriptorKeys as Keys;
use acacia_core::playback::PlaybackStop;
use acacia_core::{Asset, AssetId};
use acacia_curve::Ease;
use acacia_editor::session::{
    AssetCreation, EditorCommandResult, EditorCommandStatus, EditorSession, WorldAssetTarget,
};
use acacia_graph::{GraphNode, GraphValue, NodeId};
use serde_json::{Value, json};

use super::super::behavior_graphs::{connect, enter, errors, imported, named, property_key, set_text};
use super::super::graph_schemas::create;
use super::SLOT;
use crate::rig;

const CHARACTER: &str = "assets/models/hero.gltf";
const WORLD: &str = "assets/worlds/hero.acacia";
const ANIMATOR: &str = "acacia.animation.Animator3D";
const SPEED: &str = "speed";
/// What the character can do. Each clip holds the rig's joint at a height of its own, so what a
/// blend shows is plain in the numbers, and is long enough that nothing ends here by running out.
const CLIPS: [(&str, f32); 4] = [("idle", 1.0), ("walk", 3.0), ("strike", 10.0), ("flinch", 20.0)];
const CLIP_SECONDS: f32 = 600.0;

pub(super) const BRAIN: &str = r#"using Acacia.Engine;
using Acacia.Engine.Animation;
using Acacia.Engine.Animation3D;
using Acacia.Engine.Behavior;
using Acacia.Engine.Input;

public enum Gait
{
    Stroll = 3,
    March = 7,
}

public sealed partial class HeroBrain : AgentBrain, IAwake
{
    public AssetRef<BehaviorGraphAsset> Behavior;
    public AssetRef<AnimationGraph3DAsset> Locomotion;
    public AssetRef<Montage3DAsset> StrikeMontage;
    public AssetRef<Montage3DAsset> FlinchMontage;
    public Gait Pace = Gait.Stroll;

    private AssetHandle<AnimationGraph3DAsset> _locomotion;
    private AnimationFloat _speed;
    private AssetHandle<Montage3DAsset> _strike;
    private AssetHandle<Montage3DAsset> _flinch;
    private bool _struck;
    private bool _flinched;

    public void Awake()
    {
        Graph = Behavior;
        _locomotion = Assets.Load(Locomotion);
        _speed = _locomotion.Asset.Float("speed");
        _strike = Assets.Load(StrikeMontage);
        _flinch = Assets.Load(FlinchMontage);
    }

    [Condition]
    public bool AttackPressed() => Keyboard.Current.IsPressed(Key.KeyJ);

    [Condition]
    public bool HitPressed() => Keyboard.Current.IsPressed(Key.KeyK);

    [Task]
    public LayerStatus Walk()
    {
        float pace = Pace == Gait.March ? 0.5f : 0.25f;
        Animator3D.Of(Entity).Set(_speed, Keyboard.Current.IsPressed(Key.KeyW) ? pace : 0f);
        return LayerStatus.Running;
    }

    [Task]
    public LayerStatus Strike() => PlayOnce(_strike, ref _struck);

    [Task]
    public LayerStatus Flinch() => PlayOnce(_flinch, ref _flinched);

    private LayerStatus PlayOnce(AssetHandle<Montage3DAsset> montage, ref bool played)
    {
        if (!played && montage.IsLoaded)
        {
            Animator3D.Of(Entity).PlayMontage(montage);
            played = true;
        }
        return LayerStatus.Running;
    }
}
"#;

fn done<T>((result, _): (EditorCommandResult, T)) {
    assert!(result.is_success(), "{}", result.message);
}

/// The generated rig, with its one clip replaced by one for each thing the character does.
fn write_character(directory: &Path) -> PathBuf {
    let path = rig::write_rig(directory, "hero", 1.0);
    let mut gltf: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    let reach = gltf["animations"][0].clone();
    let animations: Vec<Value> = CLIPS
        .iter()
        .map(|(name, height)| {
            let span = [0.0f32, CLIP_SECONDS, 0.0, *height, 0.0, 0.0, *height, 0.0];
            let bytes: Vec<u8> = span.iter().flat_map(|value| value.to_le_bytes()).collect();
            let uri = format!("{name}.bin");
            std::fs::write(directory.join(&uri), &bytes).unwrap();
            let length = |gltf: &Value, list: &str| gltf[list].as_array().unwrap().len();
            let buffer = length(&gltf, "buffers");
            let view = length(&gltf, "bufferViews");
            let accessor = length(&gltf, "accessors");
            let mut push = |list: &str, value: Value| {
                gltf[list].as_array_mut().unwrap().push(value);
            };
            push("buffers", json!({"uri": uri, "byteLength": bytes.len()}));
            push(
                "bufferViews",
                json!({"buffer": buffer, "byteOffset": 0, "byteLength": 8}),
            );
            push(
                "bufferViews",
                json!({"buffer": buffer, "byteOffset": 8, "byteLength": 24}),
            );
            push(
                "accessors",
                json!({"bufferView": view, "componentType": 5126, "count": 2, "type": "SCALAR",
                       "min": [0.0], "max": [CLIP_SECONDS]}),
            );
            push(
                "accessors",
                json!({"bufferView": view + 1, "componentType": 5126, "count": 2, "type": "VEC3"}),
            );
            let mut animation = reach.clone();
            animation["name"] = json!(name);
            animation["samplers"][0]["input"] = json!(accessor);
            animation["samplers"][0]["output"] = json!(accessor + 1);
            animation
        })
        .collect();
    gltf["animations"] = Value::Array(animations);
    std::fs::write(&path, serde_json::to_vec_pretty(&gltf).unwrap()).unwrap();
    path
}

pub(super) struct Character {
    pub(super) model: String,
    pub(super) skeleton: AssetId,
    pub(super) idle: AssetId,
    pub(super) walk: AssetId,
    pub(super) strike: AssetId,
    pub(super) flinch: AssetId,
}

/// The file imported as the Project panel imports it, with what it made read from its rows.
pub(super) fn import_character(session: &mut EditorSession, project: &Path) -> Character {
    let models = project.join("assets/models");
    std::fs::create_dir_all(&models).unwrap();
    write_character(&models);
    let import = session.import_asset(CHARACTER);
    assert!(import.is_success(), "{}", import.message);

    let assets = session.snapshot().assets;
    let shown = || {
        let rows = assets.iter();
        rows.map(|asset| format!("{} {}", asset.kind, asset.path))
            .collect::<Vec<_>>()
    };
    let at = |path: String| {
        assets
            .iter()
            .find(|asset| asset.path == path)
            .unwrap_or_else(|| panic!("no asset at {path} in {:#?}", shown()))
    };
    let of_kind = |kind: &str| {
        let prefix = format!("{CHARACTER}#");
        assets
            .iter()
            .filter(|asset| asset.kind == kind && asset.path.starts_with(&prefix))
            .collect::<Vec<_>>()
    };
    let clip = |index: usize| -> AssetId {
        let path = format!("{CHARACTER}#animation/{index}.acaciadata");
        let asset = at(path);
        assert_eq!(asset.kind, AnimationClip3D::TYPE_NAME);
        asset.id.parse().unwrap()
    };
    let [skeleton] = of_kind(Skeleton3D::TYPE_NAME)[..] else {
        panic!("one skeleton in {:#?}", shown());
    };
    assert_eq!(of_kind(AnimationClip3D::TYPE_NAME).len(), CLIPS.len());
    // Its node asset is what placing the model in a world makes.
    at(format!("{CHARACTER}#node.acacia"));
    Character {
        model: at(CHARACTER.to_string()).id.clone(),
        skeleton: skeleton.id.parse().unwrap(),
        idle: clip(0),
        walk: clip(1),
        strike: clip(2),
        flinch: clip(3),
    }
}

fn port(node: &GraphNode, key: &str) -> String {
    let ports = node.ports.iter();
    let mut held = ports.filter(|port| port.definition.key.as_str() == key);
    held.next().unwrap().id.to_string()
}

pub(super) struct Locomotion {
    pub(super) graph: AssetId,
    pub(super) blend: NodeId,
}

/// The rest pose template, made into a one-dimensional blend from idle to walk under a montage
/// slot, on a parameter of the graph.
pub(super) fn author_locomotion(session: &mut EditorSession, character: &Character) -> Locomotion {
    let created = session.create_and_select_asset(AssetCreation::Template {
        kind: "graph",
        template: AnimationKeys::TEMPLATE_REST_POSE,
    });
    assert!(created.is_success(), "{}", created.message);
    done(session.graphs_mut().set_graph_setting_by_text(
        AnimationKeys::PROPERTY_SKELETON,
        None,
        &character.skeleton.to_string(),
    ));
    done(session.graphs_mut().create_graph_variable(AnimationKeys::TYPE_FLOAT));
    let document = session.graphs().graph_snapshot().unwrap().document;
    let speed = document.variables.last().unwrap().id.to_string();
    done(session.graphs_mut().rename_graph_variable(&speed, SPEED));

    let blend = create(session, AnimationKeys::NODE_BLEND_SPACE_1D);
    let blend_id = blend.id.to_string();
    done(
        session
            .graphs_mut()
            .set_graph_node_property_by_text(&blend_id, AnimationKeys::PROPERTY_PARAM, &speed),
    );
    for (index, (position, clip)) in [("0", character.idle), ("1", character.walk)].into_iter().enumerate() {
        done(session.graphs_mut().add_graph_node_list_element_with(
            &blend_id,
            AnimationKeys::PROPERTY_ENTRIES,
            "position",
            position,
        ));
        done(session.graphs_mut().set_graph_node_list_element_by_text(
            &blend_id,
            AnimationKeys::PROPERTY_ENTRIES,
            index,
            &["clip"],
            None,
            &clip.to_string(),
        ));
    }
    let slot = create(session, AnimationKeys::NODE_MONTAGE_SLOT);
    done(session.graphs_mut().set_graph_node_property_by_text(
        &slot.id.to_string(),
        AnimationKeys::PROPERTY_SLOT_NAME,
        SLOT,
    ));

    let document = session.graphs().graph_snapshot().unwrap().document;
    let output = document
        .nodes
        .iter()
        .find(|node| node.kind.key.as_str() == AnimationKeys::NODE_OUTPUT)
        .unwrap();
    done(
        session
            .graphs_mut()
            .disconnect_graph_edge(&document.edges[0].id.to_string()),
    );
    done(session.graphs_mut().connect_graph_ports(
        &port(&blend, AnimationKeys::PORT_BLEND_SPACE_1D_POSE),
        &port(&slot, AnimationKeys::PORT_MONTAGE_SLOT_SOURCE),
    ));
    done(session.graphs_mut().connect_graph_ports(
        &port(&slot, AnimationKeys::PORT_MONTAGE_SLOT_POSE),
        &port(output, AnimationKeys::PORT_OUTPUT_INPUT),
    ));
    assert_eq!(errors(session), Vec::<String>::new());
    imported(session);
    Locomotion {
        graph: session.graphs().graph_snapshot().unwrap().asset_id,
        blend: blend.id,
    }
}

/// The joint in the authored graph's own preview, with `speed` given.
pub(super) fn joint_height(session: &mut EditorSession, speed: &str) -> f32 {
    let set = session.set_pose_parameter(SPEED, speed);
    assert!(set.is_success(), "{}", set.message);
    session.advance_pose_preview(0.1);
    let preview = session.pose_preview_snapshot().unwrap();
    preview.frame.unwrap().model_matrices[1][13]
}

fn linear(duration: f32) -> BlendParams {
    BlendParams {
        duration,
        curve: Ease::Linear,
    }
}

pub(super) fn author_montage(
    session: &mut EditorSession,
    name: &str,
    clip: AssetId,
    blend_in: f32,
    blend_out: f32,
) -> AssetId {
    let created = session.create_montage(name, clip);
    assert!(created.is_success(), "{}", created.message);
    for edit in [
        MontageEdit::Slot(SLOT.to_string()),
        MontageEdit::BlendIn(linear(blend_in)),
        MontageEdit::BlendOut(linear(blend_out)),
        MontageEdit::Interruption(MontageInterruption {
            replacement: SlotReplacement::BlendOut,
            on_owner_exit: PlaybackStop::BlendOut,
        }),
    ] {
        // What a new montage already holds stands as it is.
        let edited = session.edit_montage(edit);
        assert_ne!(edited.status, EditorCommandStatus::Failed, "{}", edited.message);
    }
    let applied = session.apply_montage();
    assert!(applied.is_success(), "{}", applied.message);
    let montage = session.snapshot().selected_asset_id.parse().unwrap();
    let closed = session.close_montage(false);
    assert!(closed.is_success(), "{}", closed.message);
    montage
}

pub(super) struct Behavior {
    pub(super) asset: String,
    pub(super) attacking: NodeId,
    pub(super) flinching: NodeId,
    pub(super) walk: NodeId,
    pub(super) strike: NodeId,
    pub(super) flinch: NodeId,
}

fn leaf(name: &str) -> String {
    format!("acacia.behavior.leaf.HeroBrain.{name}")
}

/// A body machine that keeps walking, beside a gameplay machine going from idle to attacking to
/// flinching on the brain's own conditions. Each of those states holds a tree of one leaf.
pub(super) fn author_behavior(session: &mut EditorSession) -> Behavior {
    let created = session.create_and_select_asset(AssetCreation::Template {
        kind: "graph",
        template: Keys::TEMPLATE_PARALLEL_REGIONS,
    });
    assert!(created.is_success(), "{}", created.message);
    let document = session.graphs().graph_snapshot().unwrap().document;
    let gameplay = named(&document, "Gameplay");
    let body = named(&document, "Body");
    let idle = document.children(Some(gameplay.id))[0].clone();
    let moving = document.children(Some(body.id))[0].clone();

    enter(session, gameplay.id);
    let attacking = create(session, Keys::NODE_STATE);
    set_text(session, attacking.id, Keys::PROPERTY_NAME, "Attacking");
    let flinching = create(session, Keys::NODE_STATE);
    set_text(session, flinching.id, Keys::PROPERTY_NAME, "Flinching");
    for (from, to, condition) in [
        (&idle, &attacking, "AttackPressed"),
        (&attacking, &flinching, "HitPressed"),
    ] {
        let edge = connect(session, from, to);
        done(session.graphs_mut().set_graph_edge_property(
            edge,
            property_key(Keys::PROPERTY_CONDITION),
            Some(GraphValue::String(condition.to_string())),
        ));
    }
    let tree_holding = |session: &mut EditorSession, state: NodeId, name: &str, task: &str| {
        enter(session, state);
        let tree = create(session, Keys::NODE_BT);
        set_text(session, tree.id, Keys::PROPERTY_NAME, name);
        enter(session, tree.id);
        create(session, &leaf(task)).id
    };
    let walk = tree_holding(session, moving.id, "MovingTree", "Walk");
    let strike = tree_holding(session, attacking.id, "StrikeTree", "Strike");
    let flinch = tree_holding(session, flinching.id, "FlinchTree", "Flinch");
    assert_eq!(errors(session), Vec::<String>::new());
    imported(session);
    Behavior {
        asset: session.graphs().graph_snapshot().unwrap().asset_id.to_string(),
        attacking: attacking.id,
        flinching: flinching.id,
        walk,
        strike,
        flinch,
    }
}

/// The model placed in a new world, as a drop on the hierarchy does, with its animator on the
/// authored graph and the brain on its node.
pub(super) fn author_world(
    session: &mut EditorSession,
    character: &Character,
    graph: AssetId,
    behavior: &Behavior,
    montages: [AssetId; 2],
) {
    let created = session.new_world(Some(WORLD.to_string()));
    assert!(created.is_success(), "{}", created.message);
    let dropped = session.drop_asset_into_world(&character.model, WorldAssetTarget::Hierarchy { parent: None });
    assert!(dropped.is_success(), "{}", dropped.message);
    let hero = session.snapshot().selected_node_id;
    let on_graph = session.set_node_component_field(&hero, ANIMATOR, "Graph", &graph.to_string());
    assert!(on_graph.is_success(), "{}", on_graph.message);
    let attached = session.attach_script_to_node(&hero, "HeroBrain");
    assert!(attached.is_success(), "{}", attached.message);
    for (field, value) in [
        ("Behavior", behavior.asset.clone()),
        ("Locomotion", graph.to_string()),
        ("StrikeMontage", montages[0].to_string()),
        ("FlinchMontage", montages[1].to_string()),
        // By its name, as the Inspector's list offers it: the half speed the test reads comes
        // from this member's value reaching the script.
        ("Pace", "March".to_string()),
    ] {
        let set = session.set_node_script_field(&hero, "HeroBrain", field, &value);
        assert!(set.is_success(), "{}", set.message);
    }
    let saved = session.save_world();
    assert!(saved.is_success(), "{}", saved.message);
}
