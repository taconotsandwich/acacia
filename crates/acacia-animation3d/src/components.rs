// Batch 5: ECS components

use std::collections::HashMap;
use std::sync::Arc;

use acacia_core::AssetState;
use acacia_core::playback::{PlaybackOwner, PlaybackTable};
use acacia_core::{AssetId, AssetRef, ClockId, Entity};
use acacia_derive::Component;
use acacia_loader::{AssetServer, Handle};
use acacia_value::Value;
use glam::Vec3;

use crate::engine;
use crate::graph::eval::GraphInstance;
use crate::graph::hot_reload::transfer_state;
use crate::graph::node::AnimationGraph3D;
use crate::graph::parameter::{
    AnimationBool, AnimationFloat, AnimationInt, AnimationParameters, AnimationTrigger, AnimationVector3,
    ParameterLayout,
};
use crate::lod_mode::AnimationLodMode;
use crate::montage::MontageInstance;
use crate::root_motion::RootMotionMode;
use crate::skeleton::{BoneTransform, Skeleton3D};
use crate::skinning::Skin3D;
use crate::tags::ActiveTagTracker;
use crate::update_mode::AnimationUpdateMode;

mod parameter_overrides;
mod playback;
#[cfg(feature = "native-scripts")]
mod script_world;
mod state;
mod state_playback;
pub use parameter_overrides::{MAX_PARAMETER_OVERRIDES, OverriddenParameter};
pub use playback::{MAX_OUTGOING_MONTAGES_PER_SLOT, MontageAssetState, OutgoingMontage};
pub use state::{AnimationStateError, AnimatorState};

/// Why a script could not bind an animation graph to a node's animator.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum GraphInstanceError {
    /// The node is dead or carries no [`Animator3D`].
    #[error("the node has no Animator3D")]
    MissingAnimator,
    /// The graph reference is empty.
    #[error("the animation graph reference is empty")]
    EmptyGraph,
    /// The asset table could not resolve the graph: there is no asset server,
    /// the catalog has no such id, or it files the id under another type.
    #[error("the animation graph could not be resolved")]
    UnresolvedGraph,
}

// ---------------------------------------------------------------------------
// SkeletonRef
// ---------------------------------------------------------------------------

/// References a shared [`Skeleton3D`] asset for this entity.
#[derive(Debug, Clone, Component, acacia_node::NodeComponent)]
#[node_component(
    key = "acacia.animation.SkeletonRef",
    icon = acacia_node::EditorIcons::IDENTIFICATION,
    category = Animation,
    dimension = Requires3D
)]
pub struct SkeletonRef {
    #[node_component(rename = "Skeleton")]
    pub skeleton: Handle<Skeleton3D>,
}

/// References a shared [`Skin3D`] asset for the mesh on this entity.
#[derive(Debug, Clone, Component, acacia_node::NodeComponent)]
#[node_component(
    key = "acacia.animation.SkinRef",
    icon = acacia_node::EditorIcons::SWATCH,
    category = Animation,
    dimension = Requires3D
)]
pub struct SkinRef {
    #[node_component(rename = "Skin")]
    pub skin: Handle<Skin3D>,
}

// ---------------------------------------------------------------------------
// PoseOutput
// ---------------------------------------------------------------------------

/// Final local-space bone transforms produced by the animation system each
/// frame. Consumed by the skinning system to drive the mesh.
#[derive(Debug, Clone, Component, acacia_node::NodeComponent)]
#[node_component(
    key = "acacia.animation.PoseOutput",
    icon = acacia_node::EditorIcons::IDENTIFICATION,
    category = Animation,
    classification = hidden_serializable,
    dimension = Requires3D
)]
pub struct PoseOutput {
    #[node_component(
        rename = "BoneCount",
        group = crate::node_descriptors::PoseBoneCountKey
    )]
    pub local_transforms: Vec<BoneTransform>,
}

