// Batch 5: ECS components

use std::collections::HashMap;
use std::sync::Arc;

use acacia_core::{AssetId, Entity};
use acacia_derive::Component;
use acacia_loader::Handle;

use crate::graph::eval::GraphInstance;
use crate::graph::hot_reload::transfer_state;
use crate::graph::node::AnimationGraph;
use crate::graph::parameter::{AnimationParameters, ParameterLayout};
use crate::lod_mode::AnimationLodMode;
use crate::montage::{Montage, MontageHandle, MontageInstance};
use crate::root_motion::RootMotionMode;
use crate::skeleton::{BoneTransform, Skeleton};
use crate::skinning::Skin;
use crate::tags::ActiveTagTracker;
use crate::update_mode::AnimationUpdateMode;

mod state;
pub use state::{AnimationStateError, AnimatorState};

// ---------------------------------------------------------------------------
// SkeletonRef
// ---------------------------------------------------------------------------

/// References a shared [`Skeleton`] asset for this entity.
#[derive(Debug, Clone, Component, acacia_node::NodeComponent)]
#[node_component(
    key = "acacia.animation.SkeletonRef",
    icon = acacia_node::EditorIcons::IDENTIFICATION,
    category = Animation,
    dimension = Requires3D
)]
pub struct SkeletonRef {
    #[node_component(rename = "Skeleton")]
    pub skeleton: Handle<Skeleton>,
}

/// References a shared [`Skin`] asset for the mesh on this entity.
#[derive(Debug, Clone, Component, acacia_node::NodeComponent)]
#[node_component(
    key = "acacia.animation.SkinRef",
    icon = acacia_node::EditorIcons::SWATCH,
    category = Animation,
    dimension = Requires3D
)]
pub struct SkinRef {
    #[node_component(rename = "Skin")]
    pub skin: Handle<Skin>,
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
    pub graph_instance: GraphInstance,
    #[node_component(
        skip,
        default = AnimationParameters::new(&ParameterLayout::default())
    )]
    pub parameters: AnimationParameters,
    #[node_component(skip, default = ParameterLayout::default())]
    pub parameter_layout: ParameterLayout,
    #[node_component(skip, default = RootMotionMode::default())]
    pub root_motion_mode: RootMotionMode,
    #[node_component(
        rename = "Speed",
        group = crate::node_descriptors::FiniteF32Key
    )]
    pub speed: f32,
    #[node_component(rename = "UpdateMode")]
    pub update_mode: AnimationUpdateMode,
    #[node_component(rename = "LodMode", display = "LOD Mode")]
    pub lod_mode: AnimationLodMode,
    #[node_component(rename = "LodLevel", display = "LOD Level")]
    pub lod_level: u8,
    #[node_component(skip, default = HashMap::new())]
    montage_instances: HashMap<String, MontageInstance>,
    #[node_component(skip, default = ActiveTagTracker::new())]
    tag_tracker: ActiveTagTracker,
    #[node_component(skip, default = 1)]
    next_montage_id: u64,
    #[node_component(skip, default = None)]
    last_synced_graph: Option<Arc<AnimationGraph>>,
    #[node_component(skip, default = 0)]
    pub(crate) restore_revision: u64,
}

impl Animator3D {
    pub fn new(graph_id: AssetId, state_size: u32, layout: &ParameterLayout) -> Self {
        Self {
            graph_instance: GraphInstance::new(graph_id, state_size),
            parameters: AnimationParameters::new(layout),
            parameter_layout: layout.clone(),
            root_motion_mode: RootMotionMode::default(),
            speed: 1.0,
            update_mode: AnimationUpdateMode::Frame,
            lod_mode: AnimationLodMode::View,
            lod_level: 0,
            montage_instances: HashMap::new(),
            tag_tracker: ActiveTagTracker::new(),
            next_montage_id: 1,
            last_synced_graph: None,
            restore_revision: 0,
        }
    }

