//! A running preview of an animation graph. It evaluates the graph's imported
//! artifact on the skeleton that artifact declares, so what it shows is what the
//! last successful build produced, and a failed build leaves it running.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use acacia_animation3d::components::PoseOutput;
use acacia_animation3d::graph::eval::{FollowOnOptions, PlayStateOptions, StateTarget};
use acacia_animation3d::graph::node::{AnimationGraph, GraphNode};
use acacia_animation3d::runtime_plugin::register_animation_loaders;
use acacia_animation3d::skinning::SkinningData;
use acacia_animation3d::systems::evaluation::{
    AnimationEvalOptions, AnimationEvalTargets, evaluate_single_entity_recorded,
};
use acacia_animation3d::{Animator3D, AnimatorDebug3D, AnimatorDebugSnapshot, Skeleton};
use acacia_asset::{ImportTarget, ProjectImportStore};
use acacia_core::playback::PlaybackHandle;
use acacia_core::{AssetId, Entity};
use acacia_editor::state::EditorState;
use acacia_loader::development::mount_project_imports;
use acacia_loader::{AssetServer, Handle};
use glam::{Mat4, Vec3};
use uuid::Uuid;

use crate::project::draft::report_load_failures;

/// The graph domain a preview runs.
pub use acacia_animation3d::graph::ANIMATION_GRAPH_DOMAIN_KEY;

/// How long opening a preview waits for the graph's imported assets.
const LOAD_WAIT: Duration = Duration::from_secs(10);

/// A state of a playback channel, as a preview offers it.
#[derive(Debug, Clone, PartialEq)]
pub struct PoseStateView {
    pub index: u16,
    pub name: String,
    pub tags: Vec<String>,
    /// The authored node the state shows.
    pub source_node: Option<Uuid>,
}

/// A playback channel of the previewed graph.
#[derive(Debug, Clone, PartialEq)]
pub struct PoseChannelView {
    /// The id a play request names the channel by.
    pub id: u32,
    /// The channel's authored node.
    pub source_node: Option<Uuid>,
    pub states: Vec<PoseStateView>,
    /// The state the latest evaluation left it showing, the target of a running
    /// fade included.
    pub shown: Option<u16>,
    /// Whether a play was issued that a follow-on can name.
    pub can_follow: bool,
}

/// The evaluated pose in model space.
#[derive(Debug, Clone, PartialEq)]
pub struct PosePreviewFrame {
    pub parents: Vec<Option<usize>>,
    pub model_matrices: Vec<[f32; 16]>,
    pub bounds_min: [f32; 3],
    pub bounds_max: [f32; 3],
}

/// A parameter of the previewed graph, as its panel row shows and takes it.
#[derive(Debug, Clone, PartialEq)]
pub struct PoseParameterView {
    pub name: String,
    pub kind: &'static str,
    pub value: String,
}

/// A bone of the skeleton a mask is edited against.
#[derive(Debug, Clone, PartialEq)]
pub struct PoseMaskBone {
    pub index: usize,
    pub name: String,
    pub depth: usize,
    pub weight: f64,
    pub has_children: bool,
    pub selected: bool,
}

/// What the panel and viewport show of a mask being edited.
#[derive(Debug, Clone, PartialEq)]
pub struct PoseMaskView {
    pub asset_id: AssetId,
    pub node: Uuid,
    pub title: String,
    pub status: String,
    pub bones: Vec<PoseMaskBone>,
    /// The skeleton at rest, to show the weights on while no preview runs.
    pub rest: Option<PosePreviewFrame>,
}

/// What the panel and viewport show of a preview.
#[derive(Debug, Clone, PartialEq)]
pub struct PoseGraphPreviewView {
    pub asset_id: AssetId,
    pub status: String,
    pub channels: Vec<PoseChannelView>,
    pub parameters: Vec<PoseParameterView>,
    pub frame: Option<PosePreviewFrame>,
    /// Moves whenever `frame` does.
    pub revision: u64,
}

/// An open preview. Reloading replaces what runs only once the new artifact and
/// its skeleton have loaded.
pub struct PoseGraphPreview {
    asset_id: AssetId,
    run: Option<PoseRun>,
    status: String,
    revision: u64,
}

impl std::fmt::Debug for PoseGraphPreview {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PoseGraphPreview")
            .field("asset_id", &self.asset_id)
            .field("status", &self.status)
            .field("revision", &self.revision)
            .finish_non_exhaustive()
    }
}

