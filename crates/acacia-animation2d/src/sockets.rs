//! 2D skeletal socket attachment (`SocketAttachment2D`) and propagation systems.
//!
//! Attaches a 2D entity to either a named bone or a named slot carrying a
//! [`crate::skeleton::PointAttachment2D`] on an [`Animator2D`], applying an
//! authored local offset and writing [`WorldTransform2D`] only when the
//! computed pose changes.

use acacia_core::engine::{ToGlam, ToScript};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use acacia_core::{AssetId, ComponentTypeId, Entity, NodePose2D, Resource};
use acacia_ecs::system::param::{Query, Res, ResMut};
use acacia_ecs::world::{ComponentHook, World};
use acacia_ecs::{Active, Component, Parent, Transform2D, WorldTransform2D, decompose_affine_2d};
use glam::{Affine2, Vec2};

use crate::skeletal_animator::Animator2D;
use crate::skeleton::{ResolvedAttachment2D, RuntimeSkinTable2D, Skeleton2D, SkeletonPose2D, Skin2D};

/// Schedule set name for 2D socket source collection.
pub const SOCKET_ATTACHMENT_SOURCES_2D_SET: &str = "SocketAttachmentSources2D";

/// Schedule set name for 2D socket world-transform writes.
pub const SOCKET_ATTACHMENTS_2D_SET: &str = "SocketAttachments2D";

/// Schedule set name for propagating 2D descendants beneath socketed entities.
pub const SOCKET_CHILD_TRANSFORMS_2D_SET: &str = "SocketChildTransforms2D";

const MAX_ANCESTOR_WALK: usize = 64;

/// Attaches a 2D entity's [`WorldTransform2D`] to a named bone or a named slot's
/// active [`crate::skeleton::PointAttachment2D`] on an [`Animator2D`].
///
/// When `source` is `None`, the socket binds to the nearest active ancestor
/// carrying an [`Animator2D`]. When `slot_name` is non-empty, the socket tracks
/// the slot's active `Point` attachment; otherwise it tracks `bone_name`.
#[derive(Debug, Clone, PartialEq, Component, acacia_node::NodeComponent)]
#[node_component(
    key = "acacia.animation.SocketAttachment2D",
    icon = acacia_node::EditorIcons::LINK,
    category = Animation,
    dimension = Requires2D
)]
#[component(enableable)]
pub struct SocketAttachment2D {
    #[node_component(rename = "Source", group = acacia_node::node_component::OptionalEntityRefField)]
    #[entities]
    source: Option<Entity>,
    #[node_component(rename = "BoneName", display = "Bone Name")]
    bone_name: String,
    #[node_component(rename = "SlotName", display = "Slot Name")]
    slot_name: String,
    #[node_component(
        rename = "OffsetPosition",
        display = "Offset Position",
        group = crate::node_descriptors::FiniteVec2ZeroKey
    )]
    offset_position: Vec2,
    #[node_component(
        rename = "OffsetRotation",
        display = "Offset Rotation",
        group = crate::node_descriptors::FiniteF32ZeroKey
    )]
    offset_rotation: f32,
    #[node_component(
        rename = "OffsetScale",
        display = "Offset Scale",
        group = crate::node_descriptors::FiniteVec2OneKey
    )]
    offset_scale: Vec2,
}

impl Default for SocketAttachment2D {
    fn default() -> Self {
        Self {
            source: None,
            bone_name: String::new(),
            slot_name: String::new(),
            offset_position: Vec2::ZERO,
            offset_rotation: 0.0,
            offset_scale: Vec2::ONE,
        }
    }
}

impl SocketAttachment2D {
    /// Creates a socket attached to `bone_name` on the nearest ancestor [`Animator2D`].
    #[cfg(test)]
    pub(crate) fn bone(bone_name: impl Into<String>) -> Self {
        Self {
            bone_name: bone_name.into(),
            ..Self::default()
        }
    }

    /// Creates a socket attached to the active `Point` attachment on `slot_name`.
    #[cfg(test)]
    pub(crate) fn point_slot(slot_name: impl Into<String>) -> Self {
        Self {
            slot_name: slot_name.into(),
            ..Self::default()
        }
    }

