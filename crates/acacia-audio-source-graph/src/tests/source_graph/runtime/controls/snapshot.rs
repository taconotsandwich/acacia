use super::*;

fn event(id: u64, at: u64, index: usize, value: SavedSample) -> SavedEvent {
    SavedEvent {
        id,
        at,
        index,
        value,
    }
}

#[test]
fn command_capture_pending_graph_snapshot_validates_identity_order_type_and_capacity() {
    let malformed = [
        vec![event(0, 1, 0, SavedSample::Float(1.0f32.to_bits()))],
        vec![event(1, 1, 99, SavedSample::Float(1.0f32.to_bits()))],
        vec![event(1, 1, 0, SavedSample::Boolean(true))],
        vec![event(1, 1, 0, SavedSample::Float(f32::NAN.to_bits()))],
        vec![event(1, 1, 0, SavedSample::Float(f32::INFINITY.to_bits()))],
        vec![event(1, 1, 1, SavedSample::Trigger(false))],
        vec![event(
            1,
            1,
            2,
            SavedSample::Audio(vec![0; acacia_audio_core::MAX_AUDIO_CHANNELS]),
        )],
        vec![
            event(1, 1, 1, SavedSample::Trigger(true)),
            event(1, 2, 1, SavedSample::Trigger(true)),
        ],
        vec![
            event(1, 2, 1, SavedSample::Trigger(true)),
            event(2, 1, 1, SavedSample::Trigger(true)),
        ],
        (1..=5)
            .map(|id| event(id, id, 1, SavedSample::Trigger(true)))
            .collect(),
    ];
    let inputs = [
        Sample::Float(0.0),
        Sample::Trigger(false),
        Sample::Audio([0.0; acacia_audio_core::MAX_AUDIO_CHANNELS]),
    ];
    for saved in malformed {
        let (mut pending, _control) =
            PendingControls::new(4, &[], &acacia_audio_core::AudioMemory::default()).unwrap();
        assert!(pending.restore(17, 3, saved, &inputs).is_err());
    }
    for (tick, order) in [(u64::MAX, 0), (0, u64::MAX)] {
        let (mut pending, _control) =
            PendingControls::new(4, &[], &acacia_audio_core::AudioMemory::default()).unwrap();
        assert!(
            pending
                .restore(
                    tick,
                    order,
                    vec![event(1, 1, 1, SavedSample::Trigger(true))],
                    &inputs
                )
                .is_err()
        );
    }
}

#[test]
fn command_capture_pending_graph_snapshot_restores_typed_values_and_control_credits() {
    let pins = [crate::GraphInterfacePin {
        name: "gain".into(),
        signal: GraphSignal::Float,
        source: crate::GraphPin::new(1, "out"),
    }];
    let (mut pending, mut control) =
        PendingControls::new(4, &pins, &acacia_audio_core::AudioMemory::default()).unwrap();
    let mut values = [
        Sample::Float(0.0),
        Sample::Integer(0),
        Sample::Boolean(false),
        Sample::Trigger(false),
    ];
    pending
        .restore(
            17,
            3,
            vec![
                event(1, 19, 0, SavedSample::Float((-0.0f32).to_bits())),
                event(2, 20, 1, SavedSample::Integer(i32::MIN)),
                event(3, 20, 2, SavedSample::Boolean(true)),
                event(4, 20, 3, SavedSample::Trigger(true)),
            ],
            &values,
        )
        .unwrap();
    assert!(matches!(
        control.send("gain", Some(GraphValue::Float(0.7)), 21),
        Err(AudioError::CommandQueueFull)
    ));
    pending.apply(19, &mut values);
    assert_eq!(values[0].float().to_bits(), (-0.0f32).to_bits());
    control
        .send("gain", Some(GraphValue::Float(0.7)), 21)
        .unwrap();
    pending.apply(20, &mut values);
    assert_eq!(
        values[1..],
        [
            Sample::Integer(i32::MIN),
            Sample::Boolean(true),
            Sample::Trigger(true)
        ]
    );
    pending.apply(21, &mut values);
    assert_eq!(values[0], Sample::Float(0.7));
    assert_eq!(pending.credits.available.load(Ordering::Acquire), 4);
    assert_eq!((pending.tick, pending.order), (20, 8));
}
