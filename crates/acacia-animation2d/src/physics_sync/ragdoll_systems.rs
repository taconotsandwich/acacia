//! Fixed-step 2D ragdoll preparation, kinematic body drive, and dynamic pose
//! writeback systems coupled with `acacia-physics2d`.

use acacia_core::engine::{ToGlam, ToScript};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use acacia_animation_core::AnimationUpdateMode;
use acacia_core::{BodyType, Entity, Resource};
use acacia_ecs::system::param::{Query, Res, ResMut};
use acacia_ecs::{Active, FixedTimestep, IncludeInactive, Parent, Transform2D, World, WorldTransform2D};
use acacia_physics2d::{PhysicsWorlds2D, Rigidbody2D, WorldId2D};
use glam::{Affine2, Vec2};

use crate::skeletal_animator::Animator2D;
use crate::skeleton::{BonePose2D, Skeleton2D};

use super::ragdoll::{
    RagdollBodyTarget2D, RagdollControl2D, RagdollError2D, RagdollMapping2D, RagdollMode2D, blend_physics_pose_2d_into,
    is_invertible_affine,
};

/// Schedule set name for 2D ragdoll preparation (before `AnimEvaluate2D` and `PhysicsSync2D`).
pub const ANIM_RAGDOLL_PREPARE_2D_SET: &str = "AnimationRagdollPrepare2D";

/// Schedule set name for driving kinematic 2D ragdoll bodies (after `PhysicsSync2D`, before `PhysicsStep2D`).
pub const ANIM_PHYSICS_DRIVE_2D_SET: &str = "AnimationPhysicsDrive2D";

/// Schedule set name for blending dynamic 2D ragdoll poses back into [`Animator2D`]
/// (after `PhysicsWriteback2D`, before `PhysicsPublishEvents2D`).
pub const ANIM_PHYSICS_BLEND_2D_SET: &str = "AnimationPhysicsBlend2D";

#[derive(Default)]
struct PhysicsPoseScratch2D {
    animated_locals: Vec<BonePose2D>,
    targets: Vec<RagdollBodyTarget2D>,
    blended_locals: Vec<BonePose2D>,
    blended_world_affines: Vec<Affine2>,
    ready: bool,
}

/// Reusable scratch state shared across the three fixed-step 2D ragdoll systems.
#[derive(Default)]
pub struct AnimationPhysicsCache2D {
    entries: HashMap<Entity, PhysicsPoseScratch2D>,
    body_info: HashMap<Entity, (BodyType, WorldId2D)>,
    body_targets: BTreeMap<Entity, Option<(WorldId2D, Vec2, f32)>>,
    controlled_ready: HashSet<Entity>,
}

impl Resource for AnimationPhysicsCache2D {}

impl AnimationPhysicsCache2D {
    /// Clears any cached ragdoll scratch for `entity` after a checkpoint restore.
    pub(crate) fn clear_entity(&mut self, entity: Entity) {
        self.entries.remove(&entity);
        self.controlled_ready.remove(&entity);
    }
}

struct ControlPlan2D {
    entity: Entity,
    control: RagdollControl2D,
    control_changed: bool,
    shift: Vec2,
    skeleton: Arc<Skeleton2D>,
    bodies: Vec<(Entity, BodyType, Option<WorldTransform2D>)>,
}

/// Captures rest placements/offsets, validates ownership, advances ragdoll
/// transitions, handles recovery root reanchoring, and switches mapped bodies
/// between `BodyType::Kinematic` and `BodyType::Dynamic` before `PhysicsSync2D`.
pub fn animation_prepare_ragdolls_2d(world: &mut World) {
    prepare_ragdolls_2d_impl(world);
}

