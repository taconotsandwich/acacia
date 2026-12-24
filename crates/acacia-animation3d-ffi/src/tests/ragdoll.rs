use super::*;
use acacia_animation3d::{AnimationUpdateMode, ParameterLayout};
use acacia_core::AssetId;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;
#[cfg(feature = "physics3d")]
use acacia_scripting_core::script_commands::{
    begin_script_overlay, clear_commands, end_script_overlay, enter_deferred, exit_deferred, flush_core_commands,
};

#[cfg(feature = "physics3d")]
struct ContextGuard;
#[cfg(feature = "physics3d")]
impl Drop for ContextGuard {
    fn drop(&mut self) {
        exit_deferred();
        end_script_overlay();
        clear_commands();
        acacia_scripting_ffi::domain_commands::clear_domain_commands();
    }
}

/// A controller ticking on `mode`, with an authored mapping and the control
/// the engine adds beside it.
fn scene(mode: AnimationUpdateMode) -> (World, Entity) {
    let mut world = World::new();
    let entity = world.spawn();
    let mut animator = engine::animator_new(AssetId::NIL, 0, &ParameterLayout::default());
    animator.set_update_mode(mode);
    world.insert(entity, animator);
    world.insert(entity, RagdollMapping::default());
    world.insert(entity, RagdollControl::default());
    (world, entity)
}

/// The state export's phase, weight and root motion ownership of `entity`.
///
/// # Safety
/// A world must be bound.
unsafe fn read_state(entity: Entity) -> (StatusCode, (u8, f32, u8)) {
    let (mut phase, mut weight, mut owns) = (255, -1.0, 255);
    // SAFETY: the three outputs are live locals.
    let status = unsafe { acacia_animator3d_ragdoll_state(entity.into(), &mut phase, &mut weight, &mut owns) };
    (status, (phase, weight, owns))
}

#[cfg(feature = "physics3d")]
#[test]
fn state_and_transition_are_available_through_the_native_boundary() {
    crate::register();
    let _guard = ContextGuard;
    let (mut world, entity) = scene(AnimationUpdateMode::Fixed);
    // SAFETY: a world is bound for the closure.
    enter_world(&mut world, |_| unsafe {
        assert_eq!(read_state(entity), (StatusCode::Ok, (0, 0.0, 0)));
        assert_eq!(
            acacia_animator3d_ragdoll_transition(entity.into(), 1, 0.5),
            StatusCode::Ok
        );
        assert_eq!(read_state(entity), (StatusCode::Ok, (1, 0.0, 0)));
        assert_eq!(
            acacia_animator3d_ragdoll_transition(entity.into(), 0, 0.5),
            StatusCode::Ok
        );
        assert_eq!(read_state(entity), (StatusCode::Ok, (0, 0.0, 0)));
    })
    .expect("no world is bound");
}

#[cfg(feature = "physics3d")]
#[test]
fn an_update_mode_write_then_enter_in_one_deferred_buffer_keeps_order() {
    crate::register();
    let _guard = ContextGuard;
    let (mut world, entity) = scene(AnimationUpdateMode::Frame);
    // SAFETY: a world is bound for the closure.
    enter_world(&mut world, |_| unsafe {
        assert_eq!(
            acacia_animator3d_ragdoll_transition(entity.into(), 1, 0.25),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), RagdollTransitionError::UpdateMode.to_string());
        begin_script_overlay();
        enter_deferred();
        assert_eq!(
            super::super::acacia_animator3d_set_update_mode(entity.into(), 1),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_animator3d_ragdoll_transition(entity.into(), 1, 0.25),
            StatusCode::Ok
        );
    })
    .expect("no world is bound");
    assert_eq!(
        world.get::<RagdollControl>(entity).unwrap().phase(),
        RagdollPhase::Animated
    );
    let commands = acacia_scripting_ffi::domain_commands::take_domain_commands();
    assert_eq!(commands.len(), 1);
    exit_deferred();
    end_script_overlay();
    flush_core_commands(&mut world);
    acacia_scripting_ffi::domain_commands::apply_domain_commands(&mut world, commands);
    assert_eq!(
        world.get::<RagdollControl>(entity).unwrap().phase(),
        RagdollPhase::Entering
    );
}

