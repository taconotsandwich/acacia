//! [`SkeletonCollider`] component and optional `physics-2d` polygon collider
//! sync system driven by [`crate::skeleton::BoundingBoxAttachment2D`] slots.

#[cfg(feature = "physics-2d")]
use std::collections::HashSet;

#[cfg(feature = "physics-2d")]
use acacia_core::AssetId;
use acacia_core::Entity;
#[cfg(feature = "physics-2d")]
use acacia_core::Resource;
use acacia_ecs::Component;
#[cfg(feature = "physics-2d")]
use acacia_ecs::{Active, Parent, World, WorldTransform2D};
#[cfg(feature = "physics-2d")]
use acacia_physics2d::{Collider2D, ColliderShape2D};
#[cfg(feature = "physics-2d")]
use glam::Vec2;

#[cfg(feature = "physics-2d")]
use crate::skeletal_animator::Animator2D;
#[cfg(feature = "physics-2d")]
use crate::skeleton::{CustomSkinTable2D, ResolvedAttachment2D};

/// Schedule set name for syncing [`SkeletonCollider`] bounding-box polygons
/// into [`acacia_physics2d::Collider2D`].
pub const SKELETON_COLLIDER_SYNC_2D_SET: &str = "SkeletonColliderSync2D";

#[cfg(feature = "physics-2d")]
const MAX_ANCESTOR_WALK: usize = 64;

#[cfg(feature = "physics-2d")]
const INVERTIBLE_DET_EPSILON: f32 = 1e-8;

/// Synchronizes a deformed 2D skeletal [`crate::skeleton::BoundingBoxAttachment2D`]
/// polygon on `slot_name` into this entity's 2D physics polygon collider.
///
/// When `source` is `None`, the component resolves the [`Animator2D`] on the
/// same entity first, then walks the `Parent` chain upward to the nearest
/// active ancestor carrying an [`Animator2D`]. When `attachment_override` is
/// non-empty, that named attachment is resolved on `slot_name` instead of the
/// slot's current animated attachment.
#[derive(Debug, Clone, PartialEq, Eq, Default, Component, acacia_node::NodeComponent)]
#[node_component(
    key = "acacia.animation.SkeletonCollider",
    icon = acacia_node::EditorIcons::SHIELD_CHECK,
    category = Physics,
    dimension = Requires2D
)]
#[component(enableable)]
pub struct SkeletonCollider {
    #[node_component(rename = "Source", group = acacia_node::node_component::OptionalEntityRefField)]
    #[entities]
    source: Option<Entity>,
    #[node_component(rename = "SlotName", display = "Slot Name")]
    slot_name: String,
    #[node_component(rename = "AttachmentOverride", display = "Attachment Override")]
    attachment_override: String,
    #[node_component(rename = "IsTrigger", display = "Is Trigger")]
    is_trigger: bool,
}

