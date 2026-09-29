use super::*;
use crate::ragdoll::{RagdollControl, RagdollError, RagdollMapping};
use acacia_core::ComponentTypeId;
use acacia_ecs::{IncludeInactive, World};

struct ControlPlan {
    entity: Entity,
    control: RagdollControl,
    skeleton: Arc<Skeleton>,
    shift: Vec3,
    bodies: Vec<(Entity, BodyType3D, Option<GlobalTransform3D>)>,
}

/// Body type and controller-origin changes must precede physics synchronization.
/// Plans validate completely before publication; conflicting owners drive neither.
pub fn animation_prepare_ragdolls(world: &mut World) {
    // Ownership is granted afresh by a valid fixed-step plan. Removing a
    // mapping/backend or disabling a controller must not leave a stale lease.
    let controls: Vec<_> = world
        .archetypes()
        .tables(IncludeInactive)
        .filter(|table| table.has_component(ComponentTypeId::of::<RagdollControl>()))
        .flat_map(|table| table.rows(IncludeInactive).map(|(_, entity)| entity))
        .collect();
    for entity in controls {
        world
            .get_component_mut::<RagdollControl>(entity)
            .unwrap()
            .release_root_motion();
    }
    world
        .resource_mut::<AnimationPhysicsCache>()
        .controlled_ready
        .clear();
    let dt = world
        .get_resource::<FixedTimestep>()
        .map(|fixed| fixed.fixed_delta_secs);
    let Some(dt) = dt.filter(|dt| dt.is_finite() && *dt > 0.0) else {
        return;
    };
    if world.get_resource::<PhysicsWorld3D>().is_none() {
        return;
    }
    let entities: Vec<_> = world
        .archetypes()
        .tables(Active)
        .filter(|table| table.has_component(ComponentTypeId::of::<RagdollMapping>()))
        .flat_map(|table| table.rows(Active).map(|(_, entity)| entity))
        .filter(|entity| world.is_component_enabled::<Animator3D>(*entity))
        .collect();
    let mut owners = HashMap::<Entity, usize>::new();
    for &entity in &entities {
        if let Some(mapping) = world.get_component::<RagdollMapping>(entity) {
            for binding in &mapping.bones {
                *owners.entry(binding.body).or_default() += 1;
            }
        }
    }
    let mut plans = Vec::new();
    let mut reports = HashSet::new();
    for entity in entities {
        let Some(control) = world
            .get_component::<RagdollControl>(entity)
            .map(|c| c.clone())
        else {
            continue;
        };
        let fixed = world
            .get_component::<Animator3D>(entity)
            .is_some_and(|a| a.update_mode == AnimationUpdateMode::Fixed);
        if !fixed {
            continue;
        }
        match plan(world, entity, control, &owners, dt) {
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
                .body_type = body_type;
            if let Some(global) = global {
                world.insert(body, global);
            }
        }
    }
    for plan in &plans {
        for &(body, _, global) in &plan.bodies {
            if let Some(global) = global {
                let parent = parent_global(world, body);
                let local = world.get_component_mut::<LocalTransform3D>(body).unwrap();
                local.position = parent.inverse().transform_point3(global.position);
                local.rotation =
                    BoneTransform::from_mat4(&parent).rotation.inverse() * global.rotation;
            }
        }
    }
    let cache = world.resource_mut::<AnimationPhysicsCache>();
    cache.controlled_ready.clear();
    cache
        .controlled_ready
        .extend(plans.iter().map(|plan| plan.entity));
    for (entity, message) in &reports {
        if !cache.control_reports.contains(&(*entity, message.clone())) {
            tracing::error!(?entity, "animation ragdoll: {message}");
        }
    }
    cache.control_reports = reports;
}

