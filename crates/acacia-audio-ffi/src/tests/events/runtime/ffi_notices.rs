use super::{Harness, definition};
use crate::events::notices::{acacia_audio_event_get_marker_name, acacia_audio_poll_notices};
use acacia_audio_clock::Quantization;
use acacia_audio_core::AudioEventId;
use acacia_audio_device::AudioNotice;
use acacia_audio_event::AudioEvents;
use acacia_audio_event_model::{Instrument, Marker};
use acacia_ecs::World;
use acacia_scripting_core::FfiAudioNotice;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use std::sync::Arc;

fn finished_world(release: bool) -> (World, AudioEventId) {
    let mut h = Harness::new(32);
    h.clip("tone", 48_000);
    let mut definition = definition(Instrument::Single {
        clip: "tone".into(),
    });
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
    (world, id)
}

fn empty() -> FfiAudioNotice {
    FfiAudioNotice {
        input_session: 0,
        kind: 0,
        instance: 0,
        index: 0,
        bar: 0,
        beat: 0.0,
        dsp_sample: 0,
        sample_rate: 0,
        position: 0.0,
    }
}

#[test]
fn ffi_notice_batches_preserve_order_stamps_and_marker_text_without_draining_rust_events() {
    let (mut world, id) = finished_world(false);
    let all = enter_world(&mut world, |_| {
        assert_eq!(std::mem::size_of::<FfiAudioNotice>(), 48);
        assert_eq!(std::mem::offset_of!(FfiAudioNotice, dsp_sample), 24);
        let mut all = Vec::new();
        // SAFETY: a null buffer is rejected or, at capacity 0, never touched.
        unsafe {
            assert_eq!(acacia_audio_poll_notices(std::ptr::null_mut(), 1), -1);
            assert_eq!(peek_last_error(), "out: null pointer with length 1");
            assert_eq!(acacia_audio_poll_notices(std::ptr::null_mut(), 0), 0);
        }
        let mut words = [0u64; 6];
        let misaligned = words.as_mut_ptr().cast::<u8>().wrapping_add(1);
        // SAFETY: the misaligned pointer is rejected before anything is
        // written, and nothing is drained.
        let count = unsafe { acacia_audio_poll_notices(misaligned.cast(), 1) };
        assert_eq!(count, -1);
        assert_eq!(peek_last_error(), "out: misaligned pointer for alignment 8");
        let mut batch = [empty(); 2];
        loop {
            // SAFETY: `batch` holds 2 writable notices.
            let count = unsafe { acacia_audio_poll_notices(batch.as_mut_ptr(), 2) };
            assert!((0..=2).contains(&count));
            if count == 0 {
                break;
            }
            all.extend_from_slice(&batch[..count as usize]);
        }
        // SAFETY: a null buffer is a size query and is never touched.
        let length =
            unsafe { acacia_audio_event_get_marker_name(id.0, 0, std::ptr::null_mut(), 0) };
        assert_eq!(length, 6);
        let mut short = [0x7f; 2];
        // SAFETY: `short` holds 2 writable bytes.
        let copied = unsafe { acacia_audio_event_get_marker_name(id.0, 0, short.as_mut_ptr(), 2) };
        assert_eq!(copied, length);
        assert_eq!(short, [0x7f; 2]);
        // SAFETY: a negative capacity is rejected before the buffer is touched.
        let rejected =
            unsafe { acacia_audio_event_get_marker_name(id.0, 0, short.as_mut_ptr(), -1) };
        assert_eq!(rejected, -1);
        assert_eq!(peek_last_error(), "out: negative length -1");
        let mut name = [0; 6];
        // SAFETY: `name` holds 6 writable bytes.
        let copied = unsafe { acacia_audio_event_get_marker_name(id.0, 0, name.as_mut_ptr(), 6) };
        assert_eq!(copied, length);
        assert_eq!(std::str::from_utf8(&name).unwrap(), "開頭");
        all
    })
    .expect("no world is bound");
    let rust: Vec<_> = world
        .resource_mut::<AudioEvents>()
        .drain_notices()
        .collect();
    assert_eq!(all.len(), rust.len());
    assert!(
        all.iter().any(|notice| notice.kind == 0
            && notice.position == 0.5
            && notice.dsp_sample == 24_000)
    );
    assert!(all.iter().any(|notice| notice.kind == 1));
    assert!(all.iter().any(|notice| notice.kind == 2));
    for (native, rust) in all.iter().zip(rust) {
        assert_eq!(native.sample_rate, 48_000);
        match rust {
            AudioNotice::Marker {
                event,
                marker,
                dsp_sample,
            } => {
                assert_eq!(
                    (
                        native.kind,
                        native.instance,
                        native.index,
                        native.dsp_sample
                    ),
                    (0, event.0, marker, dsp_sample)
                );
            }
            AudioNotice::Beat {
                beat,
                bar,
                beat_in_bar,
                dsp_sample,
            } => {
                assert_eq!(
                    (
                        native.kind,
                        native.beat,
                        native.bar,
                        native.index,
                        native.dsp_sample
                    ),
                    (1, beat, bar, u32::from(beat_in_bar), dsp_sample)
                );
            }
            AudioNotice::Bar { bar, dsp_sample } => assert_eq!(
                (native.kind, native.bar, native.dsp_sample),
                (2, bar, dsp_sample)
            ),
            AudioNotice::EventStopped { event } => assert_eq!(
                (native.kind, native.instance, native.index),
                (4, event.0, 0)
            ),
            AudioNotice::ProgrammerRequest { .. } => {
                panic!("single clip emitted a programmer request")
            }
            other => panic!("no clock subdivision or device change in this world: {other:?}"),
        }
    }
    assert!(
        world
            .resource_mut::<AudioEvents>()
            .poll_managed_notice()
            .is_none()
    );
}