impl SkeletonCollider {
    pub fn new(slot_name: impl Into<String>) -> Self {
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

    pub fn attachment_override(&self) -> &str {
        &self.attachment_override
    }

    pub fn set_attachment_override(&mut self, attachment_override: impl Into<String>) {
        self.attachment_override = attachment_override.into();
    }

    pub fn with_attachment_override(mut self, attachment_override: impl Into<String>) -> Self {
        self.attachment_override = attachment_override.into();
        self
    }

    pub fn is_trigger(&self) -> bool {
        self.is_trigger
    }

    pub fn set_is_trigger(&mut self, is_trigger: bool) {
        self.is_trigger = is_trigger;
    }

    pub fn with_is_trigger(mut self, is_trigger: bool) -> Self {
        self.is_trigger = is_trigger;
        self
    }
}

/// Reusable scratch buffers and disable tracking for [`skeleton_collider_sync_system`].
#[cfg(feature = "physics-2d")]
#[derive(Default)]
pub struct SkeletonColliderSyncCache {
    entries: Vec<(Entity, SkeletonCollider)>,
    seen: HashSet<Entity>,
    disabled_by_sync: HashSet<Entity>,
    vertices_scratch: Vec<Vec2>,
}

#[cfg(feature = "physics-2d")]
impl Resource for SkeletonColliderSyncCache {}

/// Deforms each active [`SkeletonCollider`]'s bounding-box slot polygon and
/// writes [`Collider2D`] only when vertices or trigger mode actually changed.
///
/// When the referenced slot has no active `BoundingBox` attachment, the
/// entity's [`Collider2D`] is disabled in place (preserving authored material
/// and collision filters) and re-enabled once a valid polygon returns.
#[cfg(feature = "physics-2d")]
pub fn skeleton_collider_sync_system(world: &mut World) {
    sync_skeleton_colliders_impl(world);
}

#[cfg(feature = "physics-2d")]
fn sync_skeleton_colliders_impl(world: &mut World) {
    let mut has_active = false;
    world.query_each::<&SkeletonCollider, Active, ()>(|_| {
        has_active = true;
    });
    let has_disabled = world
        .get_resource::<SkeletonColliderSyncCache>()
        .is_some_and(|cache| !cache.disabled_by_sync.is_empty());
    if !has_active && !has_disabled {
        return;
    }

    if world.get_resource::<SkeletonColliderSyncCache>().is_none() {
        world.insert_resource(SkeletonColliderSyncCache::default());
    }
    let (mut entries, mut seen, mut disabled_by_sync, mut vertices_scratch) = {
        let mut cache = world.resource_mut::<SkeletonColliderSyncCache>();
        (
            std::mem::take(&mut cache.entries),
            std::mem::take(&mut cache.seen),
            std::mem::take(&mut cache.disabled_by_sync),
            std::mem::take(&mut cache.vertices_scratch),
        )
    };
    entries.clear();
    seen.clear();

    world.query_each::<(Entity, &SkeletonCollider), Active, ()>(|(entity, sc)| {
        entries.push((entity, sc.clone()));
        seen.insert(entity);
    });
    disabled_by_sync.retain(|entity| seen.contains(entity));

    for &(entity, ref sc) in &entries {
        vertices_scratch.clear();
        let resolved = sample_bounding_box_vertices(world, entity, sc, &mut vertices_scratch);
        if resolved {
            apply_active_polygon(world, entity, sc.is_trigger, &vertices_scratch, &mut disabled_by_sync);
        } else if world.get_component::<Collider2D>(entity).is_some()
            && !disabled_by_sync.contains(&entity)
            && world.set_component_enabled::<Collider2D>(entity, false)
        {
            disabled_by_sync.insert(entity);
        }
    }

    let mut cache = world.resource_mut::<SkeletonColliderSyncCache>();
    cache.entries = entries;
    cache.seen = seen;
    cache.disabled_by_sync = disabled_by_sync;
    cache.vertices_scratch = vertices_scratch;
}

#[cfg(feature = "physics-2d")]
fn apply_active_polygon(
    world: &mut World,
    entity: Entity,
    is_trigger: bool,
    vertices: &[Vec2],
    disabled_by_sync: &mut HashSet<Entity>,
) {
    let existing = world.get_component::<Collider2D>(entity).map(|collider| {
        let same_shape = matches!(collider.shape(), ColliderShape2D::Polygon { vertices: cur } if cur == vertices);
        let same_trigger = collider.is_trigger() == is_trigger;
        (same_shape, same_trigger)
    });

    match existing {
        Some((same_shape, same_trigger)) => {
            if (!same_shape || !same_trigger)
                && let Some(mut collider) = world.get_component_mut::<Collider2D>(entity)
            {
                if !same_shape {
                    collider.set_shape(ColliderShape2D::Polygon {
                        vertices: vertices.to_vec(),
                    });
                }
                if !same_trigger {
                    collider.set_is_trigger(is_trigger);
                }
            }
            if disabled_by_sync.remove(&entity) {
                world.set_component_enabled::<Collider2D>(entity, true);
            }
        }
        None => {
            world.register_component::<Collider2D>("Collider2D");
            world.add_component(
                entity,
                Collider2D::default()
                    .with_shape(ColliderShape2D::Polygon {
                        vertices: vertices.to_vec(),
                    })
                    .with_is_trigger(is_trigger),
            );
            disabled_by_sync.remove(&entity);
        }
    }
}

#[cfg(feature = "physics-2d")]
fn resolve_animator_entity(world: &World, entity: Entity, source: Option<Entity>) -> Option<Entity> {
    if let Some(explicit) = source {
        return world.query_one::<&Animator2D, Active, ()>(explicit).map(|_| explicit);
    }
    if world.query_one::<&Animator2D, Active, ()>(entity).is_some() {
        return Some(entity);
    }
    let mut current = world.get_component::<Parent>(entity).map(|p| p.0);
    for _ in 0..MAX_ANCESTOR_WALK {
        let ancestor = current?;
        if world.query_one::<&Animator2D, Active, ()>(ancestor).is_some() {
            return Some(ancestor);
        }
        current = world.get_component::<Parent>(ancestor).map(|p| p.0);
    }
    None
}

#[cfg(feature = "physics-2d")]
fn sample_bounding_box_vertices(world: &World, entity: Entity, sc: &SkeletonCollider, out: &mut Vec<Vec2>) -> bool {
    if sc.slot_name.is_empty() {
        return false;
    }
    let Some(animator_entity) = resolve_animator_entity(world, entity, sc.source) else {
        return false;
    };
    let Some(animator_row) = world.query_one::<&Animator2D, Active, ()>(animator_entity) else {
        return false;
    };
    let animator = animator_row.get();
    let Some(skeleton) = animator.skeleton().get() else {
        return false;
    };
    if animator.pose().bone_count() != skeleton.bones().len() {
        return false;
    }
    let Some(slot_idx) = skeleton.slot_index(&sc.slot_name) else {
        return false;
    };
    let slot_bone = skeleton.slots()[usize::from(slot_idx)].bone;

    let skeleton_id = animator.skeleton().id();
    let skin = animator
        .skin()
        .get()
        .filter(|s| s.skeleton_id() == AssetId::NIL || s.skeleton_id() == skeleton_id);
    let custom_skins = world.get_resource::<CustomSkinTable2D>();
    let custom_skin = custom_skins
        .as_deref()
        .and_then(|table| table.get(animator.custom_skin()))
        .filter(|cs| cs.skeleton_id() == AssetId::NIL || cs.skeleton_id() == skeleton_id);

    let attachment_name = if !sc.attachment_override.is_empty() {
        sc.attachment_override.as_str()
    } else {
        match animator
            .pose()
            .slot(slot_idx)
            .and_then(|slot| slot.attachment.as_deref())
        {
            Some(name) => name,
            None => return false,
        }
    };

    let attachment = custom_skin
        .and_then(|cs| cs.attachment(slot_idx, attachment_name))
        .or_else(|| skin.as_deref().and_then(|s| s.attachment(slot_idx, attachment_name)))
        .or_else(|| skeleton.default_attachment(slot_idx, attachment_name));

    let Some(ResolvedAttachment2D::BoundingBox(bbox)) = attachment else {
        return false;
    };

    let ffd = animator.deform_state().offsets(slot_idx, attachment_name);
    if !animator.pose().deform_vertices(slot_bone, &bbox.vertices, ffd, out) {
        out.clear();
        return false;
    }
    if out.len() < 3 || !out.iter().all(|v| v.is_finite()) {
        out.clear();
        return false;
    }

    if entity != animator_entity {
        let Some(anim_world) = world.get_component::<WorldTransform2D>(animator_entity) else {
            return true;
        };
        let Some(entity_world) = world.get_component::<WorldTransform2D>(entity) else {
            return true;
        };
        let entity_affine = entity_world.affine();
        if !entity_affine.is_finite() || entity_affine.matrix2.determinant().abs() <= INVERTIBLE_DET_EPSILON {
            out.clear();
            return false;
        }
        let skeleton_to_local = entity_affine.inverse() * anim_world.affine();
        if !skeleton_to_local.is_finite() {
            out.clear();
            return false;
        }
        for vertex in out.iter_mut() {
            *vertex = skeleton_to_local.transform_point2(*vertex);
        }
    }

    true
}
