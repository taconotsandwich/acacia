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
use crate::montage::{Montage, MontageHandle, MontageInstance};
use crate::root_motion::RootMotionMode;
use crate::skeleton::{BoneTransform, Skeleton};
use crate::skinning::Skin;
use crate::tags::ActiveTagTracker;

// ---------------------------------------------------------------------------
// SkeletonRef
// ---------------------------------------------------------------------------

/// References a shared [`Skeleton`] asset for this entity.
#[derive(Debug, Clone, Component, acacia_node::NodeComponent)]
#[node_component(
    key = "acacia.animation.SkeletonRef",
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
    category = Animation,
    dimension = Requires3D
)]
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
    #[node_component(rename = "Enabled", default = true)]
    pub enabled: bool,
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
}

impl Animator3D {
    pub fn new(graph_id: AssetId, state_size: u32, layout: &ParameterLayout) -> Self {
        Self {
            graph_instance: GraphInstance::new(graph_id, state_size),
            parameters: AnimationParameters::new(layout),
            parameter_layout: layout.clone(),
            root_motion_mode: RootMotionMode::default(),
            speed: 1.0,
            enabled: true,
            lod_level: 0,
            montage_instances: HashMap::new(),
            tag_tracker: ActiveTagTracker::new(),
            next_montage_id: 1,
            last_synced_graph: None,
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
                enabled: true,
                lod_level: 0,
                montage_instances: HashMap::new(),
                tag_tracker: ActiveTagTracker::new(),
                next_montage_id: 1,
                last_synced_graph: None,
            };
        };