    pub fn from_graph_handle(graph: Handle<AnimationGraph>) -> Self {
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
                montage_instances: HashMap::new(),
                tag_tracker: ActiveTagTracker::new(),
                next_montage_id: 1,
                last_synced_graph: None,
                restore_revision: 0,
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
            montage_instances: HashMap::new(),
            tag_tracker: ActiveTagTracker::new(),
            next_montage_id: 1,
            last_synced_graph: None,
            restore_revision: 0,
        }
    }

    pub fn set_graph_handle(&mut self, graph: Handle<AnimationGraph>) {
        if self.graph_instance.graph_id() != graph.id() {
            self.last_synced_graph = None;
        }
        self.graph_instance.set_graph(graph);
    }

    /// Synchronize state storage and parameters with the loaded graph, carrying
    /// equivalent node state across reloads of the same graph asset.
    pub fn sync_to_graph(&mut self, graph: &Arc<AnimationGraph>) {
        if let Some(previous) = self.last_synced_graph.take()
            && !Arc::ptr_eq(&previous, graph)
        {
            self.graph_instance = transfer_state(&self.graph_instance, &previous, graph);
        }
        self.last_synced_graph = Some(Arc::clone(graph));
        self.graph_instance.ensure_state_size(graph.state_size);
        if self.parameter_layout != graph.parameter_layout {
            self.parameters = remap_parameters(
                &self.parameter_layout,
                &self.parameters,
                &graph.parameter_layout,
            );
            self.parameter_layout = graph.parameter_layout.clone();
        }
    }

    /// Drop all runtime graph state so the next `sync_to_graph` starts from defaults
    /// instead of carrying state across.
    pub fn reset_graph_state(&mut self) {
        self.graph_instance.state.clear();
        self.graph_instance.runtime.clear();
        self.last_synced_graph = None;
    }

    // --- Parameter shortcuts (delegate to AnimationParameters + layout) ------

    /// Set a float parameter by name. Returns `true` if the name was found.
    pub fn set_float(&mut self, layout: &ParameterLayout, name: &str, value: f32) -> bool {
        self.parameters.set_float(layout, name, value)
    }

    /// Set a bool parameter by name. Returns `true` if the name was found.
    pub fn set_bool(&mut self, layout: &ParameterLayout, name: &str, value: bool) -> bool {
        self.parameters.set_bool(layout, name, value)
    }

    /// Set an int parameter by name. Returns `true` if the name was found.
    pub fn set_int(&mut self, layout: &ParameterLayout, name: &str, value: i32) -> bool {
        self.parameters.set_int(layout, name, value)
    }

    /// Set a trigger parameter by name. Returns `true` if the name was found.
    pub fn set_trigger(&mut self, layout: &ParameterLayout, name: &str) -> bool {
        self.parameters.set_trigger(layout, name)
    }

    // --- Montage API --------------------------------------------------------

    /// Start playing a montage on its declared slot. If a montage is already
    /// playing on that slot, it is replaced immediately.
    ///
    /// Returns a [`MontageHandle`] that can be used to control this specific
    /// montage playback instance.
    pub fn play_montage(
        &mut self,
        montage: &Montage,
        montage_id: AssetId,
        speed: f32,
    ) -> MontageHandle {
        let handle = MontageHandle(self.next_montage_id);
        self.next_montage_id += 1;

        let instance = MontageInstance::new(montage, handle, montage_id, speed);
        self.montage_instances
            .insert(montage.slot.clone(), instance);

        handle
    }

    /// Jump to a named section within an active montage.
    pub fn montage_jump_to_section(
        &mut self,
        handle: MontageHandle,
        montage: &Montage,
        section: &str,
    ) {
        if let Some(instance) = self.find_instance_mut(handle) {
            instance.jump_to_section(montage, section);
        }
    }

    /// Relink the section graph so that when `from` finishes, `to` plays next.
    pub fn montage_set_next_section(
        &mut self,
        handle: MontageHandle,
        montage: &Montage,
        from: &str,
        to: &str,
    ) {
        if let Some(instance) = self.find_instance_mut(handle) {
            instance.set_next_section(montage, from, to);
        }
    }

    /// Stop a montage, initiating its blend-out phase.
    pub fn montage_stop(&mut self, handle: MontageHandle) {
        if let Some(instance) = self.find_instance_mut(handle) {
            instance.stop();
        }
    }

    /// Returns `true` if a montage is currently active (not finished) on the
    /// given slot.
    pub fn is_montage_active(&self, slot: &str) -> bool {
        self.montage_instances
            .get(slot)
            .map(|inst| !inst.is_finished())
            .unwrap_or(false)
    }

    // --- Tag query -----------------------------------------------------------

    /// Returns `true` if the named animation tag is currently active.
    pub fn is_tag_active(&self, name: &str) -> bool {
        self.tag_tracker.is_active(name)
    }

    // --- Internal access for systems ----------------------------------------

    /// Mutable access to the tag tracker for system-level updates.
    pub fn tag_tracker_mut(&mut self) -> &mut ActiveTagTracker {
        &mut self.tag_tracker
    }

    /// Read-only access to all active montage instances, keyed by slot name.
    pub fn montage_instances(&self) -> &HashMap<String, MontageInstance> {
        &self.montage_instances
    }

    /// Mutable access to all active montage instances, keyed by slot name.
    pub fn montage_instances_mut(&mut self) -> &mut HashMap<String, MontageInstance> {
        &mut self.montage_instances
    }

    // --- Private helpers ----------------------------------------------------

    fn find_instance_mut(&mut self, handle: MontageHandle) -> Option<&mut MontageInstance> {
        self.montage_instances
            .values_mut()
            .find(|inst| inst.handle == handle)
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

// ---------------------------------------------------------------------------
// SocketAttachment
// ---------------------------------------------------------------------------

/// Attaches an entity to a specific bone on a skeleton entity, applying a
/// local offset relative to the bone's world transform.
#[derive(Debug, Clone, Component)]
pub struct SocketAttachment {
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
