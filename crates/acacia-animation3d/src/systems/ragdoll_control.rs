use acacia_core::engine::{ToGlam, ToScript};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use acacia_core::{AssetId, BodyType, Entity};
use acacia_ecs::hierarchy::Parent;
use acacia_ecs::transform3d::{Transform3D, WorldTransform3D};
use acacia_ecs::{Active, FixedTimestep, IncludeInactive, World};
use acacia_loader::AssetServer;
use acacia_physics3d::Rigidbody3D;
use glam::{Mat4, Vec3};

use crate::components::{Animator3D, PoseOutput, SkeletonRef, asset_can_arrive};
use crate::graph::eval::PhysicsWorld3D;
use crate::ragdoll::{RagdollControl, RagdollError, RagdollMapping3D};
use crate::skeleton::{BoneTransform, Skeleton3D};
use crate::skinning::compute_model_space_bone;
use acacia_animation_core::AnimationUpdateMode;

use super::evaluation_cache::AnimationEvaluationCache;
use super::physics_coupling::AnimationPhysicsCache;
use super::socket_attachments::global_transform_to_mat4;

struct ControlPlan {
    entity: Entity,
    control: RagdollControl,
    skeleton: Arc<Skeleton3D>,
    shift: Vec3,
    bodies: Vec<(Entity, BodyType, Option<WorldTransform3D>)>,
}

/// Body type and controller-origin changes must precede physics synchronization.
/// Plans validate completely before publication; conflicting owners drive neither.
pub fn animation_prepare_ragdolls(world: &mut World) {
    // Ownership is granted afresh by a valid fixed-step plan. Removing a
    // mapping/backend or disabling a controller must not leave a stale lease.
    world.query_each_mut::<&mut RagdollControl, IncludeInactive, ()>(|(_, mut control)| {
        control.release_root_motion();
    });
    world.resource_mut::<AnimationPhysicsCache>().controlled_ready.clear();
    let dt = world
        .get_resource::<FixedTimestep>()
        .map(|fixed| fixed.fixed_delta_secs);
    let Some(dt) = dt.filter(|dt| dt.is_finite() && *dt > 0.0) else {
        return;
    };
    if world.get_resource::<PhysicsWorld3D>().is_none() {
        return;
    }
    let mut reports = HashSet::new();
    place_bodies(world, &mut reports);
    let mut entities = Vec::new();
    world.query_each::<(Entity, &RagdollMapping3D, &Animator3D), Active, ()>(|(entity, _, _)| entities.push(entity));
    let mut owners = HashMap::<Entity, usize>::new();
    for &entity in &entities {
        if let Some(mapping) = world.get_component::<RagdollMapping3D>(entity) {
            for binding in mapping.bones() {
                *owners.entry(binding.body).or_default() += 1;
            }
        }
    }
    let mut plans = Vec::new();
    for entity in entities {
        let Some(control) = world.get_component::<RagdollControl>(entity).map(|c| c.clone()) else {
            continue;
        };
        // `place_bodies` reported why this mapping has no placements yet.
        if !world
            .get_component::<RagdollMapping3D>(entity)
            .is_some_and(|mapping| mapping.has_body_placements())
        {
            continue;
        }
        let fixed = world
            .get_component::<Animator3D>(entity)
            .is_some_and(|a| a.update_mode == AnimationUpdateMode::Fixed);
        if !fixed {
            reports.insert((entity, "ragdoll coupling requires Fixed animation update mode".into()));
            continue;
        }
        let skeleton = match controller_skeleton(world, entity) {
            Ok(Some(skeleton)) => skeleton,
            // A skeleton still loading is no fault: the plan waits for it.
            Ok(None) => continue,
            Err(error) => {
                reports.insert((entity, error.to_string()));
                continue;
            }
        };
        match derive_body_offsets(world, entity, &skeleton)
            .and_then(|()| plan(world, entity, skeleton, control, &owners, dt))
        {
            Ok(plan) => plans.push(plan),
            Err(error) => {
                reports.insert((entity, error.to_string()));
            }
        }
    }
    let shifted = plans.iter().any(|plan| plan.shift != Vec3::ZERO);
    for plan in &plans {
        if plan.shift != Vec3::ZERO {
            reanchor(world, plan);
        }
        world.insert(plan.entity, plan.control.clone());
    }
    if shifted {
        world.propagate_transforms_3d();
    }
    // Publish all body globals first: child-to-parent conversion must not depend
    // on the authored binding order when bodies themselves form a hierarchy.
    for plan in &plans {
        for &(body, body_type, global) in &plan.bodies {
            world
                .get_component_mut::<Rigidbody3D>(body)
                .unwrap()
                .set_body_type(body_type);
            if let Some(global) = global {
                world.insert(body, global);
            }
        }
    }
    for plan in &plans {
        for &(body, _, global) in &plan.bodies {
            if let Some(global) = global {
                let parent = parent_global(world, body);
                let mut local = world.get_component_mut::<Transform3D>(body).unwrap();
                local.set_local_position(
                    parent
                        .inverse()
                        .transform_point3(global.position().to_glam())
                        .to_script(),
                );
                local.set_local_rotation(
                    (BoneTransform::from_mat4(&parent).rotation.inverse() * global.rotation().to_glam()).to_script(),
                );
            }
        }
    }
    let mut cache = world.resource_mut::<AnimationPhysicsCache>();
    cache.controlled_ready.clear();
    cache.controlled_ready.extend(plans.iter().map(|plan| plan.entity));
    for (entity, message) in &reports {
        if !cache.control_reports.contains(&(*entity, message.clone())) {
            tracing::error!(?entity, "animation ragdoll: {message}");
        }
    }
    cache.control_reports = reports;
}