        Self {
            graph_instance: GraphInstance::from_handle(graph, compiled.state_size),
            parameters: AnimationParameters::new(&compiled.parameter_layout),
            parameter_layout: compiled.parameter_layout.clone(),
            root_motion_mode: RootMotionMode::default(),
            speed: 1.0,
            enabled: true,
            lod_level: 0,
            montage_instances: HashMap::new(),
            tag_tracker: ActiveTagTracker::new(),
            next_montage_id: 1,
            last_synced_graph: None,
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
        if let Some(previous) = self.last_synced_graph.take() {
            if !Arc::ptr_eq(&previous, graph) {
                self.graph_instance = transfer_state(&self.graph_instance, &previous, graph);
            }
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
        if let Some(old_index) = old_layout.float_index(name) {
            if let Some(value) = old_params.floats.get(old_index as usize) {
                remapped.floats[new_index as usize] = *value;
            }
        }
    }

    for (name, &new_index) in &new_layout.bool_names {
        if let Some(old_index) = old_layout.bool_index(name) {
            if let Some(value) = old_params.bools.get(old_index as usize) {
                remapped.bools[new_index as usize] = *value;
            }
        }
    }

    for (name, &new_index) in &new_layout.int_names {
        if let Some(old_index) = old_layout.int_index(name) {
            if let Some(value) = old_params.ints.get(old_index as usize) {
                remapped.ints[new_index as usize] = *value;
            }
        }
    }

    for (name, &new_index) in &new_layout.trigger_names {
        if let Some(old_index) = old_layout.trigger_index(name) {
            if let Some(value) = old_params.triggers.get(old_index as usize) {
                remapped.triggers[new_index as usize] = *value;
            }
        }
    }

    for (name, &new_index) in &new_layout.vec3_names {
        if let Some(old_index) = old_layout.vec3_index(name) {
            if let Some(value) = old_params.vec3s.get(old_index as usize) {
                remapped.vec3s[new_index as usize] = *value;
            }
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

/// Maps skeleton bones to physics joint entities for ragdoll simulation.
///
/// Each entry in `bone_to_joint` maps a bone index to the rigid body entity
/// that represents it in the physics world.
#[derive(Debug, Clone, Component)]
pub struct RagdollMapping {
    pub bone_to_joint: Vec<(u16, Entity)>,
    pub stiffness: f32,
    pub damping: f32,
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn make_layout() -> ParameterLayout {
        let mut layout = ParameterLayout::default();
        layout.float_names.insert("speed".into(), 0);
        layout.bool_names.insert("grounded".into(), 0);
        layout.int_names.insert("combo".into(), 0);
        layout.trigger_names.insert("jump".into(), 0);
        layout
    }

    fn make_montage() -> Montage {
        use crate::montage::{BlendCurve, BlendParams, MontageSection};

        Montage {
            slot: "UpperBody".to_string(),
            sections: vec![MontageSection {
                name: "Main".to_string(),
                clip_id: AssetId::NIL,
                clip_start: 0.0,
                clip_end: 2.0,
                next_section: None,
                speed: 1.0,
            }],
            duration: 2.0,
            blend_in: BlendParams {
                duration: 0.0,
                curve: BlendCurve::Linear,
            },
            blend_out: BlendParams {
                duration: 0.0,
                curve: BlendCurve::Linear,
            },
            blend_out_trigger: 0.0,
            root_motion: false,
            tags: vec![],
        }
    }

    #[test]
    fn test_animator_creation() {
        let layout = make_layout();
        let animator = Animator3D::new(AssetId::NIL, 64, &layout);

        assert_eq!(animator.graph_instance.graph_id(), AssetId::NIL);
        assert_eq!(animator.speed, 1.0);
        assert!(animator.enabled);
        assert_eq!(animator.lod_level, 0);
        assert_eq!(animator.root_motion_mode, RootMotionMode::None);
        assert_eq!(animator.graph_instance.state.len(), 64);
        assert_eq!(animator.parameters.floats.len(), 1);
        assert_eq!(animator.parameters.bools.len(), 1);
        assert_eq!(animator.parameters.ints.len(), 1);
        assert_eq!(animator.parameters.triggers.len(), 1);
        assert!(animator.montage_instances.is_empty());
    }

    #[test]
    fn test_animator_from_loaded_graph_handle() {
        let layout = make_layout();
        let graph_id = AssetId::new();
        let graph = AnimationGraph {
            skeleton_id: AssetId::NIL,
            nodes: Vec::new(),
            parameter_layout: layout.clone(),
            clip_references: Vec::new(),
            max_concurrent_poses: 1,
            state_size: 12,
            state_metadata: Vec::new(),
        };
        let handle = Handle::new(graph_id);
        handle.set_loading();
        assert!(handle.set_loaded(graph));

        let animator = Animator3D::from_graph_handle(handle);

        assert_eq!(animator.graph_instance.graph_id(), graph_id);
        assert_eq!(animator.graph_instance.state.len(), 12);
        assert_eq!(animator.parameter_layout, layout);
        assert_eq!(animator.parameters.floats.len(), 1);
        assert_eq!(animator.parameters.bools.len(), 1);
        assert_eq!(animator.parameters.ints.len(), 1);
        assert_eq!(animator.parameters.triggers.len(), 1);
    }

    #[test]
    fn test_animator_from_loading_graph_handle_keeps_handle() {
        let graph_id = AssetId::new();
        let handle = Handle::new(graph_id);
        handle.set_loading();

        let animator = Animator3D::from_graph_handle(handle.clone());

        assert_eq!(animator.graph_instance.graph_id(), graph_id);
        assert!(animator.graph_instance.graph.get().is_none());

        let graph = AnimationGraph {
            skeleton_id: AssetId::NIL,
            nodes: Vec::new(),
            parameter_layout: make_layout(),
            clip_references: Vec::new(),
            max_concurrent_poses: 1,
            state_size: 8,
            state_metadata: Vec::new(),
        };
        assert!(handle.set_loaded(graph.clone()));

        let loaded = animator
            .graph_instance
            .graph
            .get()
            .expect("animator should retain the caller's handle");
        assert_eq!(loaded.state_size, graph.state_size);
    }

    #[test]
    fn test_sync_to_graph_remaps_parameters_by_name() {
        let old_layout = make_layout();
        let mut animator = Animator3D::new(AssetId::NIL, 4, &old_layout);
        assert!(animator.set_float(&old_layout, "speed", 3.5));
        assert!(animator.set_bool(&old_layout, "grounded", true));
        assert!(animator.set_int(&old_layout, "combo", 7));
        assert!(animator.set_trigger(&old_layout, "jump"));

        let mut new_layout = ParameterLayout::default();
        new_layout.float_names.insert("speed".into(), 1);
        new_layout.float_names.insert("weight".into(), 0);
        new_layout.bool_names.insert("grounded".into(), 0);
        new_layout.int_names.insert("combo".into(), 0);
        new_layout.trigger_names.insert("jump".into(), 0);

        let graph = Arc::new(AnimationGraph {
            skeleton_id: AssetId::NIL,
            nodes: Vec::new(),
            parameter_layout: new_layout.clone(),
            clip_references: Vec::new(),
            max_concurrent_poses: 1,
            state_size: 16,
            state_metadata: Vec::new(),
        });

        animator.sync_to_graph(&graph);

        assert_eq!(animator.graph_instance.state.len(), 16);
        assert_eq!(animator.parameter_layout, new_layout);
        assert_eq!(animator.parameters.floats[1], 3.5);
        assert_eq!(animator.parameters.floats[0], 0.0);
        assert!(animator.parameters.bools[0]);
        assert_eq!(animator.parameters.ints[0], 7);
        assert!(animator.parameters.triggers[0]);
    }

    #[test]
    fn test_animator_montage_play_stop() {
        let layout = make_layout();
        let mut animator = Animator3D::new(AssetId::NIL, 0, &layout);
        let montage = make_montage();

        assert!(!animator.is_montage_active("UpperBody"));

        let handle = animator.play_montage(&montage, AssetId::NIL, 1.0);
        assert!(animator.is_montage_active("UpperBody"));
        assert!(!animator.is_montage_active("LowerBody"));

        animator.montage_stop(handle);
        // stop() sets phase to BlendOut. With zero blend-out duration, the
        // next tick will transition to Finished.
        let inst = animator.montage_instances.get("UpperBody").unwrap();
        assert_eq!(inst.phase, crate::montage::MontagePhase::BlendOut);

        // Tick to process the blend-out (zero duration -> immediate finish).
        inst.clone().tick(0.016, &montage);
        // Tick via mutable reference on the actual instance.
        animator
            .montage_instances
            .get_mut("UpperBody")
            .unwrap()
            .tick(0.016, &montage);
        assert!(!animator.is_montage_active("UpperBody"));
    }

    #[test]
    fn test_animator_tag_active() {
        let layout = make_layout();
        let mut animator = Animator3D::new(AssetId::NIL, 0, &layout);

        assert!(!animator.is_tag_active("attack"));

        // Manually inject an active tag via the tracker for testing.
        let tags = vec![crate::tags::AnimationTag {
            name: "attack".to_string(),
            start_time: 0.0,
            end_time: 2.0,
            payload: crate::tags::TagPayload::None,
        }];
        animator.tag_tracker_mut().update(&tags, 0.5, 0.0);

        assert!(animator.is_tag_active("attack"));
    }

    #[test]
    fn test_pose_output_new() {
        let pose = PoseOutput::new(10);
        assert_eq!(pose.local_transforms.len(), 10);
        for bt in &pose.local_transforms {
            assert_eq!(bt.translation, glam::Vec3::ZERO);
            assert_eq!(bt.rotation, glam::Quat::IDENTITY);
            assert_eq!(bt.scale, glam::Vec3::ONE);
        }

        let pose_zero = PoseOutput::new(0);
        assert!(pose_zero.local_transforms.is_empty());
    }
}
