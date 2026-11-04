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
use acacia_animation3d::systems::{
    AnimationEvalOptions, AnimationEvalTargets, evaluate_single_entity_recorded,
};
use acacia_animation3d::{Animator3D, AnimatorDebug3D, AnimatorDebugSnapshot, Skeleton};
use acacia_asset::{ImportTarget, ProjectImportStore};
use acacia_core::playback::PlaybackHandle;
use acacia_core::{AssetId, Entity};
use acacia_loader::AssetServer;
use acacia_loader::development::mount_project_imports;
use glam::{Mat4, Vec3};
use uuid::Uuid;

/// The graph domain a preview runs.
pub use acacia_animation3d::graph::authoring::ANIMATION_GRAPH_DOMAIN_KEY;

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

/// What the panel and viewport show of a preview.
#[derive(Debug, Clone, PartialEq)]
pub struct PoseGraphPreviewView {
    pub asset_id: AssetId,
    pub status: String,
    pub channels: Vec<PoseChannelView>,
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
    pub(crate) fn open(asset_id: AssetId, root: &Path, target: &ImportTarget) -> Self {
        let mut preview = Self {
            asset_id,
            run: None,
            status: String::new(),
            revision: 0,
        };
        preview.reload(root, target);
        preview
    }

    pub(crate) fn asset_id(&self) -> AssetId {
        self.asset_id
    }

    pub(crate) fn reload(&mut self, root: &Path, target: &ImportTarget) {
        match PoseRun::open(self.asset_id, root, target) {
            Ok(run) => {
                self.status = "Ready.".into();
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
        let handle = run
            .animator
            .play_state(StateTarget { channel, state }, PlayStateOptions::default());
        run.last.insert(channel, handle);
        self.status = format!("Asked channel {channel} to play state {state}.");
        Ok(())
    }

    /// Ask `state` to follow what `channel` was last asked to play.
    pub(crate) fn then(&mut self, channel: u32, state: u16) -> Result<(), String> {
        let run = self.run_mut()?;
        let predecessor = *run
            .last
            .get(&channel)
            .ok_or("Play a state on this channel first.")?;
        let handle = run.animator.then_state(
            predecessor,
            StateTarget { channel, state },
            FollowOnOptions::default(),
        );
        run.last.insert(channel, handle);
        self.status = format!("Queued state {state} on channel {channel}.");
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
    graph: Arc<AnimationGraph>,
    animator: Animator3D,
    pose: PoseOutput,
    skinning: SkinningData,
    debug: AnimatorDebug3D,
    last: HashMap<u32, PlaybackHandle>,
    frame: Option<PosePreviewFrame>,
}

impl PoseRun {
    fn open(asset_id: AssetId, root: &Path, target: &ImportTarget) -> Result<Self, String> {
        let store = ProjectImportStore::open(root).map_err(|error| error.to_string())?;
        if store
            .manifest(target)
            .and_then(|manifest| manifest.output(asset_id))
            .is_none()
        {
            return Err(
                "This graph has no imported artifact yet. Fix what stops it building.".into(),
            );
        }
        let mut server = AssetServer::new();
        register_animation_loaders(&mut server);
        mount_project_imports(&mut server, Arc::new(store), target.clone())
            .map_err(|error| error.to_string())?;
        let handle = server.load::<AnimationGraph>(asset_id);
        settle(&server);
        let graph = handle.get().ok_or_else(|| match handle.error() {
            Some(error) => format!("This graph's imported artifact does not load: {error}"),
            None => "This graph's imported artifact does not load.".to_string(),
        })?;
        if graph.skeleton_id == AssetId::NIL {
            return Err("Set this graph's skeleton to preview it.".into());
        }
        let skeleton = server.load::<Skeleton>(graph.skeleton_id);
        settle(&server);
        let skeleton = skeleton
            .get()
            .ok_or("This graph's skeleton has no imported artifact.")?;
        let mut animator = Animator3D::from_graph_handle(handle);
        animator.sync_to_graph(&graph);
        Ok(Self {
            pose: PoseOutput::new(skeleton.bone_count),
            skinning: SkinningData {
                matrices: Vec::new(),
            },
            skeleton,
            server,
            graph,
            animator,
            debug: AnimatorDebug3D::default(),
            last: HashMap::new(),
            frame: None,
        })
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
            self.graph
                .state_metadata
                .get(index)
                .and_then(|metadata| metadata.source_node)
        };
        self.graph
            .nodes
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
    for (transform, parent) in pose.local_transforms.iter().zip(&skeleton.parent_indices) {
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
