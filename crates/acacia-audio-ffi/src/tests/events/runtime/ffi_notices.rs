use super::{Harness, definition};
use crate::events::notices::{acacia_audio_event_get_marker_name, drain_audio_engine_events};
use acacia_audio_clock::Quantization;
use acacia_audio_core::AudioEventId;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_device::notices::{
    AudioInputDeviceLost, AudioInputPermissionChanged, AudioOutputDeviceChanged, AudioOutputDeviceFailed,
    AudioSubdivisionEvent, EngineQueueNotice, PendingNotice, publish_notice_to_engine_queue,
};
use acacia_audio_event_model::{Instrument, Marker};
use acacia_ecs::World;
use acacia_events::{
    ArenaReader, DRAIN_FLAG_ADVANCE_CURSOR, EngineEventQueue, EventBlock, EventId, FfiEngineEvent,
    FfiEngineEventBatchInfo,
};
use acacia_ffi_abi::Out;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::events::acacia_events_drain;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use std::sync::Arc;

fn finished_world(release: bool) -> (World, AudioEventId) {
    let mut h = Harness::new(32);
    h.clip("tone", 48_000);
    let mut definition = definition(Instrument::Single { clip: "tone".into() });
    definition.timeline.markers = vec![
        Marker {
            name: "開頭".into(),
            position_seconds: 0.0,
        },
        Marker {
            name: "middle".into(),
            position_seconds: 0.5,
        },
    ];
    let id = h.events.create(Arc::new(definition)).unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    h.render(96_000);
    h.tick();
    if release {
        h.events.release(id).unwrap();
    }
    let mut world = World::new();
    world.insert_resource(h.events);
    world.insert_resource(h.beat);
    world.insert_resource(h.queue);
    (world, id)
}

