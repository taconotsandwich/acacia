use super::{Harness, definition};
use crate::ffi::{acacia_audio_event_get_marker_name, acacia_audio_poll_notices};
use crate::{AudioEventId, AudioEvents, AudioNotice, Instrument, Marker, Quantization};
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
        assert_eq!(std::mem::size_of::<FfiAudioNotice>(), 40);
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