/// Take where the bodies of every mapping, active or not, sit against its
/// controller, row by row: a row keeps the placement from the first prepare
/// that finds its body and the controller with a world transform, before
/// any check that could hold the plan back and without the skeleton, so a
/// body authored Dynamic has not fallen and a moved controller has not left
/// its bodies behind. Physics builds no body without a world transform, so
/// a row still waiting finds its body where it was authored; the plan waits
/// for every row. An active mapping still waiting is reported, and reads
/// where the bodies sit now, not where the last propagation left them. An
/// inactive one is not reported and reads the world transforms as they
/// stand, so it never makes the prepare propagate.
fn place_bodies(world: &mut World, reports: &mut HashSet<(Entity, String)>) {
    let mut unplaced = Vec::new();
    world.query_each::<(Entity, &RagdollMapping3D), IncludeInactive, ()>(|(activity, (entity, mapping))| {
        if !mapping.has_body_placements() {
            unplaced.push((entity, activity));
        }
    });
    if unplaced.iter().any(|(_, activity)| activity.is_active()) {
        world.propagate_transforms_3d();
    }
    for (entity, activity) in unplaced {
        let mut mapping = world.get_component::<RagdollMapping3D>(entity).unwrap().clone();
        let placed = mapping.place_bodies(
            world
                .get_component::<WorldTransform3D>(entity)
                .map(|global| global_transform_to_mat4(*global)),
            |body| {
                world
                    .get_component::<WorldTransform3D>(body)
                    .map(|body| global_transform_to_mat4(*body))
            },
        );
        *world.get_component_mut::<RagdollMapping3D>(entity).unwrap() = mapping;
        if let Err(error) = placed
            && activity.is_active()
        {
            reports.insert((entity, error.to_string()));
        }
    }
}

/// Work out the body frames of a mapping once its skeleton is there, from
/// the placements `place_bodies` took against the skeleton's rest pose.
fn derive_body_offsets(world: &mut World, entity: Entity, skeleton: &Skeleton3D) -> Result<(), RagdollError> {
    let offsets = {
        let mapping = world.get_component::<RagdollMapping3D>(entity).unwrap();
        if mapping.has_body_offsets() {
            return Ok(());
        }
        mapping.rest_body_offsets(skeleton)?
    };
    world
        .get_component_mut::<RagdollMapping3D>(entity)
        .unwrap()
        .set_body_offsets(offsets);
    Ok(())
}

/// The controller's skeleton, `None` while its load can still finish, or why
/// it has none: a missing, failed or unnamed skeleton never arrives.
fn controller_skeleton(world: &World, entity: Entity) -> Result<Option<Arc<Skeleton3D>>, RagdollError> {
    let reference = world.get_component::<SkeletonRef>(entity);
    let handle = reference.as_ref().map(|reference| &reference.skeleton);
    if let Some(skeleton) = handle.and_then(|handle| handle.get()) {
        return Ok(Some(skeleton));
    }
    let pending = handle.is_some_and(|handle| {
        handle.id() != AssetId::NIL
            && world
                .get_resource::<AssetServer>()
                .is_some_and(|server| asset_can_arrive(handle, &server))
    });
    if pending {
        Ok(None)
    } else {
        Err(RagdollError::Transform("missing controller skeleton".into()))
    }
}

