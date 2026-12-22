use std::sync::Arc;

use crate::{
    TweenClip, TweenClock, TweenPlugin, TweenTarget, TweenUpdatePhase,
    output::{OutputCallback, OutputState, OutputTarget},
    runtime,
};
use acacia_ecs::World;
use acacia_value::Value;

#[test]
fn claim_clears_pending_activations_after_activating_leaf() {
    let mut world = World::new();
    TweenPlugin::initialize(&mut world, 4).unwrap();
    let target = TweenTarget::<f32>::from_output(OutputTarget::new(
        OutputState::new(Value::from_f32(0.0)).unwrap(),
        OutputCallback::Native(Arc::new(|_, _| {})),
    ));
    let clip = TweenClip::to(target, 1.0, 1.0, Default::default()).unwrap();
    let handle = crate::engine::clip_play(&clip, &mut world).unwrap();
    let slot = handle.id().slot;
    assert_eq!(
        world
            .get_resource::<super::Tween>()
            .unwrap()
            .playbacks
            .get(slot)
            .unwrap()
            .pending_activations,
        1
    );

    runtime::advance(&mut world, 0.1, TweenClock::GAME, TweenUpdatePhase::Update).unwrap();
    assert_eq!(
        world
            .get_resource::<super::Tween>()
            .unwrap()
            .playbacks
            .get(slot)
            .unwrap()
            .pending_activations,
        0
    );
}