impl PoseGraphPreview {
    /// A preview of the graph `asset_id`; `state` hears of each imported
    /// output its loads find undecodable.
    pub(crate) fn open(state: &EditorState, asset_id: AssetId, root: &Path, target: &ImportTarget) -> Self {
        let mut preview = Self {
            asset_id,
            run: None,
            status: String::new(),
            revision: 0,
        };
        preview.reload(state, root, target);
        preview
    }

    pub(crate) fn asset_id(&self) -> AssetId {
        self.asset_id
    }

    pub(crate) fn reload(&mut self, state: &EditorState, root: &Path, target: &ImportTarget) {
        match PoseRun::open(state, self.asset_id, root, target) {
            Ok(mut run) => {
                self.status = "Ready.".into();
                if let Some(previous) = self.run.take() {
                    run.carry_on_from(previous);
                }
                self.run = Some(run);
                self.advance(0.0);
            }
            Err(error) => self.status = error,
        }
        self.revision += 1;
    }

    /// Ask `channel` to show `state`.
    pub(crate) fn play(&mut self, channel: u32, state: u16) -> Result<(), String> {
        let run = self.run_mut()?;
        let handle = acacia_animation3d::engine::animator_play_state(
            &mut run.animator,
            StateTarget { channel, state },
            PlayStateOptions::default(),
        );
        run.last.insert(channel, handle);
        self.status = format!("Asked channel {channel} to play state {state}.");
        Ok(())
    }

    /// Ask `state` to follow what `channel` was last asked to play.
    pub(crate) fn then(&mut self, channel: u32, state: u16) -> Result<(), String> {
        let run = self.run_mut()?;
        let predecessor = *run.last.get(&channel).ok_or("Play a state on this channel first.")?;
        let handle = acacia_animation3d::engine::animator_then_state(
            &mut run.animator,
            predecessor,
            StateTarget { channel, state },
            FollowOnOptions::default(),
        );
        run.last.insert(channel, handle);
        self.status = format!("Queued state {state} on channel {channel}.");
        Ok(())
    }

    /// Set a parameter of the running preview from what its row was given.
    pub(crate) fn set_parameter(&mut self, name: &str, text: &str) -> Result<(), String> {
        self.run_mut()?.set_parameter(name, text)?;
        self.status = format!("Set {name} to {text}.");
        Ok(())
    }

    pub(crate) fn advance(&mut self, seconds: f32) {
        if let Some(run) = &mut self.run {
            run.advance(seconds);
            self.revision += 1;
        }
    }

    pub fn snapshot(&self) -> PoseGraphPreviewView {
        PoseGraphPreviewView {
            asset_id: self.asset_id,
            status: self.status.clone(),
            channels: self.run.as_ref().map(PoseRun::channels).unwrap_or_default(),
            parameters: self.run.as_ref().map(PoseRun::parameters).unwrap_or_default(),
            frame: self.run.as_ref().and_then(|run| run.frame.clone()),
            revision: self.revision,
        }
    }

    fn run_mut(&mut self) -> Result<&mut PoseRun, String> {
        match &mut self.run {
            Some(run) => Ok(run),
            None => Err(self.status.clone()),
        }
    }
}

/// One artifact loaded and evaluating.
struct PoseRun {
    server: AssetServer,
    skeleton: Arc<Skeleton>,
    handle: Handle<AnimationGraph>,
    graph: Arc<AnimationGraph>,
    animator: Animator3D,
    pose: PoseOutput,
    skinning: SkinningData,
    debug: AnimatorDebug3D,
    last: HashMap<u32, PlaybackHandle>,
    frame: Option<PosePreviewFrame>,
}