impl PoseOutput {
    pub fn new(bone_count: u16) -> Self {
        Self {
            local_transforms: vec![BoneTransform::IDENTITY; bone_count as usize],
        }
    }
}

// ---------------------------------------------------------------------------
// TransformAnimationTarget3D
// ---------------------------------------------------------------------------

/// Binds an ordinary 3D node transform to one bone in the nearest ancestor
/// animation controller's [`PoseOutput`].
///
/// Controller lookup is intentionally hierarchy-relative instead of storing a
/// runtime entity id. Instantiating the same imported model more than once
/// therefore binds every target to the controller in its own instance.
#[derive(Debug, Clone, Copy, PartialEq, Component, acacia_node::NodeComponent)]
#[node_component(
    key = "acacia.animation.TransformAnimationTarget3D",
    icon = acacia_node::EditorIcons::ARROWS_POINTING_OUT,
    display = "Transform Animation Target 3D",
    category = Animation,
    classification = hidden_serializable,
    dimension = Requires3D
)]
pub struct TransformAnimationTarget3D {
    #[node_component(rename = "BoneIndex")]
    pub bone_index: u16,
    #[node_component(
        rename = "ImportScale",
        group = crate::node_descriptors::ImportScaleKey
    )]
    pub import_scale: f32,
}

// ---------------------------------------------------------------------------
// Animator3D
// ---------------------------------------------------------------------------

/// Main animation component attached to entities that play animation graphs.
///
/// Contains the per-entity graph instance state, parameter storage, montage
/// instances, and tag tracking. Game code interacts with this component to
/// drive parameters, play montages, and query active tags.
#[derive(Debug, Clone, Component, acacia_node::NodeComponent)]
#[node_component(
    key = "acacia.animation.Animator3D",
    icon = acacia_node::EditorIcons::FILM,
    category = Animation,
    dimension = Requires3D
)]
#[component(enableable)]
pub struct Animator3D {
    #[node_component(
        rename = "Graph",
        group = crate::node_descriptors::AnimatorGraphKey
    )]
    pub(crate) graph_instance: GraphInstance,
    #[node_component(
        skip,
        default = AnimationParameters::new(&ParameterLayout::default())
    )]
    pub(crate) parameters: AnimationParameters,
    #[node_component(skip, default = ParameterLayout::default())]
    pub(crate) parameter_layout: ParameterLayout,
    #[node_component(skip, default = RootMotionMode::default())]
    pub(crate) root_motion_mode: RootMotionMode,
    #[node_component(
        rename = "Speed",
        group = crate::node_descriptors::FiniteF32Key
    )]
    pub(crate) speed: f32,
    #[node_component(rename = "UpdateMode")]
    pub(crate) update_mode: AnimationUpdateMode,
    #[node_component(rename = "LodMode", display = "LOD Mode")]
    pub(crate) lod_mode: AnimationLodMode,
    #[node_component(rename = "LodLevel", display = "LOD Level")]
    pub(crate) lod_level: u8,
    #[node_component(rename = "Clock", default = ClockId::GAME)]
    pub(crate) clock: ClockId,
    #[node_component(skip, default = HashMap::new())]
    montage_instances: HashMap<String, MontageInstance>,
    #[node_component(skip, default = ActiveTagTracker::new())]
    tag_tracker: ActiveTagTracker,
    #[node_component(skip, default = Vec::new())]
    outgoing_montages: Vec<OutgoingMontage>,
    #[node_component(skip, default = PlaybackTable::new())]
    playbacks: PlaybackTable,
    #[node_component(skip, default = Vec::new())]
    parameter_overrides: Vec<OverriddenParameter>,
    #[node_component(skip, default = None)]
    last_synced_graph: Option<Arc<AnimationGraph3D>>,
    #[node_component(skip, default = 0)]
    pub(crate) restore_revision: u64,
    #[node_component(skip, default = 0)]
    pub(crate) playback_revision: u64,
}