    pub fn source(&self) -> Option<Entity> {
        self.source
    }

    pub fn set_source(&mut self, source: Option<Entity>) {
        self.source = source;
    }

    pub fn with_source(mut self, source: Option<Entity>) -> Self {
        self.source = source;
        self
    }

    pub fn bone_name(&self) -> &str {
        &self.bone_name
    }

    pub fn set_bone_name(&mut self, bone_name: impl Into<String>) {
        self.bone_name = bone_name.into();
    }

    pub fn with_bone_name(mut self, bone_name: impl Into<String>) -> Self {
        self.bone_name = bone_name.into();
        self
    }

    pub fn slot_name(&self) -> &str {
        &self.slot_name
    }

    pub fn set_slot_name(&mut self, slot_name: impl Into<String>) {
        self.slot_name = slot_name.into();
    }

    pub fn with_slot_name(mut self, slot_name: impl Into<String>) -> Self {
        self.slot_name = slot_name.into();
        self
    }

    pub fn offset_position(&self) -> Vec2 {
        self.offset_position
    }

    pub fn set_offset_position(&mut self, position: Vec2) {
        if position.is_finite() {
            self.offset_position = position;
        }
    }

    pub fn with_offset_position(mut self, position: Vec2) -> Self {
        self.set_offset_position(position);
        self
    }

    pub fn offset_rotation(&self) -> f32 {
        self.offset_rotation
    }

    pub fn set_offset_rotation(&mut self, rotation: f32) {
        if rotation.is_finite() {
            self.offset_rotation = rotation;
        }
    }

    pub fn with_offset_rotation(mut self, rotation: f32) -> Self {
        self.set_offset_rotation(rotation);
        self
    }

    pub fn offset_scale(&self) -> Vec2 {
        self.offset_scale
    }

    pub fn set_offset_scale(&mut self, scale: Vec2) {
        if scale.is_finite() {
            self.offset_scale = scale;
        }
    }

    pub fn with_offset_scale(mut self, scale: Vec2) -> Self {
        self.set_offset_scale(scale);
        self
    }

    pub fn local_offset(&self) -> NodePose2D {
        NodePose2D::new(
            self.offset_position.to_script(),
            self.offset_rotation,
            self.offset_scale.to_script(),
        )
    }

    pub fn set_local_offset(&mut self, offset: NodePose2D) {
        if offset.position.is_finite() && offset.rotation.is_finite() && offset.scale.is_finite() {
            self.offset_position = offset.position.to_glam();
            self.offset_rotation = offset.rotation;
            self.offset_scale = offset.scale.to_glam();
        }
    }

    pub fn with_local_offset(mut self, offset: NodePose2D) -> Self {
        self.set_local_offset(offset);
        self
    }
}

#[derive(Clone)]
struct TransformSnapshot2D {
    local: Option<Transform2D>,
    global: Option<WorldTransform2D>,
    parent: Option<Entity>,
    socket: Option<SocketAttachment2D>,
}

#[derive(Clone)]
struct SocketAnimatorSnapshot2D {
    skeleton: Arc<Skeleton2D>,
    skin: Option<Arc<Skin2D>>,
    runtime_skin: crate::skeleton::RuntimeSkinHandle2D,
    skeleton_id: AssetId,
    pose: SkeletonPose2D,
}

/// Reusable scratch cache for 2D socket evaluation and child transform propagation.
#[derive(Default)]
pub struct SocketAttachmentCache2D {
    transforms: HashMap<Entity, TransformSnapshot2D>,
    animators: HashMap<Entity, SocketAnimatorSnapshot2D>,
    socket_entities: Vec<Entity>,
    computed: HashMap<Entity, WorldTransform2D>,
    computed_sockets: HashMap<Entity, WorldTransform2D>,
    visiting: HashSet<Entity>,
    child_writable: Vec<Entity>,
}

impl Resource for SocketAttachmentCache2D {}