#[cfg(feature = "physics3d")]
#[test]
fn a_node_without_a_mapping_and_malformed_requests_are_refused() {
    crate::register();
    let _guard = ContextGuard;
    let (mut world, entity) = scene(AnimationUpdateMode::Fixed);
    let unmapped = world.spawn();
    let mut animator = engine::animator_new(AssetId::NIL, 0, &ParameterLayout::default());
    animator.set_update_mode(AnimationUpdateMode::Fixed);
    world.insert(unmapped, animator);
    let left = world.spawn();
    let mut animator = engine::animator_new(AssetId::NIL, 0, &ParameterLayout::default());
    animator.set_update_mode(AnimationUpdateMode::Fixed);
    world.insert(left, animator);
    world.insert(left, RagdollControl::default());
    let bare = world.spawn();
    world.insert(bare, RagdollMapping::default());
    world.insert(bare, RagdollControl::default());
    let dead = world.spawn();
    world.despawn(dead);
    // SAFETY: a world is bound for the closure, and each pointer is a live
    // local or a null the export rejects before use.
    enter_world(&mut world, |_| unsafe {
        assert_eq!(
            acacia_animator3d_ragdoll_transition(unmapped.into(), 1, 0.5),
            StatusCode::ComponentNotFound
        );
        assert_eq!(peek_last_error(), RagdollTransitionError::MissingMapping.to_string());
        assert_eq!(read_state(unmapped).0, StatusCode::ComponentNotFound);
        assert_eq!(peek_last_error(), "entity has no RagdollMapping");
        assert_eq!(
            acacia_animator3d_ragdoll_transition(left.into(), 1, 0.5),
            StatusCode::ComponentNotFound
        );
        assert_eq!(peek_last_error(), RagdollTransitionError::MissingMapping.to_string());
        assert_eq!(read_state(left).0, StatusCode::ComponentNotFound);
        assert_eq!(peek_last_error(), "entity has no RagdollMapping");
        assert_eq!(
            acacia_animator3d_ragdoll_transition(bare.into(), 1, 0.5),
            StatusCode::ComponentNotFound
        );
        assert_eq!(peek_last_error(), RagdollTransitionError::MissingAnimator.to_string());
        assert_eq!(
            acacia_animator3d_ragdoll_transition(dead.into(), 1, 0.5),
            StatusCode::EntityDead
        );
        assert_eq!(read_state(dead).0, StatusCode::EntityDead);
        for (simulate, seconds) in [(2, 0.1), (1, f32::INFINITY), (1, -0.5)] {
            assert_eq!(
                acacia_animator3d_ragdoll_transition(entity.into(), simulate, seconds),
                StatusCode::InvalidArgument
            );
        }
        assert_eq!(
            acacia_animator3d_ragdoll_state(
                entity.into(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut()
            ),
            StatusCode::InvalidArgument
        );
        assert_eq!(read_state(entity), (StatusCode::Ok, (0, 0.0, 0)));
        begin_script_overlay();
        enter_deferred();
        assert_eq!(
            acacia_animator3d_ragdoll_transition(unmapped.into(), 1, 0.5),
            StatusCode::Ok
        );
        exit_deferred();
        end_script_overlay();
    })
    .expect("no world is bound");
    let commands = acacia_scripting_ffi::domain_commands::take_domain_commands();
    acacia_scripting_ffi::domain_commands::apply_domain_commands(&mut world, commands);
    assert!(world.get::<RagdollControl>(unmapped).is_none());
    assert_eq!(
        world.get::<RagdollControl>(left).unwrap().phase(),
        RagdollPhase::Animated
    );
}

#[cfg(not(feature = "physics3d"))]
#[test]
fn without_physics_every_transition_is_refused_and_the_state_still_reads() {
    let (mut world, entity) = scene(AnimationUpdateMode::Fixed);
    // SAFETY: a world is bound for the closure.
    enter_world(&mut world, |_| unsafe {
        for simulate in [1, 0] {
            assert_eq!(
                acacia_animator3d_ragdoll_transition(entity.into(), simulate, 0.5),
                StatusCode::MissingRequiredComponent
            );
            assert_eq!(peek_last_error(), "ragdoll requires the acacia-physics3d package");
        }
        assert_eq!(read_state(entity), (StatusCode::Ok, (0, 0.0, 0)));
    })
    .expect("no world is bound");
    assert_eq!(
        world.get::<RagdollControl>(entity).unwrap().phase(),
        RagdollPhase::Animated
    );
}