#[test]
fn released_events_discard_undelivered_managed_markers_and_mark_the_terminal_notice() {
    let (mut world, id) = finished_world(true);
    let (mut output, count) = enter_world(&mut world, |_| {
        let mut output = [empty(); 32];
        // SAFETY: `output` holds 32 writable notices.
        let count = unsafe { acacia_audio_poll_notices(output.as_mut_ptr(), 32) };
        (output, count)
    })
    .expect("no world is bound");
    assert!(
        world
            .resource_mut::<AudioEvents>()
            .drain_notices()
            .any(|notice| matches!(notice, AudioNotice::Marker { .. }))
    );
    let notices = &output[..count as usize];
    assert!(notices.iter().all(|notice| notice.kind != 0));
    assert!(
        notices
            .iter()
            .any(|notice| notice.kind == 4 && notice.instance == id.0 && notice.index == 1)
    );
    // SAFETY: `output` holds 32 writable notices.
    let count = unsafe { acacia_audio_poll_notices(output.as_mut_ptr(), 32) };
    assert_eq!(count, 0);
}

#[test]
fn device_permission_output_and_subdivision_notices_cross_with_their_kinds_and_fields() {
    use acacia_audio_core::{
        AudioInputPermission::Denied, AudioInputPermission::Granted, AudioInputPermission::Pending,
        AudioInputPermission::Undetermined,
    };
    let mut world = World::new();
    let h = Harness::new(1);
    world.insert_resource(h.events);
    {
        let events = world.resource_mut::<AudioEvents>();
        events.push_managed_notice(AudioNotice::DeviceListChanged(Default::default()));
        events.push_managed_notice(AudioNotice::InputDeviceLost {
            session: acacia_audio_io::AudioInputSessionId(42),
        });
        for state in [Undetermined, Pending, Granted, Denied] {
            events.push_managed_notice(AudioNotice::InputPermission(state));
        }
        events.push_managed_notice(AudioNotice::OutputDeviceChanged);
        events.push_managed_notice(AudioNotice::OutputDeviceFailed);
        events.push_managed_notice(AudioNotice::Subdivision {
            quantization: Quantization::NextSixteenthNote,
            index: 3,
            bar: 2,
            beat: 4.75,
            dsp_sample: 12_000,
        });
        assert!(
            events.drain_notices().next().is_none(),
            "managed-only pushes leave the Rust queue alone"
        );
    }
    let mut batch = [empty(); 16];
    let count = enter_world(&mut world, |_| {
        // SAFETY: `batch` holds 16 writable notices.
        unsafe { acacia_audio_poll_notices(batch.as_mut_ptr(), 16) }
    })
    .expect("no world is bound");
    assert_eq!(count, 9);
    let kinds: Vec<u32> = batch[..9].iter().map(|notice| notice.kind).collect();
    assert_eq!(kinds, [6, 7, 8, 8, 8, 8, 9, 10, 5]);
    let permissions: Vec<u32> = batch[2..6].iter().map(|notice| notice.index).collect();
    assert_eq!(permissions, [0, 1, 2, 3]);
    let subdivision = batch[8];
    assert_eq!(subdivision.position, 1.0);
    assert_eq!(
        (
            subdivision.instance,
            subdivision.index,
            subdivision.bar,
            subdivision.beat,
            subdivision.dsp_sample
        ),
        (9, 3, 2, 4.75, 12_000)
    );
    for notice in [batch[0], batch[1], batch[6], batch[7]] {
        assert_eq!(
            (notice.instance, notice.index, notice.bar, notice.dsp_sample),
            (0, 0, 0, 0)
        );
    }
    assert!(
        world
            .resource_mut::<AudioEvents>()
            .poll_managed_notice()
            .is_none()
    );
}