impl PoseRun {
    fn open(state: &EditorState, asset_id: AssetId, root: &Path, target: &ImportTarget) -> Result<Self, String> {
        let store = Arc::new(ProjectImportStore::open(root).map_err(|error| error.to_string())?);
        if store
            .manifest(target)
            .and_then(|manifest| manifest.output(asset_id))
            .is_none()
        {
            return Err("This graph has no imported artifact yet. Fix what stops it building.".into());
        }
        let mut server = AssetServer::new();
        register_animation_loaders(&mut server);
        mount_project_imports(&mut server, Arc::clone(&store), target.clone()).map_err(|error| error.to_string())?;
        let handle = server.load::<AnimationGraph>(asset_id);
        settle(&server);
        report_load_failures(state, &server, &store, target);
        let graph = handle
            .get()
            .ok_or_else(|| match acacia_loader::engine::handle_error(&handle) {
                Some(error) => format!("This graph's imported artifact does not load: {error}"),
                None => "This graph's imported artifact does not load.".to_string(),
            })?;
        let skeleton_id = acacia_animation3d::engine::graph_skeleton_id(&graph);
        if skeleton_id == AssetId::NIL {
            return Err("Set this graph's skeleton to preview it.".into());
        }
        let skeleton = server.load::<Skeleton>(skeleton_id);
        settle(&server);
        report_load_failures(state, &server, &store, target);
        let skeleton = skeleton
            .get()
            .ok_or("This graph's skeleton has no imported artifact.")?;
        let mut animator = acacia_animation3d::engine::animator_from_graph_handle(handle.clone());
        acacia_animation3d::engine::animator_sync_to_graph(&mut animator, &graph);
        Ok(Self {
            pose: PoseOutput::new(acacia_animation3d::engine::skeleton_bone_count(&skeleton)),
            skinning: SkinningData { matrices: Vec::new() },
            skeleton,
            server,
            handle,
            graph,
            animator,
            debug: AnimatorDebug3D::default(),
            last: HashMap::new(),
            frame: None,
        })
    }

    /// Take over from the run a rebuild replaces, so what was asked of it stays:
    /// an animator reloading its graph keeps its parameters and what it plays.
    fn carry_on_from(&mut self, previous: PoseRun) {
        let mut animator = previous.animator;
        acacia_animation3d::engine::animator_set_graph_handle(&mut animator, self.handle.clone());
        acacia_animation3d::engine::animator_sync_to_graph(&mut animator, &self.graph);
        self.animator = animator;
        self.last = previous.last;
    }

    fn parameters(&self) -> Vec<PoseParameterView> {
        let layout = acacia_animation3d::engine::graph_parameter_layout(&self.graph);
        let held = acacia_animation3d::engine::animator_parameters(&self.animator);
        let mut rows = Vec::new();
        let mut add = |names: &HashMap<String, u16>, kind: &'static str, value: &dyn Fn(u16) -> String| {
            rows.extend(names.iter().map(|(name, index)| PoseParameterView {
                name: name.clone(),
                kind,
                value: value(*index),
            }));
        };
        add(
            acacia_animation3d::engine::parameter_layout_float_names(layout),
            "float",
            &|index| held.float(index).to_string(),
        );
        add(
            acacia_animation3d::engine::parameter_layout_bool_names(layout),
            "bool",
            &|index| held.bool_val(index).to_string(),
        );
        add(
            acacia_animation3d::engine::parameter_layout_int_names(layout),
            "int",
            &|index| held.int(index).to_string(),
        );
        add(
            acacia_animation3d::engine::parameter_layout_trigger_names(layout),
            "trigger",
            &|index| held.trigger(index).to_string(),
        );
        add(
            acacia_animation3d::engine::parameter_layout_vec3_names(layout),
            "vec3",
            &|index| {
                let value = held.vec3(index);
                format!("{} {} {}", value.x, value.y, value.z)
            },
        );
        rows.sort_by(|a, b| a.name.cmp(&b.name));
        rows
    }

    fn set_parameter(&mut self, name: &str, text: &str) -> Result<(), String> {
        let layout = acacia_animation3d::engine::graph_parameter_layout(&self.graph);
        let animator = &mut self.animator;
        let text = text.trim();
        let wrong = |kind: &str| format!("{name} takes {kind}.");
        let found = if acacia_animation3d::engine::parameter_layout_float_index(layout, name).is_some() {
            animator.set_float(layout, name, text.parse().map_err(|_| wrong("a number"))?)
        } else if acacia_animation3d::engine::parameter_layout_bool_index(layout, name).is_some() {
            let value = text.parse().map_err(|_| wrong("true or false"))?;
            animator.set_bool(layout, name, value)
        } else if acacia_animation3d::engine::parameter_layout_int_index(layout, name).is_some() {
            let value = text.parse().map_err(|_| wrong("a whole number"))?;
            animator.set_int(layout, name, value)
        } else if acacia_animation3d::engine::parameter_layout_trigger_index(layout, name).is_some() {
            // A trigger clears itself when a read consumes it, so it only fires.
            let fire: bool = text.parse().map_err(|_| wrong("true, to fire it"))?;
            !fire || animator.set_trigger(layout, name)
        } else if acacia_animation3d::engine::parameter_layout_vec3_index(layout, name).is_some() {
            let parts: Vec<f32> = text
                .split(|c: char| c == ',' || c.is_whitespace())
                .filter(|part| !part.is_empty())
                .map(str::parse)
                .collect::<Result<_, _>>()
                .map_err(|_| wrong("three numbers"))?;
            let [x, y, z] = parts[..] else {
                return Err(wrong("three numbers"));
            };
            acacia_animation3d::engine::animator_parameters_mut(animator).set_vec3(layout, name, Vec3::new(x, y, z))
        } else {
            false
        };
        if found {
            Ok(())
        } else {
            Err(format!("This graph has no parameter named {name}."))
        }
    }

    fn advance(&mut self, seconds: f32) {
        self.server.process_dependencies();
        evaluate_single_entity_recorded(
            &self.skeleton,
            &self.graph,
            &mut self.animator,
            AnimationEvalTargets {
                pose_output: &mut self.pose,
                skinning: &mut self.skinning,
                root_motion: None,
                morph_weights: None,
            },
            AnimationEvalOptions {
                dt: seconds,
                asset_server: Some(&self.server),
            },
            Entity::new(0, 1),
            &mut self.debug,
        );
        self.frame = pose_frame(&self.skeleton, &self.pose);
    }

    fn channels(&self) -> Vec<PoseChannelView> {
        let source = |index: usize| {
            acacia_animation3d::engine::graph_state_metadata(&self.graph)
                .get(index)
                .and_then(|metadata| metadata.source_node)
        };
        acacia_animation3d::engine::graph_nodes(&self.graph)
            .iter()
            .enumerate()
            .filter_map(|(index, node)| {
                let GraphNode::PlaybackChannel { id, states, .. } = node else {
                    return None;
                };
                Some(PoseChannelView {
                    id: *id,
                    source_node: source(index),
                    states: states
                        .iter()
                        .enumerate()
                        .map(|(state, entry)| PoseStateView {
                            index: state as u16,
                            name: entry.name.clone(),
                            tags: entry.tags.clone(),
                            source_node: entry.pose.and_then(|pose| source(usize::from(pose))),
                        })
                        .collect(),
                    shown: shown_state(self.debug.snapshot(), index),
                    can_follow: self.last.contains_key(id),
                })
            })
            .collect()
    }
}

