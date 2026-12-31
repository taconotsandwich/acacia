use super::*;
use crate::graph::eval::GraphRuntimeState;
use serde::{Deserialize, Serialize};

mod validation;

/// Serializable controller state at an animation simulation boundary. This does
/// not include the owning node, presentation history or physics world; a world
/// rollback must restore those at the same boundary. Assets are identified, not
/// embedded. Restoring against a changed compiled graph is rejected atomically.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnimatorState {
    version: u16,
    graph_id: AssetId,
    graph_identity: u128,
    state: Vec<u8>,
    runtime: GraphRuntimeState,
    parameters: AnimationParameters,
    #[serde(serialize_with = "acacia_animation_core::state_codec::ordered_map")]
    montages: HashMap<String, MontageInstance>,
    outgoing_montages: Vec<OutgoingMontage>,
    playbacks: PlaybackTable,
    parameter_overrides: Vec<OverriddenParameter>,
    tags: ActiveTagTracker,
    root_motion_mode: RootMotionMode,
    speed: f32,
    update_mode: AnimationUpdateMode,
    lod_mode: AnimationLodMode,
    lod_level: u8,
    clock: acacia_core::ClockId,
}

#[derive(Debug, thiserror::Error)]
pub enum AnimationStateError {
    #[error("animation state requires a loaded graph")]
    GraphNotReady,
    #[error("animation state belongs to a different graph or compiled graph revision")]
    GraphMismatch,
    #[error("invalid animation state: {0}")]
    Invalid(String),
}

impl AnimatorState {
    const TYPE_NAME: &'static str = "acacia.animation.animatorstate";
    const VERSION: u16 = 0;
    const MAX_BYTES: usize = 16 * 1024 * 1024;

    pub fn to_bytes(&self) -> Result<Vec<u8>, AnimationStateError> {
        let bytes = acacia_binary::typed_payload::encode(Self::TYPE_NAME, self)
            .map_err(|error| AnimationStateError::Invalid(error.to_string()))?;
        if bytes.len() > Self::MAX_BYTES {
            return Err(AnimationStateError::Invalid("snapshot exceeds 16 MiB".into()));
        }
        Ok(bytes)
    }

    /// Decode an engine snapshot. Graph-dependent validation occurs on restore.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, AnimationStateError> {
        if bytes.len() > Self::MAX_BYTES {
            return Err(AnimationStateError::Invalid("snapshot exceeds 16 MiB".into()));
        }
        let state: Self = acacia_binary::typed_payload::decode(Self::TYPE_NAME, bytes)
            .map_err(|error| AnimationStateError::Invalid(error.to_string()))?;
        if state.version != Self::VERSION {
            return Err(AnimationStateError::Invalid(format!(
                "unsupported version {}",
                state.version
            )));
        }
        Ok(state)
    }

    pub fn graph_id(&self) -> AssetId {
        self.graph_id
    }

    pub(crate) fn validate_skeleton(
        &self,
        graph: &AnimationGraph3D,
        bone_count: u16,
    ) -> Result<(), AnimationStateError> {
        validation::validate_runtime(&self.runtime, graph, Some(bone_count))
    }
}

impl Animator3D {
    /// Capture graph cursors, parameters/triggers and their overrides,
    /// transition/procedural history, montage cursors and section links,
    /// outgoing fades, playback results, tags and playback controls. No clocks
    /// or asynchronous tasks are read or advanced by capture.
    pub(crate) fn capture_state(&self) -> Result<AnimatorState, AnimationStateError> {
        let graph = self
            .graph_instance
            .graph
            .get()
            .ok_or(AnimationStateError::GraphNotReady)?;
        if self.parameter_layout != graph.parameter_layout {
            return Err(AnimationStateError::Invalid(
                "synchronize the animator with its graph before capture".into(),
            ));
        }
        let state = AnimatorState {
            version: AnimatorState::VERSION,
            graph_id: self.graph_instance.graph_id(),
            graph_identity: crate::state_codec::identity(&*graph)?,
            state: self.graph_instance.state.clone(),
            runtime: self.graph_instance.runtime.clone(),
            parameters: self.parameters.clone(),
            montages: self.montage_instances.clone(),
            outgoing_montages: self.outgoing_montages.clone(),
            playbacks: self.playbacks.clone(),
            parameter_overrides: self.parameter_overrides.clone(),
            tags: self.tag_tracker.clone(),
            root_motion_mode: self.root_motion_mode,
            speed: self.speed,
            update_mode: self.update_mode,
            lod_mode: self.lod_mode,
            lod_level: self.lod_level,
            clock: self.clock,
        };
        validation::validate(&state, &graph)?;
        Ok(state)
    }

    /// Replace controller state only after validating the entire snapshot. Does
    /// not transfer state across graph revisions: hot reload is a separate operation.
    pub(crate) fn restore_state(&mut self, state: &AnimatorState) -> Result<(), AnimationStateError> {
        let graph = self
            .graph_instance
            .graph
            .get()
            .ok_or(AnimationStateError::GraphNotReady)?;
        if state.graph_id != self.graph_instance.graph_id()
            || state.graph_identity != crate::state_codec::identity(&*graph)?
        {
            return Err(AnimationStateError::GraphMismatch);
        }
        validation::validate(state, &graph)?;
        self.graph_instance.state.clone_from(&state.state);
        self.graph_instance.runtime = state.runtime.clone();
        self.parameters = state.parameters.clone();
        self.parameter_layout = AnimatorParameterLayout::new(graph.parameter_layout.clone());
        self.montage_instances = state.montages.clone();
        self.outgoing_montages = state.outgoing_montages.clone();
        self.playbacks = state.playbacks.clone();
        self.parameter_overrides = state.parameter_overrides.clone();
        self.tag_tracker = state.tags.clone();
        self.root_motion_mode = state.root_motion_mode;
        self.speed = state.speed;
        self.update_mode = state.update_mode;
        self.lod_mode = state.lod_mode;
        self.lod_level = state.lod_level;
        self.clock = state.clock;
        self.last_synced_graph = Some(graph);
        self.restore_revision = self.restore_revision.wrapping_add(1).max(1);
        Ok(())
    }
}

#[cfg(test)]
#[path = "../tests/rollback/controller.rs"]
mod tests;
