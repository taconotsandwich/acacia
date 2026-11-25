use super::*;
use acacia_animation3d::{ParameterLayout, Skeleton};
use acacia_core::AssetId;
use acacia_loader::Handle;
use acacia_physics3d::{BodyType3D, Rigidbody3D};
use acacia_scripting_core::FfiQuat;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::script_commands::{enter_deferred, exit_deferred};
use glam::{Mat4, Vec3};

struct ContextGuard;
impl Drop for ContextGuard {
    fn drop(&mut self) {
        exit_deferred();
        acacia_scripting_ffi::domain_commands::clear_domain_commands();
    }
}

fn scene() -> (World, Entity, Entity, FfiRagdollBone) {
    let mut world = World::new();
    let entity = world.spawn();
    let mut animator = Animator3D::new(AssetId::NIL, 0, &ParameterLayout::default());
    animator.update_mode = AnimationUpdateMode::Fixed;
    world.insert(entity, animator);
    let skeleton = Handle::new(AssetId::new());
    skeleton.set_loading();
    assert!(skeleton.set_loaded(Skeleton::new(
        vec!["root".into()],
        vec![-1],
        vec![BoneTransform::IDENTITY],
        vec![Mat4::IDENTITY]
    )));
    world.insert(entity, SkeletonRef { skeleton });
    let body = world.spawn();
    world.insert(
        body,
        Rigidbody3D {
            body_type: BodyType3D::Kinematic,
            ..Rigidbody3D::default()
        },
    );
    let binding = FfiRagdollBone {
        bone_index: 0,
        body: body.into(),
        offset_position: Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
        offset_rotation: FfiQuat {
            x: 0.0,
            y: 0.0,
            z: 0.0,
            w: 1.0,
        },
        physics_weight: 1.0,
    };
    (world, entity, body, binding)
}

#[test]
fn configured_state_and_transition_are_available_through_the_native_boundary() {
    crate::register();
    let _guard = ContextGuard;
    let (mut world, entity, _, binding) = scene();
    // SAFETY: `binding` and every output are live locals.
    enter_world(&mut world, |_| unsafe {
        assert_eq!(
            acacia_animator3d_configure_ragdoll(entity.into(), 0, &binding, 1),
            StatusCode::Ok
        );
        let (mut phase, mut weight, mut owns) = (255, -1.0, 255);
        assert_eq!(
            acacia_animator3d_ragdoll_state(entity.into(), &mut phase, &mut weight, &mut owns),
            StatusCode::Ok
        );
        assert_eq!((phase, weight, owns), (0, 0.0, 0));
        assert_eq!(
            acacia_animator3d_ragdoll_transition(entity.into(), 1, 0.5),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_animator3d_ragdoll_state(entity.into(), &mut phase, &mut weight, &mut owns),
            StatusCode::Ok
        );
        assert_eq!(phase, 1);
        assert_eq!(
            acacia_animator3d_configure_ragdoll(entity.into(), 0, &binding, 1),
            StatusCode::InvalidArgument
        );
    })
    .expect("no world is bound");
}

#[test]
fn configure_then_enter_in_one_deferred_buffer_copies_bindings_and_keeps_order() {
    crate::register();
    let _guard = ContextGuard;
    let (mut world, entity, body, mut binding) = scene();
    world
        .get_component_mut::<Animator3D>(entity)
        .unwrap()
        .update_mode = AnimationUpdateMode::Frame;
    // SAFETY: `binding` is a live local.
    enter_world(&mut world, |_| unsafe {
        assert_eq!(
            acacia_animator3d_configure_ragdoll(entity.into(), 0, &binding, 1),
            StatusCode::InvalidArgument
        );
        enter_deferred();
        assert_eq!(
            super::super::acacia_animator3d_set_update_mode(entity.into(), 1),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_animator3d_configure_ragdoll(entity.into(), 0, &binding, 1),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_animator3d_ragdoll_transition(entity.into(), 1, 0.25),
            StatusCode::Ok
        );
    })
    .expect("no world is bound");
    binding.physics_weight = 0.0;
    assert!(world.get::<RagdollMapping>(entity).is_none());
    let commands = acacia_scripting_ffi::domain_commands::take_domain_commands();
    assert_eq!(commands.len(), 3);
    exit_deferred();
    acacia_scripting_ffi::domain_commands::apply_domain_commands(&mut world, commands);
    assert_eq!(
        world.get::<RagdollMapping>(entity).unwrap().bones[0].body,
        body
    );
    assert_eq!(
        world.get::<RagdollMapping>(entity).unwrap().bones[0].physics_weight,
        1.0
    );
    assert_eq!(
        world.get::<RagdollControl>(entity).unwrap().phase(),
        RagdollPhase::Entering
    );
    assert_eq!(binding.physics_weight, 0.0);
}

#[test]
fn invalid_configuration_and_dead_deferred_bodies_publish_no_partial_mapping() {
    crate::register();
    let _guard = ContextGuard;
    let (mut world, entity, body, mut binding) = scene();
    // SAFETY: each pointer is a live local or a null the export rejects before use.
    enter_world(&mut world, |_| unsafe {
        assert_eq!(
            acacia_animator3d_configure_ragdoll(entity.into(), 0, std::ptr::null(), 1),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_animator3d_configure_ragdoll(entity.into(), 1, &binding, 1),
            StatusCode::InvalidArgument
        );
        binding.physics_weight = f32::NAN;
        assert_eq!(
            acacia_animator3d_configure_ragdoll(entity.into(), 0, &binding, 1),
            StatusCode::InvalidArgument
        );
        binding.physics_weight = 1.0;
        let duplicates = [binding, binding];
        assert_eq!(
            acacia_animator3d_configure_ragdoll(entity.into(), 0, duplicates.as_ptr(), 2),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_animator3d_ragdoll_transition(entity.into(), 2, 0.1),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_animator3d_ragdoll_transition(entity.into(), 1, f32::INFINITY),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_animator3d_ragdoll_state(
                entity.into(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut()
            ),
            StatusCode::InvalidArgument
        );
    })
    .expect("no world is bound");
    assert!(world.get::<RagdollMapping>(entity).is_none());
    let configure = |world: &mut World, binding: &FfiRagdollBone| {
        // SAFETY: `binding` is a live reference.
        enter_world(world, |_| unsafe {
            acacia_animator3d_configure_ragdoll(entity.into(), 0, binding, 1)
        })
        .expect("no world is bound")
    };
    let other = world.spawn();
    world.insert(
        other,
        RagdollMapping {
            bones: vec![RagdollBone {
                bone_index: 0,
                body,
                body_from_bone: BoneTransform::IDENTITY,
                physics_weight: 1.0,
            }],
        },
    );
    assert_eq!(
        configure(&mut world, &binding),
        StatusCode::ReferenceOwnerMismatch
    );
    world.set_active(other, false);
    assert_eq!(
        configure(&mut world, &binding),
        StatusCode::ReferenceOwnerMismatch
    );
    assert!(world.despawn(other));
    enter_deferred();
    assert_eq!(configure(&mut world, &binding), StatusCode::Ok);
    let commands = acacia_scripting_ffi::domain_commands::take_domain_commands();
    exit_deferred();
    assert!(world.despawn(body));
    acacia_scripting_ffi::domain_commands::apply_domain_commands(&mut world, commands);
    assert!(world.get::<RagdollMapping>(entity).is_none());
}