fn plan(
    world: &World,
    entity: Entity,
    mut control: RagdollControl,
    owners: &HashMap<Entity, usize>,
    dt: f32,
) -> Result<ControlPlan, RagdollError> {
    let skeleton = world
        .get_component::<SkeletonRef>(entity)
        .and_then(|reference| reference.skeleton.get())
        .ok_or_else(|| RagdollError::Transform("missing controller skeleton".into()))?;
    let mapping = world.get_component::<RagdollMapping>(entity).unwrap();
    mapping.validate(&skeleton)?;
    if !mapping
        .bones
        .iter()
        .any(|binding| binding.bone_index == control.root_bone() && binding.physics_weight > 0.0)
    {
        return Err(RagdollError::Root(control.root_bone()));
    }
    if world.get_component::<Rigidbody3D>(entity).is_some() {
        return Err(RagdollError::Body(entity));
    }
    let pose = world
        .get_component::<PoseOutput>(entity)
        .ok_or_else(|| RagdollError::Transform("missing controller pose".into()))?;
    let global = world
        .get_component::<GlobalTransform3D>(entity)
        .ok_or_else(|| RagdollError::Transform("missing controller transform".into()))?;
    let matrix = global_transform_to_mat4(*global);
    let mut targets = Vec::new();
    mapping.body_targets_into(
        &skeleton,
        &pose.local_transforms,
        matrix,
        &mut Vec::new(),
        &mut targets,
    )?;
    let parent = parent_global(world, entity);
    crate::ragdoll::decompose(parent, "controller parent")?;
    let was_simulating = control.simulating();
    let mut shift = Vec3::ZERO;
    if control.take_recovery()
        && let Some(scratch) = world
            .resource::<AnimationPhysicsCache>()
            .entries
            .get(&entity)
        && scratch.animated.len() == skeleton.bone_count as usize
    {
        let root = control.root_bone();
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
        let rigidbody = world.get_component::<Rigidbody3D>(body);
        if owners.get(&body) != Some(&1)
            || !world.is_active_in_hierarchy(body)
            || !world.is_component_enabled::<Rigidbody3D>(body)
            || rigidbody.is_none_or(|rb| rb.body_type == BodyType3D::Static)
            || world.get_component::<LocalTransform3D>(body).is_none()
        {
            return Err(RagdollError::Body(body));
        }
        crate::ragdoll::decompose(parent_global(world, body), "body parent")?;
        let mut global = world
            .get_component::<GlobalTransform3D>(body)
            .map(|value| *value)
            .ok_or(RagdollError::Body(body))?;
        let dynamic = control.simulating() && target.binding.physics_weight > 0.0;
        let preserve = entering || (shift != Vec3::ZERO && was_simulating);
        if preserve {
            let simulated = (!entering).then(|| physics.body_pose(body)).flatten();
            let (position, rotation) = simulated.unwrap_or((
                target.world_from_body.translation,
                target.world_from_body.rotation,
            ));
            global.position = position;
            global.rotation = rotation;
        }
        bodies.push((
            body,
            if dynamic {
                BodyType3D::Dynamic
            } else {
                BodyType3D::Kinematic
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
        .and_then(|parent| world.get_component::<GlobalTransform3D>(parent.0))
        .map_or(Mat4::IDENTITY, |global| global_transform_to_mat4(*global))
}

fn reanchor(world: &mut World, plan: &ControlPlan) {
    let entity = plan.entity;
    let mut global = *world.get_component::<GlobalTransform3D>(entity).unwrap();
    let local_shift = global_transform_to_mat4(global)
        .inverse()
        .transform_vector3(plan.shift);
    global.position += plan.shift;
    let parent = parent_global(world, entity);
    if let Some(local) = world.get_component_mut::<LocalTransform3D>(entity) {
        local.position = parent.inverse().transform_point3(global.position);
    }
    world.insert(entity, global);
    let rebase = |pose: &mut [BoneTransform]| {
        for (bone, transform) in pose.iter_mut().enumerate() {
            if plan.skeleton.parent_indices[bone] < 0 {
                transform.translation -= local_shift;
            }
        }
    };
    rebase(
        &mut world
            .get_component_mut::<PoseOutput>(entity)
            .unwrap()
            .local_transforms,
    );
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