impl Animator3D {
    pub(crate) fn new(graph_id: AssetId, state_size: u32, layout: &ParameterLayout) -> Self {
        Self {
            graph_instance: GraphInstance::new(graph_id, state_size),
            parameters: AnimationParameters::new(layout),
            parameter_layout: layout.clone(),
            root_motion_mode: RootMotionMode::default(),
            speed: 1.0,
            update_mode: AnimationUpdateMode::Frame,
            lod_mode: AnimationLodMode::View,
            lod_level: 0,
            clock: ClockId::GAME,
            montage_instances: HashMap::new(),
            tag_tracker: ActiveTagTracker::new(),
            outgoing_montages: Vec::new(),
            playbacks: PlaybackTable::new(),
            parameter_overrides: Vec::new(),
            last_synced_graph: None,
            restore_revision: 0,
            playback_revision: 0,
        }
    }

    pub(crate) fn from_graph_handle(graph: Handle<AnimationGraph3D>) -> Self {
        let Some(compiled) = graph.get() else {
            return Self {
                graph_instance: GraphInstance::from_handle(graph, 0),
                parameters: AnimationParameters::new(&ParameterLayout::default()),
                parameter_layout: ParameterLayout::default(),
                root_motion_mode: RootMotionMode::default(),
                speed: 1.0,
                update_mode: AnimationUpdateMode::Frame,
                lod_mode: AnimationLodMode::View,
                lod_level: 0,
                clock: ClockId::GAME,
                montage_instances: HashMap::new(),
                tag_tracker: ActiveTagTracker::new(),
                outgoing_montages: Vec::new(),
                playbacks: PlaybackTable::new(),
                parameter_overrides: Vec::new(),
                last_synced_graph: None,
                restore_revision: 0,
                playback_revision: 0,
            };
        };

        Self {
            graph_instance: GraphInstance::from_handle(graph, compiled.state_size),
            parameters: AnimationParameters::new(&compiled.parameter_layout),
            parameter_layout: compiled.parameter_layout.clone(),
            root_motion_mode: RootMotionMode::default(),
            speed: 1.0,
            update_mode: AnimationUpdateMode::Frame,
            lod_mode: AnimationLodMode::View,
            lod_level: 0,
            clock: ClockId::GAME,
            montage_instances: HashMap::new(),
            tag_tracker: ActiveTagTracker::new(),
            outgoing_montages: Vec::new(),
            playbacks: PlaybackTable::new(),
            parameter_overrides: Vec::new(),
            last_synced_graph: None,
            restore_revision: 0,
            playback_revision: 0,
        }
    }

    /// Whether the named graph can still arrive, so `parameter_layout` may not
    /// be the graph's yet. A graph that failed, or that nothing can load, is
    /// not pending: it never will arrive.
    pub(crate) fn is_graph_pending(&self, server: &AssetServer) -> bool {
        self.last_synced_graph.is_none()
            && self.graph_instance.graph_id() != AssetId::NIL
            && asset_can_arrive(&self.graph_instance.graph, server)
    }

    pub(crate) fn set_graph_handle(&mut self, graph: Handle<AnimationGraph3D>) {
        if self.graph_instance.graph_id() != graph.id() {
            self.lose_play_channels();
            self.last_synced_graph = None;
        }
        self.graph_instance.set_graph(graph);
    }

    /// Whether [`Self::sync_to_graph`] would leave this animator as it is.
    pub(crate) fn is_synced_to(&self, graph: &Arc<AnimationGraph3D>) -> bool {
        self.last_synced_graph
            .as_ref()
            .is_some_and(|synced| Arc::ptr_eq(synced, graph))
            && self.graph_instance.state.len() == graph.state_size as usize
            && self.parameter_layout == graph.parameter_layout
    }