fn prepare_ragdolls_2d_impl(world: &mut World) {
    if world.get_resource::<AnimationPhysicsCache2D>().is_none() {
        world.insert_resource(AnimationPhysicsCache2D::default());
    } else if world
        .get_resource::<AnimationPhysicsCache2D>()
        .is_some_and(|cache| !cache.controlled_ready.is_empty())
    {
        world.resource_mut::<AnimationPhysicsCache2D>().controlled_ready.clear();
    }

    let dt = world
        .get_resource::<FixedTimestep>()
        .map(|fixed| fixed.fixed_delta_secs);
    let Some(dt) = dt.filter(|&dt| dt.is_finite() && dt > 0.0) else {
        return;
    };
    if world.get_resource::<PhysicsWorlds2D>().is_none() {
        return;
    }

    place_bodies_2d(world);

    let mut entities = Vec::new();
    world.query_each::<(Entity, &RagdollMapping2D, &Animator2D), Active, ()>(|(entity, _, _)| {
        entities.push(entity);
    });
    if entities.is_empty() {
        return;
    }

    let mut owners = HashMap::<Entity, usize>::new();
    for &entity in &entities {
        if let Some(mapping) = world.get_component::<RagdollMapping2D>(entity) {
            for entry in mapping.bones() {
                if let Some(body) = entry.body_entity {
                    *owners.entry(body).or_default() += 1;
                }
            }
        }
    }

    let mut plans = Vec::new();
    for entity in entities {
        let ready_to_plan = {
            let Some(mapping) = world.get_component::<RagdollMapping2D>(entity) else {
                continue;
            };
            let Some(animator) = world.get_component::<Animator2D>(entity) else {
                continue;
            };
            if !mapping.has_body_placements() || animator.update_mode() != AnimationUpdateMode::Fixed {
                continue;
            }
            let Some(skeleton) = animator.skeleton().get() else {
                continue;
            };
            skeleton
        };
        if derive_body_offsets_2d(world, entity, &ready_to_plan).is_err() {
            continue;
        }
        if let Ok(plan) = build_control_plan_2d(world, entity, ready_to_plan, &owners, dt) {
            plans.push(plan);
        }
    }

    let shifted = plans.iter().any(|plan| plan.shift != Vec2::ZERO);
    for plan in &plans {
        if plan.shift != Vec2::ZERO {
            reanchor_controller_2d(world, plan);
        }
        if plan.control_changed
            && let Some(mut mapping) = world.get_component_mut::<RagdollMapping2D>(plan.entity)
        {
            mapping.set_control(plan.control);
        }
    }
    if shifted {
        world.propagate_transforms_2d();
    }

    for plan in &plans {
        for &(body, desired_type, snap_world) in &plan.bodies {
            let needs_type = world
                .get_component::<Rigidbody2D>(body)
                .is_some_and(|rb| rb.body_type() != desired_type);
            if needs_type && let Some(mut rb) = world.get_component_mut::<Rigidbody2D>(body) {
                rb.set_body_type(desired_type);
            }
            if let Some(target_world) = snap_world
                && let Some(mut world_tf) = world.get_component_mut::<WorldTransform2D>(body)
            {
                world_tf.write_if_changed(target_world);
            }
        }
    }
    for plan in &plans {
        for &(body, _, snap_world) in &plan.bodies {
            if let Some(target_world) = snap_world {
                let parent_world = parent_world_2d(world, body);
                if let Some(mut local) = world.get_component_mut::<Transform2D>(body) {
                    let mut updated = *local;
                    updated.set_world_pose(&parent_world, &target_world);
                    local.write_if_changed(updated);
                }
            }
        }
    }

    if !plans.is_empty() {
        let mut cache = world.resource_mut::<AnimationPhysicsCache2D>();
        cache.controlled_ready.extend(plans.iter().map(|plan| plan.entity));
    }
}

fn place_bodies_2d(world: &mut World) {
    let mut unplaced = Vec::new();
    world.query_each::<(Entity, &RagdollMapping2D), IncludeInactive, ()>(|(activity, (entity, mapping))| {
        if !mapping.bones().is_empty() && !mapping.has_body_placements() {
            unplaced.push((entity, activity));
        }
    });
    if unplaced.is_empty() {
        return;
    }
    if unplaced.iter().any(|(_, activity)| activity.is_active()) {
        world.propagate_transforms_2d();
    }
    for (entity, _) in unplaced {
        let Some(mut mapping) = world.get_component::<RagdollMapping2D>(entity).map(|m| m.clone()) else {
            continue;
        };
        let prev = mapping.clone();
        let _ = mapping.place_bodies(
            world
                .get_component::<WorldTransform2D>(entity)
                .map(|g| g.to_matrix().to_glam()),
            |body| {
                world
                    .get_component::<WorldTransform2D>(body)
                    .map(|b| b.to_matrix().to_glam())
            },
        );
        if mapping != prev
            && let Some(mut slot) = world.get_component_mut::<RagdollMapping2D>(entity)
        {
            *slot = mapping;
        }
    }
}