/// Installs the removal hook that marks a node's [`Transform2D`] changed when
/// its [`SocketAttachment2D`] is removed so standard propagation resumes control.
pub(crate) fn install_socket_detachment_hook_2d(world: &mut World) {
    world.on_remove(
        ComponentTypeId::of::<SocketAttachment2D>(),
        ComponentHook {
            label: "animation_2d_socket_detachment",
            callback: Arc::new(|world, entity| {
                if let Some(mut local) = world.get_component_mut::<Transform2D>(entity) {
                    local.mark_changed();
                }
            }),
        },
    );
}

type TransformQueryItem<'a> = (
    Entity,
    Option<&'a Transform2D>,
    Option<&'a WorldTransform2D>,
    Option<&'a Parent>,
    Option<&'a SocketAttachment2D>,
);

/// Snapshots active 2D skeletal poses and resolves every active
/// [`SocketAttachment2D`]'s target [`WorldTransform2D`], including nested
/// socket chains and ancestor-resolved sources.
pub fn collect_socket_attachment_2d_sources(
    sockets: Query<'_, Entity, Active, acacia_ecs::With<SocketAttachment2D>>,
    transforms: Query<'_, TransformQueryItem<'_>, Active>,
    animators: Query<'_, (Entity, &'static Animator2D), Active>,
    runtime_skins: Option<Res<'_, RuntimeSkinTable2D>>,
    mut cache: ResMut<'_, SocketAttachmentCache2D>,
) {
    if sockets.iter().next().is_none() {
        if !cache.computed_sockets.is_empty() {
            let c = &mut *cache;
            c.computed_sockets.clear();
            c.transforms.clear();
            c.animators.clear();
            c.socket_entities.clear();
            c.computed.clear();
        }
        return;
    }

    let c = &mut *cache;
    c.transforms.clear();
    c.animators.clear();
    c.socket_entities.clear();
    c.computed.clear();
    c.computed_sockets.clear();
    c.visiting.clear();

    for (entity, local, global, parent, socket) in transforms.iter() {
        if socket.is_some() {
            c.socket_entities.push(entity);
        }
        c.transforms.insert(
            entity,
            TransformSnapshot2D {
                local: local.copied(),
                global: global.copied(),
                parent: parent.map(|p| p.0),
                socket: socket.cloned(),
            },
        );
    }

    for (entity, animator) in animators.iter() {
        let Some(skeleton) = animator.skeleton().get() else {
            continue;
        };
        if animator.pose().bone_count() != skeleton.bones().len() {
            continue;
        }
        let skeleton_id = animator.skeleton().id();
        let skin = animator
            .skin()
            .get()
            .filter(|s| s.skeleton_id() == AssetId::NIL || s.skeleton_id() == skeleton_id);
        c.animators.insert(
            entity,
            SocketAnimatorSnapshot2D {
                skeleton,
                skin,
                runtime_skin: animator.runtime_skin(),
                skeleton_id,
                pose: animator.pose().clone(),
            },
        );
    }

    let runtime_skins_ref = runtime_skins.as_deref();
    for i in 0..c.socket_entities.len() {
        let entity = c.socket_entities[i];
        if let Some(world_pose) = resolve_entity_world_2d(
            entity,
            &c.transforms,
            &c.animators,
            runtime_skins_ref,
            &mut c.computed,
            &mut c.visiting,
        ) {
            c.computed_sockets.insert(entity, world_pose);
        }
    }
}

/// Applies computed socket world poses to active [`SocketAttachment2D`] entities,
/// leaving unchanged [`WorldTransform2D`] components unmarked.
pub fn update_socket_attachments_2d(
    mut sockets: Query<'_, (Entity, &'static SocketAttachment2D, &'static mut WorldTransform2D), Active>,
    cache: Res<'_, SocketAttachmentCache2D>,
) {
    if cache.computed_sockets.is_empty() {
        return;
    }
    for (entity, _socket, mut global) in sockets.iter_mut() {
        if let Some(&target) = cache.computed_sockets.get(&entity) {
            global.write_if_changed(target);
        }
    }
}