    /// Synchronize state storage and parameters with the loaded graph, carrying
    /// equivalent node state across reloads of the same graph asset.
    pub(crate) fn sync_to_graph(&mut self, graph: &Arc<AnimationGraph3D>) {
        if let Some(previous) = self.last_synced_graph.take()
            && !Arc::ptr_eq(&previous, graph)
        {
            let transferred = transfer_state(&self.graph_instance, &previous, graph);
            let old = std::mem::replace(&mut self.graph_instance, transferred);
            self.lose_dropped_playbacks(&old.runtime.playback_channels);
        }
        self.last_synced_graph = Some(Arc::clone(graph));
        self.graph_instance.ensure_state_size(graph.state_size);
        if self.parameter_layout != graph.parameter_layout {
            self.parameters = remap_parameters(&self.parameter_layout, &self.parameters, &graph.parameter_layout);
            self.parameter_layout = graph.parameter_layout.clone();
        }
    }

    /// Drop all runtime graph state so the next `sync_to_graph` starts from defaults
    /// instead of carrying state across.
    pub(crate) fn reset_graph_state(&mut self) {
        self.lose_play_channels();
        self.graph_instance.state.clear();
        self.graph_instance.runtime.clear();
        self.last_synced_graph = None;
    }

    // --- Properties ----------------------------------------------------------

    /// Playback speed multiplier.
    pub fn speed(&self) -> f32 {
        self.speed
    }

    /// Set playback speed multiplier. Non-finite values are ignored.
    pub fn set_speed(&mut self, speed: f32) {
        if speed.is_finite() {
            self.speed = speed;
        }
    }

    /// Simulation clock driving this animator.
    pub fn update_mode(&self) -> AnimationUpdateMode {
        self.update_mode
    }

    /// Select which simulation clock drives this animator.
    pub fn set_update_mode(&mut self, mode: AnimationUpdateMode) {
        self.update_mode = mode;
    }

    /// Clock domain name driving this animator (`"game"` by default).
    pub fn clock(&self) -> &str {
        self.clock.as_str()
    }

    /// Assign the clock domain driving this animator. Invalid names are ignored.
    pub fn set_clock(&mut self, clock: &str) {
        if let Ok(clock_id) = ClockId::new(clock) {
            self.clock = clock_id;
        }
    }

    /// Root motion application mode.
    pub fn root_motion_mode(&self) -> RootMotionMode {
        self.root_motion_mode
    }

    /// Set root motion application mode.
    pub fn set_root_motion_mode(&mut self, mode: RootMotionMode) {
        self.root_motion_mode = mode;
    }

    /// Bone LOD mode (`View` or `Manual`).
    pub fn lod_mode(&self) -> AnimationLodMode {
        self.lod_mode
    }

    /// Select bone LOD mode (`View` or `Manual`).
    pub fn set_lod_mode(&mut self, mode: AnimationLodMode) {
        self.lod_mode = mode;
    }

    /// Current bone LOD level (`0` evaluates every bone).
    pub fn lod_level(&self) -> u8 {
        self.lod_level
    }

    /// Set the bone LOD level and switch to [`AnimationLodMode::Manual`].
    pub fn set_lod_level(&mut self, level: u8) {
        self.lod_mode = AnimationLodMode::Manual;
        self.lod_level = level;
    }

    /// The animation graph this animator runs, or a nil reference when it
    /// has none bound.
    pub fn graph_instance(&self) -> AssetRef<AnimationGraph3D> {
        AssetRef::new(self.graph_instance.graph_id())
    }

    // --- Parameters ----------------------------------------------------------

    /// Set a float parameter. False when the graph declares no float of that
    /// name or `value` is not finite.
    pub fn set_float(&mut self, parameter: &AnimationFloat, value: f32) -> bool {
        engine::check_set_float(self, parameter.name(), value)
            .map(|checked| engine::apply_set_float(self, checked))
            .is_ok()
    }