fn derive_body_offsets_2d(world: &mut World, entity: Entity, skeleton: &Skeleton2D) -> Result<(), RagdollError2D> {
    let offsets = {
        let mapping = world
            .get_component::<RagdollMapping2D>(entity)
            .ok_or(RagdollError2D::EmptyMapping)?;
        if mapping.has_body_offsets() {
            return Ok(());
        }
        mapping.rest_body_offsets(skeleton)?
    };
    if let Some(mut mapping) = world.get_component_mut::<RagdollMapping2D>(entity) {
        mapping.set_body_offsets(offsets);
    }
    Ok(())
}

fn build_control_plan_2d(
    world: &World,
    entity: Entity,
    skeleton: Arc<Skeleton2D>,
    owners: &HashMap<Entity, usize>,
    dt: f32,
) -> Result<ControlPlan2D, RagdollError2D> {
    let mapping = world
        .get_component::<RagdollMapping2D>(entity)
        .ok_or(RagdollError2D::EmptyMapping)?;
    if world.get_component::<Rigidbody2D>(entity).is_some() {
        return Err(RagdollError2D::UnavailableBody(entity));
    }
    let animator = world
        .get_component::<Animator2D>(entity)
        .ok_or(RagdollError2D::MissingSkeleton)?;
    let global = world
        .get_component::<WorldTransform2D>(entity)
        .ok_or(RagdollError2D::InvalidTransform("missing controller transform"))?;
    let controller_affine = global.to_matrix().to_glam();
    if !is_invertible_affine(controller_affine) {
        return Err(RagdollError2D::InvalidTransform("controller"));
    }

    let original_control = mapping.control();
    let mut control = original_control;
    match mapping.mode() {
        RagdollMode2D::Ragdoll if control.target_weight() == 0.0 => {
            control.begin_transition(true, 0.0);
        }
        RagdollMode2D::Animated if control.target_weight() > 0.0 => {
            control.begin_transition(false, mapping.blend_duration());
        }
        _ => {}
    }

    let cache = world.resource::<AnimationPhysicsCache2D>();
    let was_simulating = control.simulating();
    let mut shift = Vec2::ZERO;
    if control.take_recovery()
        && let Some(root_idx) = mapping.resolved_recovery_root_index(&skeleton)
        && let Some(scratch) = cache.entries.get(&entity)
        && scratch.animated_locals.len() == skeleton.bones().len()
        && animator.pose().bone_count() == skeleton.bones().len()
    {
        let mut animated_pose = animator.pose().clone();
        animated_pose
            .local_poses_mut()
            .copy_from_slice(&scratch.animated_locals);
        animated_pose.evaluate_world_transforms(&skeleton);
        if let (Some(visible), Some(animated)) = (
            animator.pose().bone_world_affine(root_idx),
            animated_pose.bone_world_affine(root_idx),
        ) {
            shift = controller_affine.transform_vector2(visible.translation - animated.translation);
            if !shift.is_finite() {
                shift = Vec2::ZERO;
            }
        }
    }

    let pose_ready =
        cache.entries.get(&entity).is_some_and(|s| s.ready) && animator.pose().bone_count() == skeleton.bones().len();
    if pose_ready {
        control.advance(dt);
    }

    let entering = !was_simulating && control.simulating();
    let mut targets = Vec::new();
    let target_pose_ready = animator.pose().bone_count() == skeleton.bones().len();
    if target_pose_ready {
        mapping.body_targets_into(
            &skeleton,
            animator.pose(),
            controller_affine,
            control.weight(),
            &mut targets,
        )?;
    } else {
        mapping.validate(&skeleton)?;
    }

    let worlds = world.resource::<PhysicsWorlds2D>();
    let mut bodies = Vec::with_capacity(mapping.bones().len());
    for (row, entry) in mapping.bones().iter().enumerate() {
        let Some(body) = entry.body_entity else {
            return Err(RagdollError2D::MissingBody(entry.bone_name.clone()));
        };
        let Some(rb_row) = world.query_one::<&Rigidbody2D, Active, ()>(body) else {
            return Err(RagdollError2D::UnavailableBody(body));
        };
        if owners.get(&body) != Some(&1)
            || rb_row.get().body_type() == BodyType::Static
            || world.get_component::<Transform2D>(body).is_none()
        {
            return Err(RagdollError2D::UnavailableBody(body));
        }
        let body_global = world
            .get_component::<WorldTransform2D>(body)
            .map(|g| *g)
            .ok_or(RagdollError2D::UnavailableBody(body))?;
        let dynamic = control.simulating() && entry.physics_weight > 0.0;
        let preserve = target_pose_ready && (entering || (shift != Vec2::ZERO && was_simulating));
        let snap_world = if preserve {
            let simulated = (!entering)
                .then(|| {
                    worlds
                        .get(WorldId2D(rb_row.get().world_id()))
                        .and_then(|pw| pw.body_pose(body))
                })
                .flatten();
            let (pos, angle) = simulated.unwrap_or((targets[row].target_pos.to_script(), targets[row].target_angle));
            Some(acacia_ecs::engine::world_transform_2d(
                pos.to_glam(),
                angle,
                body_global.scale().to_glam(),
            ))
        } else {
            None
        };
        bodies.push((
            body,
            if dynamic {
                BodyType::Dynamic
            } else {
                BodyType::Kinematic
            },
            snap_world,
        ));
    }

    Ok(ControlPlan2D {
        entity,
        control,
        control_changed: control != original_control,
        shift,
        skeleton,
        bodies,
    })
}

