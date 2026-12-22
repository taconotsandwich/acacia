use crate::output::OutputState;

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
            OutputState::new(acacia_value::Value::from_f32(0.)).unwrap(),
            crate::output::OutputCallback::Managed(42),
        ));
        let clip = TweenClip::to(target, 1., 1., Default::default()).unwrap();
        if preview {
            let mut session = TweenPreview::begin(&mut world, &clip, &TweenBindings::new()).unwrap();
            session.seek(0.1).unwrap();
            TweenPlugin::drain_callbacks(session.world_mut());
            assert_eq!(session.seek(0.2), Err(TweenError::CapacityExceeded));
            session.restore().unwrap();
            TweenPlugin::drain_callbacks(session.world_mut());
        } else {
            let handle = crate::engine::clip_play(&clip, &mut world).unwrap();
            runtime::advance(&mut world, 0.1, TweenClock::GAME, TweenUpdatePhase::Update).unwrap();
            TweenPlugin::drain_callbacks(&mut world);
            assert_eq!(
                runtime::advance(&mut world, 0.1, TweenClock::GAME, TweenUpdatePhase::Update),
                Err(TweenError::CapacityExceeded)
            );
            assert_eq!(handle.get_snapshot(&world).unwrap().elapsed, 0.1);
            crate::engine::handle_kill(&handle, &mut world).unwrap();
            TweenPlugin::drain_callbacks(&mut world);
        }
        let stats = TweenPlugin::get_statistics(&world);
        assert_eq!(stats.reserved_callbacks, 0);
        assert!(stats.pending_notifications <= 3);
        let queue = world.get_resource::<acacia_events::EngineEventQueue>().unwrap();
        let records: Vec<_> = queue
            .iter_from(acacia_events::EventBlock::TWEEN_MASK, 0)
            .filter(|entry| {
                matches!(
                    acacia_events::EventId(entry.record.event_id),
                    acacia_events::EventId::TWEEN_OUTPUT
                        | acacia_events::EventId::TWEEN_RELEASE
                        | acacia_events::EventId::TWEEN_CALLBACK
                        | acacia_events::EventId::TWEEN_OBSERVER
                )
            })
            .collect();
        assert_eq!(
            records.first().unwrap().record.event_id,
            acacia_events::EventId::TWEEN_OUTPUT.0
        );
        assert_eq!(
            records.last().unwrap().record.event_id,
            acacia_events::EventId::TWEEN_RELEASE.0
        );
        if preview {
            let entry = records[1].record;
            assert_eq!(entry.event_id, acacia_events::EventId::TWEEN_OUTPUT.0);
            assert_eq!([entry.f32_0, entry.f32_1, entry.f32_2, entry.f32_3], [0.; 4]);
        }
    }
}

#[cfg(feature = "script-bridge")]
#[test]
fn output_registry_uses_generational_handles_and_rejects_stale_ids() {
    let first = OutputState::new(acacia_value::Value::from_f32(1.0)).unwrap();
    let first_id = first.id;
    assert_ne!(first_id, 0);
    assert_eq!(
        crate::output::registry::resolve(first_id).unwrap().read(),
        acacia_value::Value::from_f32(1.0)
    );
    drop(first);
    assert!(matches!(
        crate::output::registry::resolve(first_id),
        Err(crate::TweenError::MissingBinding)
    ));
    let second = OutputState::new(acacia_value::Value::from_f32(2.0)).unwrap();
    assert_ne!(second.id, first_id);
    assert!(matches!(
        crate::output::registry::resolve(first_id),
        Err(crate::TweenError::MissingBinding)
    ));
    assert!(matches!(
        crate::output::registry::resolve(0),
        Err(crate::TweenError::MissingBinding)
    ));
    assert!(matches!(
        crate::output::registry::resolve(second.id ^ (2 << 32)),
        Err(crate::TweenError::MissingBinding)
    ));
    assert_eq!(
        crate::output::registry::resolve(second.id).unwrap().read(),
        acacia_value::Value::from_f32(2.0)
    );
}