    /// Set a bool parameter. False when the graph declares no bool of that name.
    pub fn set_bool(&mut self, parameter: &AnimationBool, value: bool) -> bool {
        engine::check_set_bool(self, parameter.name(), value)
            .map(|checked| engine::apply_set_bool(self, checked))
            .is_ok()
    }

    /// Set an int parameter. False when the graph declares no int of that name.
    pub fn set_int(&mut self, parameter: &AnimationInt, value: i32) -> bool {
        engine::check_set_int(self, parameter.name(), value)
            .map(|checked| engine::apply_set_int(self, checked))
            .is_ok()
    }

    /// Set a three-component vector parameter. False when the graph declares
    /// no vector of that name or `value` is not finite.
    pub fn set_vector3(&mut self, parameter: &AnimationVector3, value: Vec3) -> bool {
        engine::check_set_vec3(self, parameter.name(), value)
            .map(|checked| engine::apply_set_vec3(self, checked))
            .is_ok()
    }

    /// Fire a trigger parameter; the graph consumes it when a read sees it.
    /// False when the graph declares no trigger of that name.
    pub fn trigger(&mut self, parameter: &AnimationTrigger) -> bool {
        engine::check_set_trigger(self, parameter.name())
            .map(|checked| engine::apply_set_trigger(self, checked))
            .is_ok()
    }

    /// A float parameter's value, or `None` when the graph declares no float
    /// of that name.
    pub fn get_float(&self, parameter: &AnimationFloat) -> Option<f32> {
        self.float_named(parameter.name())
    }

    /// A bool parameter's value, or `None` when the graph declares no bool of
    /// that name.
    pub fn get_bool(&self, parameter: &AnimationBool) -> Option<bool> {
        self.bool_named(parameter.name())
    }

    /// An int parameter's value, or `None` when the graph declares no int of
    /// that name.
    pub fn get_int(&self, parameter: &AnimationInt) -> Option<i32> {
        self.int_named(parameter.name())
    }

    /// A three-component vector parameter's value, or `None` when the graph
    /// declares no vector of that name.
    pub fn get_vector3(&self, parameter: &AnimationVector3) -> Option<Vec3> {
        self.vector3_named(parameter.name())
    }

    /// Override a float parameter until `owner` is released; when it leaves,
    /// the value from before returns unless something newer was written.
    /// False for no owner, an unknown parameter, a value that is not finite,
    /// or an animator already at [`MAX_PARAMETER_OVERRIDES`].
    pub fn set_owned_float(&mut self, owner: PlaybackOwner, parameter: &AnimationFloat, value: f32) -> bool {
        self.set_owned_parameter(owner, parameter.name(), Value::from_f32(value))
    }

    /// Override a bool parameter until `owner` is released, as
    /// [`Self::set_owned_float`] does.
    pub fn set_owned_bool(&mut self, owner: PlaybackOwner, parameter: &AnimationBool, value: bool) -> bool {
        self.set_owned_parameter(owner, parameter.name(), Value::Bool(value))
    }

    /// Override an int parameter until `owner` is released, as
    /// [`Self::set_owned_float`] does.
    pub fn set_owned_int(&mut self, owner: PlaybackOwner, parameter: &AnimationInt, value: i32) -> bool {
        self.set_owned_parameter(owner, parameter.name(), Value::Int(i64::from(value)))
    }

    /// Override a three-component vector parameter until `owner` is released,
    /// as [`Self::set_owned_float`] does.
    pub fn set_owned_vector3(&mut self, owner: PlaybackOwner, parameter: &AnimationVector3, value: Vec3) -> bool {
        self.set_owned_parameter(owner, parameter.name(), Value::Vec3(value))
    }

    pub(crate) fn float_named(&self, name: &str) -> Option<f32> {
        let index = self.parameter_layout.float_index(name)?;
        Some(self.parameters.float(index))
    }

