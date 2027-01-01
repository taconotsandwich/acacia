use acacia_core::engine::ToGlam;
use std::collections::HashMap;
#[cfg(feature = "runtime-render")]
use std::collections::HashSet;

use acacia_core::Entity;
#[cfg(feature = "runtime-render")]
use acacia_ecs::Active;
#[cfg(feature = "runtime-render")]
use acacia_ecs::system::param::{Query, Res, ResMut};
use acacia_ecs::transform3d::{Transform3D, WorldTransform3D};
use glam::Mat4;

#[cfg(feature = "runtime-render")]
use crate::components::SocketAttachment3D;
#[cfg(feature = "runtime-render")]
use crate::skinning::compute_model_space_bone;
#[cfg(feature = "runtime-render")]
use crate::socket::{SocketAttachmentCache, SocketAttachmentSource};

use super::evaluation::TransformSnapshot;
#[cfg(feature = "runtime-render")]
use super::evaluation::{
    AnimationControllerOutputCache, SocketSourceItem, SocketSourceSnapshot, SocketSourceTransformSnapshot,
    SocketTransformItem, SocketUpdateItem,
};

// ---------------------------------------------------------------------------
// update_socket_attachments system
// ---------------------------------------------------------------------------

/// Update socket attachment transforms from skeleton bone poses.
///
/// For each entity with a [`SocketAttachment3D`], compute the model-space
/// transform of the referenced bone and apply the local offset to produce
/// the entity's world-space transform.
///
/// Scheduled in `Phase::PreRender` after root motion. The source pass snapshots
/// skeleton poses and current transforms, then the update pass writes socket
/// `WorldTransform3D`s before culling and draw-list collection. While nothing is
/// attached to a socket, no source is collected and none is kept.
#[cfg(feature = "runtime-render")]
pub(crate) fn collect_socket_attachment_sources(
    sockets: Query<&SocketAttachment3D, Active>,
    transforms: Query<SocketTransformItem<'_>, Active>,
    skeletons: Query<SocketSourceItem<'_>, Active>,
    mut cache: ResMut<SocketAttachmentCache>,
    controllers: Option<Res<AnimationControllerOutputCache>>,
) {
    if sockets.iter().next().is_none() {
        if !cache.sources.is_empty() {
            cache.sources.clear();
        }
        return;
    }

    let mut snapshots = HashMap::new();
    for (entity, local, global, parent, socket) in transforms.iter() {
        snapshots.insert(
            entity,
            SocketSourceTransformSnapshot {
                local: local.copied(),
                global: global.copied(),
                parent: parent.map(|parent| parent.0),
                socket: socket.cloned(),
            },
        );
    }

    let mut source_snapshots = HashMap::new();
    for (entity, skeleton_ref, pose) in skeletons.iter() {
        let Some(skeleton) = skeleton_ref.skeleton.get() else {
            continue;
        };
        source_snapshots.insert(
            entity,
            SocketSourceSnapshot {
                skeleton,
                pose: controllers
                    .as_deref()
                    .and_then(|controllers| controllers.controllers.get(&entity))
                    .map_or_else(|| pose.local_transforms.clone(), |controller| controller.pose.clone()),
            },
        );
    }

    cache.sources.clear();
    let mut computed = HashMap::new();
    let mut visiting = HashSet::new();
    for (entity, source) in &source_snapshots {
        let Some(global) = entity_global_transform_for_socket_sources(
            *entity,
            &snapshots,
            &source_snapshots,
            &mut computed,
            &mut visiting,
        ) else {
            continue;
        };
        cache.sources.insert(
            *entity,
            SocketAttachmentSource {
                skeleton: source.skeleton.clone(),
                pose: source.pose.clone(),
                global,
            },
        );
    }
}

#[cfg(feature = "runtime-render")]
pub(crate) fn update_socket_attachments(
    mut sockets: Query<SocketUpdateItem<'_>, Active>,
    cache: Res<SocketAttachmentCache>,
) {
    for (_entity, socket, mut global) in sockets.iter_mut() {
        let Some(source) = cache.sources.get(&socket.skeleton_entity) else {
            continue;
        };
        let Some(socket_global) = compute_socket_global_transform(source, socket) else {
            continue;
        };
        global.write_if_changed(socket_global);
    }
}

