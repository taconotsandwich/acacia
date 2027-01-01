use acacia_core::engine::{ToGlam, ToScript};
use std::collections::HashMap;
use std::sync::Arc;

use acacia_core::ComponentTypeId;
use acacia_ecs::system::param::Query;
use acacia_ecs::transform3d::{Transform3D, WorldTransform3D};
use acacia_ecs::world::{ComponentHook, World};
use acacia_ecs::{Active, IntoCondition, IntoSystemConfig, Parent, System, component_changed};
#[cfg(feature = "runtime-render")]
use acacia_ecs::{Deactivated, IncludeInactive};

#[cfg(feature = "runtime-render")]
use crate::components::Animator3D;
use crate::components::SocketAttachment3D;
use crate::root_motion::RootMotionDelta;
use acacia_animation_core::AnimationUpdateMode;
use acacia_animation_core::RootMotionMode;

use super::evaluation::{RootMotionApplyItem, TransformPropagateItem, TransformSnapshot, clear_root_motion};
use super::socket_attachments::entity_global_transform_from_snapshots;

// ---------------------------------------------------------------------------
// root_motion_apply system
// ---------------------------------------------------------------------------

/// Apply root motion deltas to entity transforms.
///
/// Reads [`RootMotionDelta`] produced by animation evaluation and applies it to
/// the entity's `Transform3D` according to the animator's
/// [`RootMotionMode`](acacia_animation_core::RootMotionMode).
///
/// Runs after evaluation on the animator's simulation clock, never on redraw.
pub(crate) fn root_motion_apply<const FIXED: bool>(mut query: Query<RootMotionApplyItem<'_>, Active>) {
    for (_entity, animator, mut delta, transform, global, ragdoll) in query.iter_mut() {
        if (animator.update_mode == AnimationUpdateMode::Fixed) != FIXED {
            continue;
        }
        if ragdoll.is_some_and(crate::ragdoll::RagdollControl::owns_root_motion) {
            clear_root_motion(Some(&mut delta));
            continue;
        }
        match (transform, global) {
            (Some(mut transform), _) => {
                let mut moved = *transform;
                apply_root_motion_to_transform(animator.root_motion_mode, &delta, &mut moved);
                transform.write_if_changed(moved);
            }
            (None, Some(mut global)) => {
                let mut moved = *global;
                apply_root_motion_to_global(animator.root_motion_mode, &delta, &mut moved);
                global.write_if_changed(moved);
            }
            (None, None) => {}
        }
    }
}

/// Reset the root motion of animators that became inactive, so scripts and
/// physics reading [`RootMotionDelta`] see no motion instead of the last
/// evaluated frame.
///
/// Scheduled in `Phase::PreRender` in `"AnimEvaluate"`.
#[cfg(feature = "runtime-render")]
pub(crate) fn root_motion_clear_deactivated(
    mut deltas: Query<&mut RootMotionDelta, IncludeInactive, Deactivated<Animator3D>>,
) {
    for (_, mut delta) in deltas.iter_mut() {
        *delta = RootMotionDelta::default();
    }
}

pub(super) fn apply_root_motion_to_transform(
    mode: RootMotionMode,
    delta: &RootMotionDelta,
    transform: &mut Transform3D,
) {
    if mode != RootMotionMode::Transform {
        return;
    }

    transform.set_local_position(
        (transform.local_position().to_glam() + transform.local_rotation().to_glam() * delta.translation).to_script(),
    );
    transform.set_local_rotation(
        (transform.local_rotation().to_glam() * delta.rotation)
            .normalize()
            .to_script(),
    );
}

pub(super) fn apply_root_motion_to_global(
    mode: RootMotionMode,
    delta: &RootMotionDelta,
    transform: &mut WorldTransform3D,
) {
    if mode != RootMotionMode::Transform {
        return;
    }

    *transform = acacia_ecs::engine::world_transform_3d(
        transform.position().to_glam() + transform.rotation().to_glam() * delta.translation,
        (transform.rotation().to_glam() * delta.rotation).normalize(),
        transform.scale().to_glam(),
    );
}

/// [`animation_transform_propagate`], run only when one of the components it
/// reads was added, written or made active since it last ran. Of a removal it
/// learns through [`install_detachment_hooks`].
pub(crate) fn transform_propagation() -> Box<dyn System> {
    animation_transform_propagate
        .run_if(
            component_changed::<Transform3D>()
                .or(component_changed::<WorldTransform3D>())
                .or(component_changed::<Parent>())
                .or(component_changed::<SocketAttachment3D>()),
        )
        .into_boxed_system()
}

/// Mark the local transform of a node that loses its parent or its socket, as
/// it alone places the node from then on. Losing a transform moves no node: the
/// world transform it had stays.
pub(crate) fn install_detachment_hooks(world: &mut World) {
    for type_id in [
        ComponentTypeId::of::<Parent>(),
        ComponentTypeId::of::<SocketAttachment3D>(),
    ] {
        world.on_remove(
            type_id,
            ComponentHook {
                label: "animation_transform_detachment",
                callback: Arc::new(|world, entity| {
                    if let Some(mut local) = world.get_component_mut::<Transform3D>(entity) {
                        local.mark_changed();
                    }
                }),
            },
        );
    }
}

/// Recompute render-visible globals after animation mutates transforms.
///
/// Socket attachments own their `WorldTransform3D` directly, so they are treated
/// as world-space roots for this propagation pass.
pub(crate) fn animation_transform_propagate(mut query: Query<TransformPropagateItem<'_>, Active>) {
    let mut snapshots = HashMap::new();
    let mut writable_entities = Vec::new();
    for (entity, local, global, parent, socket) in query.iter_mut() {
        let global_value = global.as_ref().map(|transform| **transform);
        if global.is_some() {
            writable_entities.push(entity);
        }
        snapshots.insert(
            entity,
            TransformSnapshot {
                local: local.copied(),
                global: global_value,
                parent: parent.map(|parent| parent.0),
                global_override: socket.is_some(),
            },
        );
    }

    let mut computed = HashMap::new();
    for entity in writable_entities {
        entity_global_transform_from_snapshots(entity, &snapshots, &mut computed, 0);
    }

    for (entity, _local, global, _parent, _socket) in query.iter_mut() {
        let (Some(mut global), Some(value)) = (global, computed.get(&entity)) else {
            continue;
        };
        global.write_if_changed(*value);
    }
}