type PropagateSocketChildItem<'a> = (
    Entity,
    Option<&'a Transform2D>,
    Option<&'a mut WorldTransform2D>,
    Option<&'a Parent>,
    Option<&'a SocketAttachment2D>,
);

/// Recomputes [`WorldTransform2D`] for active 2D descendants of socketed
/// entities while treating socketed nodes as world-space roots.
pub fn propagate_socket_children_2d(
    mut query: Query<'_, PropagateSocketChildItem<'_>, Active>,
    mut cache: ResMut<'_, SocketAttachmentCache2D>,
) {
    if cache.computed_sockets.is_empty() {
        return;
    }

    let c = &mut *cache;
    c.transforms.clear();
    c.child_writable.clear();
    c.computed.clear();
    c.visiting.clear();

    for (entity, local, global, parent, socket) in query.iter_mut() {
        let global_val = global.as_ref().map(|g| **g);
        if global.is_some() && socket.is_none() && parent.is_some() {
            c.child_writable.push(entity);
        }
        c.transforms.insert(
            entity,
            TransformSnapshot2D {
                local: local.copied(),
                global: global_val,
                parent: parent.map(|p| p.0),
                socket: socket.cloned(),
            },
        );
    }

    for i in 0..c.child_writable.len() {
        let entity = c.child_writable[i];
        if has_socket_ancestor(entity, &c.transforms) {
            resolve_child_world_2d(entity, &c.transforms, &mut c.computed, &mut c.visiting);
        }
    }

    for (entity, _local, global, _parent, socket) in query.iter_mut() {
        if socket.is_some() {
            continue;
        }
        if let (Some(mut global), Some(&value)) = (global, c.computed.get(&entity)) {
            global.write_if_changed(value);
        }
    }
}

fn has_socket_ancestor(entity: Entity, snapshots: &HashMap<Entity, TransformSnapshot2D>) -> bool {
    let mut current = snapshots.get(&entity).and_then(|s| s.parent);
    for _ in 0..MAX_ANCESTOR_WALK {
        let Some(ancestor) = current else {
            return false;
        };
        let Some(snap) = snapshots.get(&ancestor) else {
            return false;
        };
        if snap.socket.is_some() {
            return true;
        }
        current = snap.parent;
    }
    false
}

fn resolve_child_world_2d(
    entity: Entity,
    snapshots: &HashMap<Entity, TransformSnapshot2D>,
    computed: &mut HashMap<Entity, WorldTransform2D>,
    visiting: &mut HashSet<Entity>,
) -> Option<WorldTransform2D> {
    if let Some(&cached) = computed.get(&entity) {
        return Some(cached);
    }
    if !visiting.insert(entity) {
        return None;
    }

    let result = (|| {
        let snap = snapshots.get(&entity)?;
        if snap.socket.is_some() {
            return snap.global;
        }
        if let Some(local) = snap.local {
            if let Some(parent) = snap.parent
                && let Some(parent_world) = resolve_child_world_2d(parent, snapshots, computed, visiting)
            {
                return Some(parent_world.combined_with_local(&local));
            }
            return Some(local.to_world());
        }
        snap.global
    })();

    visiting.remove(&entity);
    if let Some(world_pose) = result {
        computed.insert(entity, world_pose);
    }
    result
}

fn resolve_socket_animator_entity(
    socket_entity: Entity,
    socket: &SocketAttachment2D,
    snapshots: &HashMap<Entity, TransformSnapshot2D>,
    animators: &HashMap<Entity, SocketAnimatorSnapshot2D>,
) -> Option<Entity> {
    if let Some(explicit) = socket.source {
        return animators.contains_key(&explicit).then_some(explicit);
    }
    let mut current = snapshots.get(&socket_entity).and_then(|s| s.parent);
    for _ in 0..MAX_ANCESTOR_WALK {
        let ancestor = current?;
        if animators.contains_key(&ancestor) {
            return Some(ancestor);
        }
        current = snapshots.get(&ancestor).and_then(|s| s.parent);
    }
    None
}

