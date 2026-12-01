//! What an inspector reads about an animator: its playbacks, what it blends and
//! what its pose graph runs. A reading is rebuilt from the animator after each
//! frame and only reads it, so inspecting never changes what the animator does.

use acacia_app::App;
use acacia_binary::typed_payload;
use acacia_core::AssetId;
use acacia_core::playback::{PlaybackHandle, PlaybackRow};
use acacia_ecs::World;
use acacia_inspection::{
    GraphRevision, InspectionProvider, InspectionProviderFactory, InspectionRecord, LINKED_INSPECTION_PROVIDERS,
    history_record, identity,
};
use serde::{Deserialize, Serialize};

use crate::graph::node::AnimationGraph;

mod preview;
mod reader;
mod recorder;

pub use preview::{AnimationPreview, AnimationPreviewError};
pub use recorder::{AnimationInspectionRecorder, install_animation_inspection};

/// The name this crate's animators answer inspection under.
pub const ANIMATION3D_INSPECTION_DOMAIN: &str = "acacia.animation3d";
/// The type name of an encoded [`AnimatorInspection`].
pub const ANIMATOR_INSPECTION_PAYLOAD: &str = "acacia.animation3d.inspection.animator";

/// Runtime inspection provider for [`Animator3D`](crate::components::Animator3D)
/// graphs, blend state, and playback history.
pub struct AnimatorInspectionProvider;

/// Build an [`AnimatorInspectionProvider`].
pub fn animator_inspection_provider() -> Box<dyn InspectionProvider> {
    Box::new(AnimatorInspectionProvider)
}

#[acacia_inspection::linkme::distributed_slice(LINKED_INSPECTION_PROVIDERS)]
#[linkme(crate = acacia_inspection::linkme)]
pub(crate) static LINKED_ANIMATOR_INSPECTION: InspectionProviderFactory =
    InspectionProviderFactory(animator_inspection_provider);

impl InspectionProvider for AnimatorInspectionProvider {
    fn domain(&self) -> &str {
        ANIMATION3D_INSPECTION_DOMAIN
    }

    fn prepare(&self, app: &mut App) {
        install_animation_inspection(app);
    }

    fn capture(&self, world: &World, _query: &[u8]) -> Result<Vec<InspectionRecord>, String> {
        let Some(recorder) = world.get_resource::<AnimationInspectionRecorder>() else {
            return Ok(Vec::new());
        };
        let mut records: Vec<InspectionRecord> = recorder
            .animators()
            .map(|(entity, inspection)| {
                let revision = inspection.graph_revision.map(|revision| GraphRevision {
                    graph: inspection.graph.uuid(),
                    revision,
                });
                Ok(InspectionRecord {
                    identity: identity(entity, revision),
                    payload: typed_payload::encode(ANIMATOR_INSPECTION_PAYLOAD, inspection)
                        .map_err(|error| error.to_string())?,
                })
            })
            .collect::<Result<_, String>>()?;
        records.push(history_record(recorder.history())?);
        Ok(records)
    }
}

impl AnimationGraph {
    /// A fingerprint of everything evaluation reads from this graph, so two
    /// compiles of one authored revision agree and an edit that changes the
    /// compiled graph differs.
    pub fn revision(&self) -> Result<u64, crate::components::AnimationStateError> {
        crate::state_codec::identity(self).map(|identity| identity as u64)
    }
}

/// One animator after one frame.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnimatorInspection {
    pub graph: AssetId,
    /// `None` until the graph has loaded.
    pub graph_revision: Option<u64>,
    /// Every playback the animator remembers, in handle order.
    pub playbacks: Vec<PlaybackRow>,
    pub blending: AnimatorBlending,
    pub pose_graph: AnimatorPoseGraph,
}

/// What a runtime entry leads back to in the project.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AnimationEntryTarget {
    /// A node of a graph, by the id it had in the revision that ran.
    Node {
        graph: AssetId,
        revision: u64,
        node: u32,
    },
    Asset(AssetId),
}

impl AnimatorInspection {
    /// Where a node of the running graph was authored. `None` until a revision has
    /// run, since an id means nothing outside its revision.
    pub fn node_target(&self, node: u32) -> Option<AnimationEntryTarget> {
        Some(AnimationEntryTarget::Node {
            graph: self.graph,
            revision: self.graph_revision?,
            node,
        })
    }

    /// Where a row was authored: its node when it plays one, else its asset.
    pub fn row_target(&self, row: &PlaybackRow) -> Option<AnimationEntryTarget> {
        row.source_node
            .and_then(|node| self.node_target(node))
            .or(row.asset.map(AnimationEntryTarget::Asset))
    }
}

/// What the pose is made of.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AnimatorBlending {
    /// The clips the output pose sampled, with their final weights.
    pub clips: Vec<ClipContribution>,
    /// Montages holding a slot, by slot name.
    pub montages: Vec<MontageContribution>,
    /// Playbacks with no authority left that still fade.
    pub outgoing: Vec<OutgoingContribution>,
    /// Running transitions, by channel node index.
    pub transitions: Vec<TransitionInspection>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClipContribution {
    pub clip: AssetId,
    pub time: f32,
    pub weight: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MontageContribution {
    pub slot: String,
    pub handle: PlaybackHandle,
    pub montage: AssetId,
    pub weight: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OutgoingContribution {
    pub handle: PlaybackHandle,
    pub asset: Option<AssetId>,
    /// A fading montage's own weight. A channel's fading playbacks share what
    /// its transition has not blended in yet, so they have none of their own.
    pub weight: Option<f32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TransitionInspection {
    pub channel: u32,
    pub source_node: Option<u32>,
    pub from_state: u16,
    pub from: String,
    pub to_state: u16,
    pub to: String,
    /// Elapsed over duration, in 0..=1.
    pub progress: f32,
    /// A copy of the pose shown when it began stands in for `from`.
    pub from_frozen_pose: bool,
    /// It cut a running transition short, and is the one that replaced it.
    pub interrupted: bool,
}

/// What the graph ran in the latest evaluation.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AnimatorPoseGraph {
    /// In node order. Empty until the first evaluation.
    pub active_nodes: Vec<ActiveNode>,
    pub channels: Vec<ChannelInspection>,
    /// By name.
    pub parameters: Vec<ParameterInspection>,
    pub speed: f32,
    pub lod_level: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActiveNode {
    pub source_node: u32,
    pub kind: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChannelInspection {
    pub channel: u32,
    pub source_node: Option<u32>,
    /// The current state, or while a transition runs the state it leaves.
    pub state: u16,
    pub state_name: String,
    /// The names of the states it holds, by state index.
    pub states: Vec<String>,
    pub normalized_time: Option<f32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ParameterInspection {
    pub name: String,
    pub value: ParameterValue,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum ParameterValue {
    Float(f32),
    Bool(bool),
    Int(i32),
    Trigger(bool),
    Vec3([f32; 3]),
}

#[cfg(test)]
#[path = "tests/inspection/mod.rs"]
mod tests;