#[test]
fn managed_only_notices_share_the_queue_cap_and_the_drop_count() {
    use acacia_audio_clock::clock::scheduling::MAX_PENDING_NOTICES;
    let h = Harness::new(1);
    let mut events = h.events;
    for _ in 0..=MAX_PENDING_NOTICES {
        events.push_managed_notice(AudioNotice::DeviceListChanged(Default::default()));
    }
    assert_eq!(events.dropped_notices(), 1);
    let mut polled = 0;
    while events.poll_managed_notice().is_some() {
        polled += 1;
    }
    assert_eq!(polled, MAX_PENDING_NOTICES);
    assert_eq!(events.drain_notices().count(), 0);
}

#[test]
fn the_plugin_forwards_stream_only_notices_to_managed_scripts_once() {
    use acacia_app::App;
    use acacia_audio_core::AudioInputPermission;
    use acacia_audio_event::AudioPlugin;
    use acacia_audio_mixer::config::AudioConfig;
    use acacia_loader::AssetLoaderPlugin;
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_resource(AudioConfig::default());
    app.add_plugin(AudioPlugin::without_output());
    app.world
        .send_event(AudioNotice::InputPermission(AudioInputPermission::Granted));
    app.world.send_event(AudioNotice::Beat {
        beat: 1.0,
        bar: 1,
        beat_in_bar: 0,
        dsp_sample: 0,
    });
    app.update();
    let mut batch = [empty(); 4];
    let count = enter_world(&mut app.world, |_| {
        // SAFETY: `batch` holds 4 writable notices.
        unsafe { acacia_audio_poll_notices(batch.as_mut_ptr(), 4) }
    })
    .expect("no world is bound");
    assert_eq!(
        count, 1,
        "the beat already reached the managed queue through `Notices::push` when the clock produced it"
    );
    assert_eq!((batch[0].kind, batch[0].index), (8, 2));
    app.update();
    assert!(
        app.world
            .resource_mut::<AudioEvents>()
            .poll_managed_notice()
            .is_none(),
        "the front buffer is read once"
    );
}