fn parent_world_2d(world: &World, entity: Entity) -> WorldTransform2D {
    world
        .get_component::<Parent>(entity)
        .and_then(|parent| world.get_component::<WorldTransform2D>(parent.0))
        .map_or_else(WorldTransform2D::identity, |g| *g)
}

fn reanchor_controller_2d(world: &mut World, plan: &ControlPlan2D) {
    let entity = plan.entity;
    let Some(global) = world.get_component::<WorldTransform2D>(entity).map(|g| *g) else {
        return;
    };
    let global_affine = global.to_matrix().to_glam();
    if !is_invertible_affine(global_affine) {
        return;
    }
    let local_shift = global_affine.inverse().transform_vector2(plan.shift);
    let moved_global = acacia_ecs::engine::world_transform_2d(
        global.position().to_glam() + plan.shift,
        global.rotation(),
        global.scale().to_glam(),
    );
    let parent_world = parent_world_2d(world, entity);
    if let Some(mut local) = world.get_component_mut::<Transform2D>(entity) {
        let mut updated = *local;
        updated.set_world_pose(&parent_world, &moved_global);
        local.write_if_changed(updated);
    }
    if let Some(mut gt) = world.get_component_mut::<WorldTransform2D>(entity) {
        gt.write_if_changed(moved_global);
    }
    if let Some(mut animator) = world.get_component_mut::<Animator2D>(entity)
        && animator.pose().bone_count() == plan.skeleton.bones().len()
    {
        let pose = animator.pose_mut();
        for (idx, bone) in plan.skeleton.bones().iter().enumerate() {
            if bone.parent.is_none()
                && let Some(mut lp) = pose.bone_local_pose(idx as u16)
            {
                lp.trs.position -= local_shift.to_script();
                let _ = pose.set_bone_local_pose(idx as u16, lp);
            }
        }
        pose.evaluate_world_transforms(&plan.skeleton);
    }
}

type DriveControllerQuery<'w> = Query<
    'w,
    (
        Entity,
        &'static Animator2D,
        &'static RagdollMapping2D,
        &'static WorldTransform2D,
    ),
    Active,
>;

