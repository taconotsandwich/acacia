use crate::events::notices::drain_audio_engine_events;
use acacia_audio_device::notices::EngineQueueNotice;
use acacia_audio_io::{AudioDeviceInfo, AudioDeviceKind, AudioDeviceListChange};
use acacia_ecs::World;
use acacia_events::{ArenaReader, EngineEventQueue, EventId};
use acacia_scripting_core::ffi::world_ptr::enter_world;

#[test]
fn engine_event_batch_embeds_distinct_device_observations_inline() {
    let device = AudioDeviceInfo::new(
        "core:duplex",
        acacia_audio_mixer::backend::AudioBackend::CoreAudio,
        "Mikrofon ü",
        AudioDeviceKind::Input,
        true,
        Some(1),
        Some(48_000),
    );
    let change = AudioDeviceListChange::default()
        .with_previous_generation(3)
        .with_generation(7)
        .with_previous(vec![device.clone()].into())
        .with_current(Vec::new().into());
    let mut world = World::new();
    let mut queue = EngineEventQueue::new();
    assert!(change.publish(&mut queue));
    assert!(
        AudioDeviceListChange::default()
            .with_previous_generation(7)
            .with_generation(8)
            .with_previous(Vec::new().into())
            .with_current(vec![device].into())
            .publish(&mut queue)
    );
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
