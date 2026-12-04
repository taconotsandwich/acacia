use super::*;

#[test]
fn compensation_snapshot_rejects_invalid_delay_dimensions_and_cursors() {
    let mut value = CompensationPreparation {
        frames: 8,
        channels: 2,
        max_frames: 64,
        spatial_rendered: true,
        sample_rate: 48000,
        voices: 1,
        buses: 1,
        send_slots: 32,
    }
    .build(&acacia_audio_core::AudioMemory::default())
    .unwrap();
    value.lines[0] = DelayLine {
        key: Some(RouteKey {
            owner: 41,
            target: 0,
            tap: 0,
            epoch: 3,
        }),
        delay: 12,
        cursor: 6,
    };
    value.memory[..12].fill(0.37);
    value.active = true;
    value.processed = true;
    value.meter.report(LatencyCompensationState::Active, 2);
    let mut bytes = Vec::new();
    assert_eq!(
        value.write_snapshot(&mut bytes).unwrap(),
        value.snapshot_size().unwrap()
    );
    let restored = LatencyCompensation::from_snapshot(&bytes, &acacia_audio_core::AudioMemory::default()).unwrap();
    assert_eq!(restored.memory, value.memory);
    assert_eq!(restored.lines[0].cursor, 6);
    assert_eq!(restored.meter.read(), value.meter.read());
    type Saved =
        State<Vec<Option<Line<Vec<f32>>>>, Vec<usize>, Vec<Option<super::super::detector_snapshot::TestHistory>>>;
    for mutation in 0..9 {
        let (magic, mut saved): ([u8; 4], Saved) = postcard::from_bytes(&bytes).unwrap();
        match mutation {
            0 => saved.lines[0].as_mut().unwrap().key.target = 1,
            1 => saved.lines[0].as_mut().unwrap().cursor = 12,
            2 => saved.lines[0].as_mut().unwrap().cursor = 1,
            3 => saved.lines[0].as_mut().unwrap().samples.push(0.0),
            4 => saved.preparation.frames = 0,
            5 => {
                saved.lines.pop();
            }
            6 => saved.meter = 5 << 32,
            7 => {
                saved.downstream.pop();
            }
            8 => saved.active = false,
            _ => unreachable!(),
        }
        let invalid = postcard::to_stdvec(&(magic, saved)).unwrap();
        assert!(
            LatencyCompensation::from_snapshot(&invalid, &acacia_audio_core::AudioMemory::default()).is_err(),
            "mutation {mutation}"
        );
    }
}

#[test]
fn compensation_snapshot_restores_each_bus_key_history_where_it_was() {
    let mut value = CompensationPreparation {
        frames: 8,
        channels: 2,
        max_frames: 64,
        spatial_rendered: true,
        sample_rate: 48000,
        voices: 1,
        buses: 2,
        send_slots: 32,
    }
    .build(&acacia_audio_core::AudioMemory::default())
    .unwrap();
    value.lines[0] = DelayLine {
        key: Some(RouteKey {
            owner: 41,
            target: 0,
            tap: 0,
            epoch: 3,
        }),
        delay: 12,
        cursor: 6,
    };
    value.memory[..12].fill(0.37);
    let stride = value.history_stride();
    let start = value.lines.len() * value.stride;
    value.key_history[1] = super::super::detector::KeyHistory {
        range: 0..8,
        latency: 4,
    };
    value.memory[start + stride..start + 2 * stride].fill(0.5);
    value.active = true;
    value.processed = true;
    value.meter.report(LatencyCompensationState::Active, 2);
    let mut bytes = Vec::new();
    value.write_snapshot(&mut bytes).unwrap();
    let restored = LatencyCompensation::from_snapshot(&bytes, &acacia_audio_core::AudioMemory::default()).unwrap();
    assert_eq!(restored.memory, value.memory);
    assert_eq!(restored.key_history[1].range, 0..8);
    assert_eq!(restored.key_history[1].latency, 4);
}
