use crate::events::notices::drain_audio_engine_events;
use acacia_audio_device::AudioNotice;
use acacia_audio_device::notices::publish_notice_to_engine_queue;
use acacia_audio_io::{AudioDeviceInfo, AudioDeviceKind, AudioDeviceListChange};
use acacia_ecs::World;
use acacia_events::{ArenaReader, EngineEventQueue, EventId};
use acacia_scripting_core::ffi::world_ptr::enter_world;

#[test]
fn engine_event_batch_embeds_distinct_device_observations_inline() {
    let device = AudioDeviceInfo {
        backend: acacia_audio_mixer::backend::AudioBackend::CoreAudio,
        id: "core:duplex".into(),
        name: "Mikrofon ü".into(),
        kind: AudioDeviceKind::Input,
        is_default: true,
        channels: Some(1),
        sample_rate: Some(48_000),
    };
    let change = AudioDeviceListChange {
        previous_generation: 3,
        generation: 7,
        previous: vec![device.clone()].into(),
        current: Vec::new().into(),
    };
    let mut world = World::new();
    let mut queue = EngineEventQueue::new();
    assert!(publish_notice_to_engine_queue(
        &mut queue,
        &AudioNotice::DeviceListChanged(change),
        48_000,
        None,
        false,
    ));
    assert!(publish_notice_to_engine_queue(
        &mut queue,
        &AudioNotice::DeviceListChanged(AudioDeviceListChange {
            previous_generation: 7,
            generation: 8,
            previous: Vec::new().into(),
            current: vec![device].into(),
        }),
        48_000,
        None,
        false,
    ));
    world.insert_resource(queue);
    enter_world(&mut world, |_| {
        let (events, arena) = drain_audio_engine_events();
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].event_id, EventId::AUDIO_DEVICE_LIST_CHANGED.0);
        assert_eq!((events[0].u64_aux, events[0].subject_u64), (3, 7));
        assert_eq!((events[0].u32_0, events[0].u32_1), (1, 0));
        let start0 = events[0].payload_offset as usize;
        let end0 = start0 + events[0].payload_len as usize;
        let mut r0 = ArenaReader::new(&arena[start0..end0]);
        assert_eq!(r0.read_u8(), Some(0)); // Input
        assert_eq!(r0.read_u8(), Some(1)); // IsDefault
        assert_eq!(r0.read_u8(), Some(0)); // CoreAudio
        assert_eq!(r0.read_u16(), Some(1)); // channels
        assert_eq!(r0.read_u32(), Some(48_000));
        assert_eq!(r0.read_str(), Some("core:duplex"));
        assert_eq!(r0.read_str(), Some("Mikrofon ü"));
        assert_eq!((events[1].u64_aux, events[1].subject_u64), (7, 8));
        assert_eq!((events[1].u32_0, events[1].u32_1), (0, 1));
    })
    .expect("no world is bound");
}
