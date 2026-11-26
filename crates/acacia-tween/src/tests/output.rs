use crate::{output::OutputState, *};

#[test]
fn undrained_output_transport_is_bounded_and_keeps_cleanup_and_restore_space() {
    use crate::*;
    for preview in [false, true] {
        let mut world = acacia_ecs::World::new();
        TweenPlugin::initialize(
            &mut world,
            TweenCapacity {
                tweens: 1,
                sequences: 1,
                timeline_nodes: 2,
                callbacks: 1,
                pending_notifications: 3,
            },
        )
        .unwrap();
        let target = TweenTarget::<f32>::from_output(crate::output::OutputTarget::new(
            OutputState::new(TweenValue::F32(0.)).unwrap(),
            crate::output::OutputCallback::Managed(42),
        ));
        let clip = TweenClip::to(target, 1., 1., Default::default()).unwrap();
        if preview {
            let mut session =
                TweenPreview::begin(&mut world, &clip, &TweenBindings::new()).unwrap();
            session.seek(0.1).unwrap();
            TweenPlugin::drain_callbacks(session.world_mut());
            assert_eq!(session.seek(0.2), Err(TweenError::CapacityExceeded));
            session.restore().unwrap();
            TweenPlugin::drain_callbacks(session.world_mut());
        } else {
            let handle = clip.play(&mut world).unwrap();
            runtime::advance(
                &mut world,
                0.1,
                TweenClock::Scaled,
                TweenUpdatePhase::Update,
            )
            .unwrap();
            TweenPlugin::drain_callbacks(&mut world);
            assert_eq!(
                runtime::advance(
                    &mut world,
                    0.1,
                    TweenClock::Scaled,
                    TweenUpdatePhase::Update
                ),
                Err(TweenError::CapacityExceeded)
            );
            assert_eq!(handle.get_snapshot(&world).unwrap().elapsed, 0.1);
            handle.kill(&mut world).unwrap();
            TweenPlugin::drain_callbacks(&mut world);
        }
        let stats = TweenPlugin::get_statistics(&world);
        assert_eq!(stats.reserved_callbacks, 0);
        assert!(stats.pending_notifications <= 3);
        let queue = world.get_resource::<CompletionQueueFfi>().unwrap();
        assert_eq!(queue.pending.front().unwrap().invoke, 5);
        assert_eq!(queue.pending.back().unwrap().invoke, 0);
        if preview {
            assert_eq!(queue.pending[1].value, [0.; 4]);
        }
    }
}
