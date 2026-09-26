type AnimationFrameDemandItem<'a> = (Entity, &'a SkeletonRef, &'a Animator3D);

#[derive(Clone, Copy, PartialEq, Eq)]
struct AnimationFrameDemandSnapshot {
    skeleton_id: AssetId,
    graph_id: AssetId,
    parameter_revision: u64,
    montage_count: usize,
    speed_bits: u32,
    enabled: bool,
    lod_level: u8,
    root_motion_mode: RootMotionMode,
}

impl AnimationFrameDemandSnapshot {
    fn new(skeleton_ref: &SkeletonRef, animator: &Animator3D) -> Self {
        Self {
            skeleton_id: skeleton_ref.skeleton.id(),
            graph_id: animator.graph_instance.graph_id(),
            parameter_revision: animator.parameters.revision(),
            montage_count: animator.montage_instances().len(),
            speed_bits: animator.speed.to_bits(),
            enabled: animator.enabled,
            lod_level: animator.lod_level,
            root_motion_mode: animator.root_motion_mode,
        }
    }
}

#[derive(Default)]
pub struct AnimationFrameDemandCache {
    entries: HashMap<Entity, AnimationFrameDemandSnapshot>,
    seen: HashSet<Entity>,
}

impl acacia_core::Resource for AnimationFrameDemandCache {}

/// Request rendering when an animator changes or still has visible work.
///
/// Animation evaluation remains in `PreRender`; this inexpensive `LateUpdate`
/// pass is what lets an on-demand renderer sleep once every animator settles.
pub fn request_animation_frames(
    query: Query<AnimationFrameDemandItem<'_>, IncludeInactive>,
    evaluation_cache: Res<AnimationEvaluationCache>,
    mut demand_cache: ResMut<AnimationFrameDemandCache>,
    frame_demand: Res<FrameDemand>,
) {
    demand_cache.seen.clear();
    let mut frame_required = false;

    for (_, (entity, skeleton_ref, animator)) in query.iter() {
        demand_cache.seen.insert(entity);
        let snapshot = AnimationFrameDemandSnapshot::new(skeleton_ref, animator);
        let state_changed = demand_cache
            .entries
            .insert(entity, snapshot)
            .is_none_or(|previous| previous != snapshot);
        frame_required |= state_changed
            || animation_requires_another_frame(
                entity,
                skeleton_ref,
                animator,
                &evaluation_cache,
            );
    }

    let seen = std::mem::take(&mut demand_cache.seen);
    demand_cache.entries.retain(|entity, _| seen.contains(entity));
    demand_cache.seen = seen;

    if frame_required {
        frame_demand.request_frame();
    }
}

fn animation_requires_another_frame(
    entity: Entity,
    skeleton_ref: &SkeletonRef,
    animator: &Animator3D,
    evaluation_cache: &AnimationEvaluationCache,
) -> bool {
    if !animator.enabled {
        return false;
    }
    let Some(skeleton) = skeleton_ref.skeleton.get() else {
        return false;
    };
    let Some(graph) = animator.graph_instance.graph.get() else {
        return false;
    };
    evaluation_cache
        .entries
        .get(&entity)
        .is_none_or(|scratch| scratch.needs_evaluation(&skeleton, &graph, animator))
}