#[cfg(feature = "runtime-render")]
fn entity_global_transform_for_socket_sources(
    entity: Entity,
    snapshots: &HashMap<Entity, SocketSourceTransformSnapshot>,
    sources: &HashMap<Entity, SocketSourceSnapshot>,
    computed: &mut HashMap<Entity, WorldTransform3D>,
    visiting: &mut HashSet<Entity>,
) -> Option<WorldTransform3D> {
    if let Some(global) = computed.get(&entity) {
        return Some(*global);
    }
    if !visiting.insert(entity) {
        return None;
    }

    let result = (|| {
        let snapshot = snapshots.get(&entity)?;
        if let Some(socket) = &snapshot.socket {
            compute_socket_global_from_snapshots(socket, snapshots, sources, computed, visiting)
        } else if let Some(local) = snapshot.local {
            let local_matrix = local_transform_to_mat4(local);
            if let Some(parent) = snapshot.parent {
                let parent_global =
                    entity_global_transform_for_socket_sources(parent, snapshots, sources, computed, visiting)?;
                Some(global_transform_from_mat4(
                    global_transform_to_mat4(parent_global) * local_matrix,
                ))
            } else {
                Some(global_transform_from_mat4(local_matrix))
            }
        } else {
            snapshot.global
        }
    })();

    visiting.remove(&entity);
    if let Some(global) = result {
        computed.insert(entity, global);
    }
    result
}

#[cfg(feature = "runtime-render")]
fn compute_socket_global_from_snapshots(
    socket: &SocketAttachment3D,
    snapshots: &HashMap<Entity, SocketSourceTransformSnapshot>,
    sources: &HashMap<Entity, SocketSourceSnapshot>,
    computed: &mut HashMap<Entity, WorldTransform3D>,
    visiting: &mut HashSet<Entity>,
) -> Option<WorldTransform3D> {
    let source = sources.get(&socket.skeleton_entity)?;
    if socket.bone_index as usize >= source.skeleton.bone_count as usize {
        return None;
    }

    let skeleton_global =
        entity_global_transform_for_socket_sources(socket.skeleton_entity, snapshots, sources, computed, visiting)?;
    let bone_model = compute_model_space_bone(&source.skeleton, &source.pose, socket.bone_index);
    let offset_model = bone_model * socket.local_offset.to_mat4();
    Some(global_transform_from_mat4(
        global_transform_to_mat4(skeleton_global) * offset_model,
    ))
}

#[cfg(feature = "runtime-render")]
fn compute_socket_global_transform(
    source: &SocketAttachmentSource,
    socket: &SocketAttachment3D,
) -> Option<WorldTransform3D> {
    if socket.bone_index as usize >= source.skeleton.bone_count as usize {
        return None;
    }

    let bone_model = compute_model_space_bone(&source.skeleton, &source.pose, socket.bone_index);
    let offset_model = bone_model * socket.local_offset.to_mat4();
    Some(global_transform_from_mat4(
        global_transform_to_mat4(source.global) * offset_model,
    ))
}

pub(super) fn entity_global_transform_from_snapshots(
    entity: Entity,
    snapshots: &HashMap<Entity, TransformSnapshot>,
    computed: &mut HashMap<Entity, WorldTransform3D>,
    depth: usize,
) -> Option<WorldTransform3D> {
    if let Some(global) = computed.get(&entity) {
        return Some(*global);
    }
    if depth > snapshots.len() {
        return None;
    }

    let snapshot = snapshots.get(&entity)?;
    let result = if snapshot.global_override {
        snapshot.global
    } else if let Some(local) = snapshot.local {
        let local_matrix = local_transform_to_mat4(local);
        if let Some(parent) = snapshot.parent {
            let parent_global = entity_global_transform_from_snapshots(parent, snapshots, computed, depth + 1)?;
            Some(global_transform_from_mat4(
                global_transform_to_mat4(parent_global) * local_matrix,
            ))
        } else {
            Some(global_transform_from_mat4(local_matrix))
        }
    } else {
        snapshot.global
    };

    if let Some(global) = result {
        computed.insert(entity, global);
    }
    result
}

pub(super) fn local_transform_to_mat4(transform: Transform3D) -> Mat4 {
    Mat4::from_scale_rotation_translation(
        transform.local_scale().to_glam(),
        transform.local_rotation().to_glam(),
        transform.local_position().to_glam(),
    )
}

pub(super) fn global_transform_to_mat4(transform: WorldTransform3D) -> Mat4 {
    Mat4::from_scale_rotation_translation(
        transform.scale().to_glam(),
        transform.rotation().to_glam(),
        transform.position().to_glam(),
    )
}

fn global_transform_from_mat4(matrix: Mat4) -> WorldTransform3D {
    let (scale, rotation, position) = matrix.to_scale_rotation_translation();
    acacia_ecs::engine::world_transform_3d(position, rotation, scale)
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------