fn plan(
    world: &World,
    entity: Entity,
    skeleton: Arc<Skeleton3D>,
    mut control: RagdollControl,
    owners: &HashMap<Entity, usize>,
    dt: f32,
) -> Result<ControlPlan, RagdollError> {
    let mapping = world.get_component::<RagdollMapping3D>(entity).unwrap();
    if world.get_component::<Rigidbody3D>(entity).is_some() {
        return Err(RagdollError::Body(entity));
    }
    let pose = world
        .get_component::<PoseOutput>(entity)
        .ok_or_else(|| RagdollError::Transform("missing controller pose".into()))?;
    let global = world
        .get_component::<WorldTransform3D>(entity)
        .ok_or_else(|| RagdollError::Transform("missing controller transform".into()))?;
    let matrix = global_transform_to_mat4(*global);
    let mut targets = Vec::new();
    mapping.body_targets_into(&skeleton, &pose.local_transforms, matrix, &mut Vec::new(), &mut targets)?;
    let parent = parent_global(world, entity);
    crate::ragdoll::decompose(parent, "controller parent")?;
    let was_simulating = control.simulating();
    let mut shift = Vec3::ZERO;
    if control.take_recovery()
        && let Some(scratch) = world.resource::<AnimationPhysicsCache>().entries.get(&entity)
        && scratch.animated.len() == skeleton.bone_count as usize
    {
        let root = mapping.recovery_root_bone();
        let visible = compute_model_space_bone(&skeleton, &pose.local_transforms, root);
        let animated = compute_model_space_bone(&skeleton, &scratch.animated, root);
        shift = matrix.transform_vector3(visible.w_axis.truncate() - animated.w_axis.truncate());
    }
    // A newly attached controller first publishes one animated/kinematic pose.
    // Do not release bodies from an uninitialized PoseOutput on its first tick.
    if world
        .resource::<AnimationPhysicsCache>()
        .entries
        .get(&entity)
        .is_some_and(|scratch| scratch.ready)
    {
        control.advance(dt);
    }
    let entering = !was_simulating && control.simulating();
    let physics = world.resource::<PhysicsWorld3D>();
    let mut bodies = Vec::new();
    for target in targets {
        let body = target.binding.body;
        let rigidbody = world.query_one::<&Rigidbody3D, Active, ()>(body);
        if owners.get(&body) != Some(&1)
            || rigidbody
                .as_ref()
                .is_none_or(|row| row.get().body_type() == BodyType::Static)
            || world.get_component::<Transform3D>(body).is_none()
        {
            return Err(RagdollError::Body(body));
        }
        crate::ragdoll::decompose(parent_global(world, body), "body parent")?;
        let mut global = world
            .get_component::<WorldTransform3D>(body)
            .map(|value| *value)
            .ok_or(RagdollError::Body(body))?;
        let dynamic = control.simulating() && target.binding.physics_weight > 0.0;
        let preserve = entering || (shift != Vec3::ZERO && was_simulating);
        if preserve {
            let simulated = (!entering).then(|| physics.body_pose(body)).flatten();
            let (position, rotation) = simulated.unwrap_or((
                target.world_from_body.translation.to_script(),
                target.world_from_body.rotation.to_script(),
            ));
            global = acacia_ecs::engine::world_transform_3d(
                position.to_glam(),
                rotation.to_glam(),
                global.scale().to_glam(),
            );
        }
        bodies.push((
            body,
            if dynamic {
                BodyType::Dynamic
            } else {
                BodyType::Kinematic
            },
            preserve.then_some(global),
        ));
    }
    Ok(ControlPlan {
        entity,
        control,
        skeleton,
        shift,
        bodies,
    })
}

fn parent_global(world: &World, entity: Entity) -> Mat4 {
    world
        .get_component::<Parent>(entity)
        .and_then(|parent| world.get_component::<WorldTransform3D>(parent.0))
        .map_or(Mat4::IDENTITY, |global| global_transform_to_mat4(*global))
}

fn reanchor(world: &mut World, plan: &ControlPlan) {
    let entity = plan.entity;
    let global = *world.get_component::<WorldTransform3D>(entity).unwrap();
    let local_shift = global_transform_to_mat4(global).inverse().transform_vector3(plan.shift);
    let global = acacia_ecs::engine::world_transform_3d(
        global.position().to_glam() + plan.shift,
        global.rotation().to_glam(),
        global.scale().to_glam(),
    );
    let parent = parent_global(world, entity);
    if let Some(mut local) = world.get_component_mut::<Transform3D>(entity) {
        local.set_local_position(
            parent
                .inverse()
                .transform_point3(global.position().to_glam())
                .to_script(),
        );
    }
    world.insert(entity, global);
    let rebase = |pose: &mut [BoneTransform]| {
        for (bone, transform) in pose.iter_mut().enumerate() {
            if plan.skeleton.parent_indices[bone] < 0 {
                transform.translation -= local_shift;
            }
        }
    };
    rebase(&mut world.get_component_mut::<PoseOutput>(entity).unwrap().local_transforms);
    if let Some(scratch) = world
        .resource_mut::<AnimationEvaluationCache>()
        .entries
        .get_mut(&entity)
    {
        rebase(&mut scratch.pose_history.previous);
        rebase(&mut scratch.pose_history.current);
    }
    let runtime = &mut world
        .get_component_mut::<Animator3D>(entity)
        .unwrap()
        .graph_instance
        .runtime;
    if let Some(bones) = &runtime.pose_bones {
        for pose in [
            &mut runtime.previous_output_pose,
            &mut runtime.previous_previous_output_pose,
        ]
        .into_iter()
        .flatten()
        {
            for (transform, &bone) in pose.transforms.iter_mut().zip(bones) {
                if plan.skeleton.parent_indices[bone as usize] < 0 {
                    transform.translation -= local_shift;
                }
            }
        }
    }
    runtime.previous_entity_global = Some(global_transform_to_mat4(global));
}

#[cfg(test)]
#[path = "../tests/systems/ragdoll_control.rs"]
mod tests;