fn shown_state(snapshot: Option<&AnimatorDebugSnapshot>, node: usize) -> Option<u16> {
    let channel = snapshot?
        .playback_channels
        .iter()
        .find(|channel| usize::from(channel.node) == node)?;
    Some(
        channel
            .transition
            .as_ref()
            .map_or(channel.state, |transition| transition.target),
    )
}

/// Finish the loads `server` started, so a press shows motion at once rather than
/// after a background load. Imported artifacts are local files; the bound only
/// keeps a stuck provider from stalling the editor.
fn settle(server: &AssetServer) {
    let deadline = Instant::now() + LOAD_WAIT;
    server.process_dependencies();
    while server.has_loads_in_flight() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(1));
        server.process_dependencies();
    }
}

fn pose_frame(skeleton: &Skeleton, pose: &PoseOutput) -> Option<PosePreviewFrame> {
    let mut matrices: Vec<Mat4> = Vec::with_capacity(pose.local_transforms.len());
    let mut parents = Vec::with_capacity(pose.local_transforms.len());
    for (transform, parent) in pose
        .local_transforms
        .iter()
        .zip(acacia_animation3d::engine::skeleton_parent_indices(skeleton))
    {
        let parent = usize::try_from(*parent).ok();
        let model = match parent {
            Some(parent) => *matrices.get(parent)?,
            None => Mat4::IDENTITY,
        };
        let matrix = model * transform.to_mat4();
        if !matrix.is_finite() {
            return None;
        }
        matrices.push(matrix);
        parents.push(parent);
    }
    let mut min = Vec3::splat(f32::INFINITY);
    let mut max = Vec3::splat(f32::NEG_INFINITY);
    for matrix in &matrices {
        let position = matrix.w_axis.truncate();
        min = min.min(position);
        max = max.max(position);
    }
    Some(PosePreviewFrame {
        parents,
        model_matrices: matrices.iter().map(Mat4::to_cols_array).collect(),
        bounds_min: min.to_array(),
        bounds_max: max.to_array(),
    })
}