/// Drives kinematic 2D ragdoll bodies toward their animated bone poses via
/// `PhysicsWorld2D::move_position` and `move_rotation` before `PhysicsStep2D`.
pub fn animation_drive_physics_2d(
    controllers: DriveControllerQuery<'_>,
    bodies: Query<'_, (Entity, &'static Rigidbody2D), Active>,
    mut worlds: Option<ResMut<'_, PhysicsWorlds2D>>,
    mut cache: ResMut<'_, AnimationPhysicsCache2D>,
) {
    let Some(worlds) = worlds.as_deref_mut() else {
        if !cache.entries.is_empty() || !cache.body_info.is_empty() || !cache.body_targets.is_empty() {
            let c = &mut *cache;
            c.entries.clear();
            c.body_info.clear();
            c.body_targets.clear();
        }
        return;
    };

    if cache.controlled_ready.is_empty() {
        if !cache.entries.is_empty() || !cache.body_info.is_empty() || !cache.body_targets.is_empty() {
            let c = &mut *cache;
            c.entries.clear();
            c.body_info.clear();
            c.body_targets.clear();
        }
        return;
    }

    let AnimationPhysicsCache2D {
        entries,
        body_info,
        body_targets,
        controlled_ready,
    } = &mut *cache;
    body_info.clear();
    body_info.extend(
        bodies
            .iter()
            .map(|(e, rb)| (e, (rb.body_type(), WorldId2D(rb.world_id())))),
    );
    body_targets.clear();

    let mut seen = HashSet::new();
    for (entity, animator, mapping, global) in controllers.iter() {
        if !controlled_ready.contains(&entity) {
            continue;
        }
        let Some(skeleton) = animator.skeleton().get() else {
            continue;
        };
        if animator.pose().bone_count() != skeleton.bones().len() {
            continue;
        }
        if mapping
            .bones()
            .iter()
            .any(|entry| entry.body_entity.is_none_or(|b| !body_info.contains_key(&b)))
        {
            continue;
        }
        seen.insert(entity);
        let scratch = entries.entry(entity).or_default();
        scratch.ready = false;
        if mapping
            .body_targets_into(
                &skeleton,
                animator.pose(),
                global.to_matrix().to_glam(),
                mapping.blend_weight(),
                &mut scratch.targets,
            )
            .is_err()
        {
            continue;
        }
        scratch.animated_locals.clear();
        scratch.animated_locals.extend_from_slice(animator.pose().local_poses());
        scratch.ready = true;

        for target in &scratch.targets {
            let Some(&(_, world_id)) = body_info.get(&target.body_entity) else {
                continue;
            };
            let target_pose = (world_id, target.target_pos, target.target_angle);
            match body_targets.entry(target.body_entity) {
                std::collections::btree_map::Entry::Vacant(slot) => {
                    slot.insert(Some(target_pose));
                }
                std::collections::btree_map::Entry::Occupied(mut slot) => {
                    slot.insert(None);
                }
            }
        }
    }
    entries.retain(|entity, _| seen.contains(entity));

    for (&body, target) in body_targets.iter() {
        if let (Some(&(BodyType::Kinematic, _)), Some((world_id, pos, angle))) = (body_info.get(&body), target)
            && let Some(world) = worlds.get_mut(*world_id)
        {
            world.move_position(body, pos.to_script());
            world.move_rotation(body, *angle);
        }
    }
}

/// Blends post-step dynamic 2D rigid-body poses back into [`Animator2D`]'s
/// [`crate::skeleton::SkeletonPose2D`], guarding unchanged poses so pure
/// animated controllers are never dirtied.
pub fn animation_blend_physics_2d(
    mut controllers: Query<'_, (Entity, &'static mut Animator2D, &'static WorldTransform2D), Active>,
    worlds: Option<Res<'_, PhysicsWorlds2D>>,
    mut cache: ResMut<'_, AnimationPhysicsCache2D>,
) {
    let Some(worlds) = worlds.as_deref() else {
        return;
    };
    if cache.entries.is_empty() {
        return;
    }
    let AnimationPhysicsCache2D {
        entries,
        body_info,
        body_targets,
        ..
    } = &mut *cache;
    for (entity, mut animator, global) in controllers.iter_mut() {
        let Some(scratch) = entries.get_mut(&entity).filter(|s| s.ready) else {
            continue;
        };
        if !scratch.targets.iter().any(|t| t.effective_weight > 0.0) {
            continue;
        }
        let Some(skeleton) = animator.skeleton().get() else {
            continue;
        };
        if animator.pose().bone_count() != skeleton.bones().len() {
            continue;
        }
        let result = blend_physics_pose_2d_into(
            &skeleton,
            &scratch.animated_locals,
            animator.pose(),
            global.to_matrix().to_glam(),
            &scratch.targets,
            |body| {
                let &(BodyType::Dynamic, world_id) = body_info.get(&body)? else {
                    return None;
                };
                if !body_targets.get(&body).is_some_and(Option::is_some) {
                    return None;
                }
                let (position, rotation) = worlds.get(world_id)?.body_pose(body)?;
                Some((position.to_glam(), rotation))
            },
            (&mut scratch.blended_locals, &mut scratch.blended_world_affines),
        );
        if result.is_err() {
            continue;
        }
        let changed = animator.pose().local_poses() != scratch.blended_locals.as_slice()
            || animator.pose().world_affines() != scratch.blended_world_affines.as_slice();
        if changed {
            let pose = animator.pose_mut();
            pose.local_poses_mut().copy_from_slice(&scratch.blended_locals);
            pose.evaluate_world_transforms(&skeleton);
        }
    }
}
