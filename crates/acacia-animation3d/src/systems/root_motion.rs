// ---------------------------------------------------------------------------
// root_motion_apply system
// ---------------------------------------------------------------------------

/// Apply root motion deltas to entity transforms.
///
/// Reads [`RootMotionDelta`] produced by animation evaluation and applies it to
/// the entity's `LocalTransform3D` according to the animator's
/// [`RootMotionMode`](crate::root_motion::RootMotionMode).
///
/// Scheduled in `Phase::PreRender` as `"RootMotionApply"`, after
/// `AnimEvaluate`.
pub fn root_motion_apply(mut query: Query<RootMotionApplyItem<'_>, IncludeInactive>) {
    for (_, (_entity, animator, delta, transform, global)) in query.iter_mut() {
        match (transform, global) {
            (Some(transform), _) => {
                apply_root_motion_to_transform(animator.root_motion_mode, delta, transform);
            }
            (None, Some(global)) => {
                apply_root_motion_to_global(animator.root_motion_mode, delta, global);
            }
            (None, None) => {}
        }
    }
}

pub fn apply_root_motion_to_transform(
    mode: RootMotionMode,
    delta: &RootMotionDelta,
    transform: &mut LocalTransform3D,
) {
    if mode != RootMotionMode::Transform {
        return;
    }

    transform.position += transform.rotation * delta.translation;
    transform.rotation = (transform.rotation * delta.rotation).normalize();
}

pub fn apply_root_motion_to_global(
    mode: RootMotionMode,
    delta: &RootMotionDelta,
    transform: &mut GlobalTransform3D,
) {
    if mode != RootMotionMode::Transform {
        return;
    }

    transform.position += transform.rotation * delta.translation;
    transform.rotation = (transform.rotation * delta.rotation).normalize();
}

/// Recompute render-visible globals after animation mutates transforms.
///
/// Socket attachments own their `GlobalTransform3D` directly, so they are treated
/// as world-space roots for this propagation pass.
pub fn animation_transform_propagate(mut query: Query<TransformPropagateItem<'_>, IncludeInactive>) {
    let mut snapshots = HashMap::new();
    let mut writable_entities = Vec::new();
    for (_, (entity, local, global, parent, socket)) in query.iter_mut() {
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

    for (_, (entity, _local, global, _parent, _socket)) in query.iter_mut() {
        let (Some(global), Some(value)) = (global, computed.get(&entity)) else {
            continue;
        };
        *global = *value;
    }
}