#[test]
fn ffi_notice_batches_preserve_order_stamps_and_marker_text() {
    let (mut world, id) = finished_world(false);
    let (events, arena) = enter_world(&mut world, |_| {
        let mut dummy = FfiEngineEvent::default();
        let mut info = FfiEngineEventBatchInfo::default();
        // SAFETY: validating null/negative/misaligned arguments in unified drain.
        unsafe {
            assert_eq!(
                acacia_events_drain(
                    EventBlock::AUDIO_MASK,
                    0,
                    0,
                    DRAIN_FLAG_ADVANCE_CURSOR,
                    std::ptr::null_mut(),
                    1,
                    std::ptr::null_mut(),
                    0,
                    Out::from(&mut info),
                ),
                StatusCode::InvalidArgument
            );
            assert!(!peek_last_error().is_empty());
        }
        let mut info = FfiEngineEventBatchInfo::default();
        // SAFETY: capacity 0 writes nothing through out_events.
        let status = unsafe {
            acacia_events_drain(
                EventBlock::AUDIO_MASK,
                0,
                0,
                DRAIN_FLAG_ADVANCE_CURSOR,
                &mut dummy,
                0,
                std::ptr::null_mut(),
                0,
                Out::from(&mut info),
            )
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(info.read_count, 0);
        let (all, arena) = drain_audio_engine_events();
        // SAFETY: null buffer queries length without writing.
        let length = unsafe { acacia_audio_event_get_marker_name(id.raw(), 0, std::ptr::null_mut(), 0) };
        assert_eq!(length, 6);
        let mut short = [0x7f; 2];
        // SAFETY: `short` holds 2 writable bytes.
        let copied = unsafe { acacia_audio_event_get_marker_name(id.raw(), 0, short.as_mut_ptr(), 2) };
        assert_eq!(copied, length);
        assert_eq!(short, [0x7f; 2]);
        // SAFETY: negative capacity is rejected before touching the buffer.
        let rejected = unsafe { acacia_audio_event_get_marker_name(id.raw(), 0, short.as_mut_ptr(), -1) };
        assert_eq!(rejected, -1);
        (all, arena)
    })
    .expect("no world is bound");
    assert!(events.iter().any(|e| {
        if e.event_id != EventId::AUDIO_MARKER.0 || e.u32_0 != id.raw() || e.u32_1 != 0 {
            return false;
        }
        let start = e.payload_offset as usize;
        let end = start + e.payload_len as usize;
        let mut r = ArenaReader::new(&arena[start..end]);
        r.read_str() == Some("開頭")
    }));
    assert!(
        events
            .iter()
            .any(|e| e.event_id == EventId::AUDIO_BEAT.0 && e.u32_2 == 48_000)
    );
    assert!(
        events
            .iter()
            .any(|e| e.event_id == EventId::AUDIO_EVENT_STOPPED.0 && e.u32_0 == id.raw())
    );
    assert_eq!(
        enter_world(&mut world, |_| drain_audio_engine_events().0.len()).unwrap(),
        0
    );
}

#[test]
fn released_events_before_update_omit_stale_markers_and_emit_stopped_released() {
    let mut h = Harness::new(32);
    h.clip("tone", 48_000);
    let mut definition = definition(Instrument::Single { clip: "tone".into() });
    definition.timeline.markers.push(Marker {
        name: "cue".into(),
        position_seconds: 0.0,
    });
    let id = h.events.create(Arc::new(definition)).unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    h.render(96_000);
    h.events.release(id).unwrap();
    h.tick();
    let mut world = World::new();
    world.insert_resource(h.events);
    world.insert_resource(h.queue);
    let (events, _) = enter_world(&mut world, |_| drain_audio_engine_events()).unwrap();
    assert!(events.iter().all(|e| e.event_id != EventId::AUDIO_MARKER.0));
    assert!(
        events
            .iter()
            .any(|e| e.event_id == EventId::AUDIO_EVENT_STOPPED.0 && e.u32_0 == id.raw() && e.u32_1 == 1)
    );
}

#[test]
fn device_permission_output_and_subdivision_notices_cross_with_their_ids_and_fields() {
    use acacia_audio_core::{
        AudioInputPermission::Denied, AudioInputPermission::Granted, AudioInputPermission::Pending,
        AudioInputPermission::Undetermined,
    };
    let mut world = World::new();
    let mut queue = EngineEventQueue::new();
    let sample_rate = 48_000;
    assert!(acacia_audio_io::AudioDeviceListChange::default().publish(&mut queue));
    assert!(
        AudioInputDeviceLost {
            session: acacia_audio_io::AudioInputSessionId::from_raw(42),
        }
        .publish(&mut queue)
    );
    for permission in [Undetermined, Pending, Granted, Denied] {
        assert!(AudioInputPermissionChanged { permission }.publish(&mut queue));
    }
    assert!(AudioOutputDeviceChanged.publish(&mut queue));
    assert!(AudioOutputDeviceFailed.publish(&mut queue));
    assert!(publish_notice_to_engine_queue(
        &mut queue,
        &PendingNotice::Subdivision(AudioSubdivisionEvent {
            quantization: Quantization::NextSixteenthNote,
            index: 3,
            bar: 2,
            beat: 4.75,
            dsp_sample: 12_000,
        }),
        sample_rate,
        None,
        false
    ));
    world.insert_resource(queue);
    let (batch, _) = enter_world(&mut world, |_| drain_audio_engine_events()).expect("no world is bound");
    assert_eq!(batch.len(), 9);
    let ids: Vec<u16> = batch.iter().map(|e| e.event_id).collect();
    assert_eq!(
        ids,
        [
            EventId::AUDIO_DEVICE_LIST_CHANGED.0,
            EventId::AUDIO_INPUT_DEVICE_LOST.0,
            EventId::AUDIO_INPUT_PERMISSION.0,
            EventId::AUDIO_INPUT_PERMISSION.0,
            EventId::AUDIO_INPUT_PERMISSION.0,
            EventId::AUDIO_INPUT_PERMISSION.0,
            EventId::AUDIO_OUTPUT_DEVICE_CHANGED.0,
            EventId::AUDIO_OUTPUT_DEVICE_FAILED.0,
            EventId::AUDIO_SUBDIVISION.0,
        ]
    );
    let permissions: Vec<u32> = batch[2..6].iter().map(|e| e.u32_0).collect();
    assert_eq!(permissions, [0, 1, 2, 3]);
    assert_eq!(batch[1].source_id, 42);
    let subdivision = batch[8];
    assert_eq!(
        (
            subdivision.u32_0 & 0xFF,
            (subdivision.u32_0 >> 8) & 0xFF,
            subdivision.u32_3,
            subdivision.u32_1,
            subdivision.f64_0,
            subdivision.u64_aux
        ),
        (9, 1, 3, 2, 4.75, 12_000)
    );
}

#[test]
fn the_plugin_forwards_stream_only_notices_to_unified_engine_queue_once() {
    use acacia_app::App;
    use acacia_audio_core::AudioInputPermission;
    use acacia_audio_event::AudioPlugin;
    use acacia_audio_mixer::config::AudioMixerSettings;
    use acacia_loader::AssetLoaderPlugin;
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_resource(AudioMixerSettings::default());
    app.add_plugin(AudioPlugin::without_output());
    app.world.send_event(AudioInputPermissionChanged {
        permission: AudioInputPermission::Granted,
    });
    app.world.send_event(acacia_audio_device::notices::AudioBeatEvent {
        beat: 1.0,
        bar: 1,
        beat_in_bar: 0,
        dsp_sample: 0,
    });
    app.update();
    let (batch, _) = enter_world(&mut app.world, |_| drain_audio_engine_events()).expect("no world is bound");
    assert_eq!(
        batch.len(),
        1,
        "only stream/device/permission notices are forwarded from their ECS events"
    );
    assert_eq!(
        (batch[0].event_id, batch[0].u32_0),
        (EventId::AUDIO_INPUT_PERMISSION.0, 2)
    );
    app.update();
    assert!(enter_world(&mut app.world, |_| drain_audio_engine_events().0.is_empty()).unwrap());
}
