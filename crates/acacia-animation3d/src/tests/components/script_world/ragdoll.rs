use acacia_core::Entity;
use acacia_script_host::test_harness::ScriptHarness;

use super::animator;
use crate::components::Animator3D;
use crate::ragdoll::RagdollControl;
use crate::ragdoll::RagdollMapping3D;
use acacia_animation_core::AnimationUpdateMode;
use acacia_animation_core::{RagdollPhase, RagdollState, RagdollTransitionError};

fn fixed_animator() -> Animator3D {
    let mut animator = animator();
    animator.set_update_mode(AnimationUpdateMode::Fixed);
    animator
}

/// A node with an authored mapping and the control the engine adds beside it.
fn ragdoll(harness: &mut ScriptHarness) -> Entity {
    let node = harness.spawn();
    harness.add_component(node, fixed_animator());
    harness.add_component(node, RagdollMapping3D::default());
    harness.add_component(node, RagdollControl::default());
    node
}

#[test]
fn entering_starts_the_blend_to_the_bodies() {
    let mut harness = ScriptHarness::new();
    let node = ragdoll(&mut harness);

    let (entered, state) = harness.ctx(node, |ctx| {
        let entered = Animator3D::enter_ragdoll(ctx, node, 0.5);
        (entered, Animator3D::get_ragdoll_state(ctx, node))
    });

    assert_eq!(entered, Ok(()));
    assert_eq!(
        state,
        Some(RagdollState {
            phase: RagdollPhase::Entering,
            weight: 0.0,
            owns_root_motion: false,
        })
    );
}

#[test]
fn recovering_blends_a_simulated_ragdoll_back_to_the_graph() {
    let mut harness = ScriptHarness::new();
    let node = ragdoll(&mut harness);

    let (recovered, state) = harness.ctx(node, |ctx| {
        Animator3D::enter_ragdoll(ctx, node, 0.0).expect("the node has a ragdoll");
        ctx.get_on_mut::<RagdollControl>(node)
            .expect("the node has a ragdoll")
            .advance(0.1);
        let recovered = Animator3D::recover_from_ragdoll(ctx, node, 0.5);
        (recovered, Animator3D::get_ragdoll_state(ctx, node))
    });

    assert_eq!(recovered, Ok(()));
    assert_eq!(
        state,
        Some(RagdollState {
            phase: RagdollPhase::Recovering,
            weight: 1.0,
            owns_root_motion: true,
        })
    );
}

#[test]
fn a_transition_names_what_stops_it_and_changes_nothing() {
    let mut harness = ScriptHarness::new();
    let mapped = ragdoll(&mut harness);
    let variable = harness.spawn();
    harness.add_component(variable, animator());
    harness.add_component(variable, RagdollMapping3D::default());
    harness.add_component(variable, RagdollControl::default());
    let unmapped = harness.spawn();
    harness.add_component(unmapped, fixed_animator());
    let left = harness.spawn();
    harness.add_component(left, fixed_animator());
    harness.add_component(left, RagdollControl::default());
    let bare = harness.spawn();
    harness.add_component(bare, RagdollMapping3D::default());
    harness.add_component(bare, RagdollControl::default());

    let (refused, states) = harness.ctx(mapped, |ctx| {
        let refused = [
            Animator3D::enter_ragdoll(ctx, bare, 0.5),
            Animator3D::enter_ragdoll(ctx, variable, 0.5),
            Animator3D::recover_from_ragdoll(ctx, unmapped, 0.5),
            Animator3D::enter_ragdoll(ctx, left, 0.5),
            Animator3D::enter_ragdoll(ctx, mapped, f32::NAN),
            Animator3D::recover_from_ragdoll(ctx, mapped, -1.0),
        ];
        let states = [mapped, variable, unmapped, left]
            .map(|node| Animator3D::get_ragdoll_state(ctx, node).map(|state| state.phase));
        (refused, states)
    });

    assert_eq!(
        refused,
        [
            Err(RagdollTransitionError::MissingAnimator),
            Err(RagdollTransitionError::UpdateMode),
            Err(RagdollTransitionError::MissingMapping),
            Err(RagdollTransitionError::MissingMapping),
            Err(RagdollTransitionError::Duration),
            Err(RagdollTransitionError::Duration),
        ]
    );
    assert_eq!(
        states,
        [Some(RagdollPhase::Animated), Some(RagdollPhase::Animated), None, None]
    );
}