    pub(crate) fn bool_named(&self, name: &str) -> Option<bool> {
        let index = self.parameter_layout.bool_index(name)?;
        Some(self.parameters.bool_val(index))
    }

    pub(crate) fn int_named(&self, name: &str) -> Option<i32> {
        let index = self.parameter_layout.int_index(name)?;
        Some(self.parameters.int(index))
    }

    pub(crate) fn vector3_named(&self, name: &str) -> Option<Vec3> {
        let index = self.parameter_layout.vec3_index(name)?;
        Some(self.parameters.vec3(index))
    }

    // --- Tag query -----------------------------------------------------------

    /// Returns `true` if the named animation tag is currently active.
    pub fn is_tag_active(&self, name: &str) -> bool {
        self.tag_tracker.is_active(name)
    }

    // --- Internal access for systems ----------------------------------------

    /// Mutable access to the tag tracker for system-level updates.
    pub(crate) fn tag_tracker_mut(&mut self) -> &mut ActiveTagTracker {
        &mut self.tag_tracker
    }

    /// Read-only access to all active montage instances, keyed by slot name.
    pub(crate) fn montage_instances(&self) -> &HashMap<String, MontageInstance> {
        &self.montage_instances
    }
}

fn remap_parameters(
    old_layout: &ParameterLayout,
    old_params: &AnimationParameters,
    new_layout: &ParameterLayout,
) -> AnimationParameters {
    let mut remapped = AnimationParameters::new(new_layout);

    for (name, &new_index) in &new_layout.float_names {
        if let Some(old_index) = old_layout.float_index(name)
            && let Some(value) = old_params.floats.get(old_index as usize)
        {
            remapped.floats[new_index as usize] = *value;
        }
    }

    for (name, &new_index) in &new_layout.bool_names {
        if let Some(old_index) = old_layout.bool_index(name)
            && let Some(value) = old_params.bools.get(old_index as usize)
        {
            remapped.bools[new_index as usize] = *value;
        }
    }

    for (name, &new_index) in &new_layout.int_names {
        if let Some(old_index) = old_layout.int_index(name)
            && let Some(value) = old_params.ints.get(old_index as usize)
        {
            remapped.ints[new_index as usize] = *value;
        }
    }

    for (name, &new_index) in &new_layout.trigger_names {
        if let Some(old_index) = old_layout.trigger_index(name)
            && let Some(value) = old_params.triggers.get(old_index as usize)
        {
            remapped.triggers[new_index as usize] = *value;
        }
    }

    for (name, &new_index) in &new_layout.vec3_names {
        if let Some(old_index) = old_layout.vec3_index(name)
            && let Some(value) = old_params.vec3s.get(old_index as usize)
        {
            remapped.vec3s[new_index as usize] = *value;
        }
    }

    remapped
}

/// Whether the asset `handle` names can still arrive: it is loading, or it is
/// not loaded and `server` knows how to load it. A failed or missing asset
/// never will.
pub(crate) fn asset_can_arrive<T: acacia_core::Asset>(handle: &Handle<T>, server: &AssetServer) -> bool {
    match handle.state() {
        AssetState::Missing | AssetState::Failed => false,
        AssetState::NotLoaded => server.has_catalog_entry(handle.id()) || server.get_handle::<T>(handle.id()).is_some(),
        _ => true,
    }
}

// ---------------------------------------------------------------------------
// SocketAttachment3D
// ---------------------------------------------------------------------------

/// Attaches an entity to a specific bone on a skeleton entity, applying a
/// local offset relative to the bone's world transform.
#[derive(Debug, Clone, Component)]
pub struct SocketAttachment3D {
    #[entities]
    pub skeleton_entity: Entity,
    pub bone_index: u16,
    pub local_offset: BoneTransform,
}

// ---------------------------------------------------------------------------
// RagdollMapping
// ---------------------------------------------------------------------------

pub use crate::ragdoll::RagdollMapping;

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "tests/components/mod.rs"]
mod tests;