fn resolve_entity_world_2d(
    entity: Entity,
    snapshots: &HashMap<Entity, TransformSnapshot2D>,
    animators: &HashMap<Entity, SocketAnimatorSnapshot2D>,
    runtime_skins: Option<&RuntimeSkinTable2D>,
    computed: &mut HashMap<Entity, WorldTransform2D>,
    visiting: &mut HashSet<Entity>,
) -> Option<WorldTransform2D> {
    if let Some(&cached) = computed.get(&entity) {
        return Some(cached);
    }
    if !visiting.insert(entity) {
        return None;
    }

    let result = (|| {
        let snap = snapshots.get(&entity)?;
        if let Some(socket) = &snap.socket {
            return compute_socket_world_transform(
                entity,
                socket,
                snapshots,
                animators,
                runtime_skins,
                computed,
                visiting,
            );
        }
        if let Some(local) = snap.local {
            if let Some(parent) = snap.parent
                && let Some(parent_world) =
                    resolve_entity_world_2d(parent, snapshots, animators, runtime_skins, computed, visiting)
            {
                return Some(parent_world.combined_with_local(&local));
            }
            return Some(local.to_world());
        }
        snap.global
    })();

    visiting.remove(&entity);
    if let Some(world_pose) = result {
        computed.insert(entity, world_pose);
    }
    result
}

fn compute_socket_world_transform(
    socket_entity: Entity,
    socket: &SocketAttachment2D,
    snapshots: &HashMap<Entity, TransformSnapshot2D>,
    animators: &HashMap<Entity, SocketAnimatorSnapshot2D>,
    runtime_skins: Option<&RuntimeSkinTable2D>,
    computed: &mut HashMap<Entity, WorldTransform2D>,
    visiting: &mut HashSet<Entity>,
) -> Option<WorldTransform2D> {
    let animator_entity = resolve_socket_animator_entity(socket_entity, socket, snapshots, animators)?;
    let animator = animators.get(&animator_entity)?;
    let animator_world =
        resolve_entity_world_2d(animator_entity, snapshots, animators, runtime_skins, computed, visiting)
            .unwrap_or_else(WorldTransform2D::identity);

    let offset = socket.local_offset();
    let offset_affine = offset.to_matrix().to_glam();

    if !socket.slot_name.is_empty() {
        let slot_idx = animator.skeleton.slot_index(&socket.slot_name)?;
        let slot_bone = animator.skeleton.slots()[usize::from(slot_idx)].bone;
        let runtime_skin = runtime_skins
            .and_then(|table| table.get(animator.runtime_skin))
            .filter(|cs| cs.skeleton_id() == AssetId::NIL || cs.skeleton_id() == animator.skeleton_id);
        let attachment = animator.pose.resolve_slot_attachment(
            &animator.skeleton,
            slot_idx,
            animator.skin.as_deref(),
            runtime_skin.as_deref(),
        )?;
        let ResolvedAttachment2D::Point(point) = attachment else {
            return None;
        };
        let (pt_pos, pt_rot) = animator.pose.compute_point_pose(slot_bone, *point)?;
        let combined =
            animator_world.to_matrix().to_glam() * Affine2::from_angle_translation(pt_rot, pt_pos) * offset_affine;
        if !combined.is_finite() {
            return None;
        }
        let flip_y = (animator_world.scale().y < 0.0) != (offset.scale.y < 0.0);
        let (scale, rotation, position) = decompose_affine_2d(combined, flip_y);
        return Some(acacia_ecs::engine::world_transform_2d(position, rotation, scale));
    }

    if !socket.bone_name.is_empty() {
        let bone_idx = animator.skeleton.bone_index(&socket.bone_name)?;
        let bone_world = animator.pose.bone_world_affine_in_entity(bone_idx, &animator_world)?;
        let combined = bone_world * offset_affine;
        if !combined.is_finite() {
            return None;
        }
        let flip_y = ((animator_world.scale().y < 0.0) != animator.pose.flip_y()) != (offset.scale.y < 0.0);
        let (scale, rotation, position) = decompose_affine_2d(combined, flip_y);
        return Some(acacia_ecs::engine::world_transform_2d(position, rotation, scale));
    }

    None
}
