use acacia_ecs::World;
use acacia_input::Input;
use acacia_input::engine::InputState;
use acacia_input_core::window_feed::{
    FeedPointer, FeedPointerButton, FeedPointerKind, FeedPointerSample, FeedPointerTransition,
};
use acacia_scripting_core::ffi::world_ptr::enter_world;

use crate::ffi_types::{FfiGesturePhase, FfiPanGesture, FfiPinchGesture};
use crate::{acacia_input_read_pan_gestures, acacia_input_read_pinch_gestures};

fn feed_sample(position: [f32; 2], buttons_mask: u8) -> FeedPointerSample {
    FeedPointerSample {
        position,
        buttons_mask,
        pressure: if buttons_mask != 0 { 1.0 } else { 0.0 },
        outside: false,
        ray: None,
    }
}

fn touch_pointer(id: u64, start: [f32; 2], end: [f32; 2], pressed: bool, down: bool) -> FeedPointer {
    FeedPointer {
        id,
        kind: FeedPointerKind::Touch,
        frame_start: feed_sample(start, if pressed { 1 } else { 0 }),
        transitions: if down {
            vec![FeedPointerTransition {
                sequence: 0,
                button: FeedPointerButton::Left,
                pressed: true,
                canceled: false,
                sample: feed_sample(end, 1),
            }]
        } else {
            Vec::new()
        },
        sample: feed_sample(end, if pressed { 1 } else { 0 }),
        wheels: Vec::new(),
    }
}

#[test]
fn read_pan_gestures_counts_copies_and_rejects_invalid_buffers() {
    let mut world = World::new();
    let input = InputState::new();
    {
        let mut rec = input.gestures.lock().unwrap();
        rec.recognize_gameplay(0, 1.0, &[touch_pointer(11, [0.0, 0.0], [0.0, 0.0], true, true)]);
        rec.recognize_gameplay(0, 1.0, &[touch_pointer(11, [0.0, 0.0], [20.0, 4.0], true, false)]);
    }
    world.insert_resource(input.into_input());

    enter_world(&mut world, |_| {
        // SAFETY: null pointer with zero capacity is a count query.
        let count_primary = unsafe { acacia_input_read_pan_gestures(0, std::ptr::null_mut(), 0) };
        assert_eq!(count_primary, 1);
        // SAFETY: null pointer with zero capacity is a count query for an unknown window.
        let count_other = unsafe { acacia_input_read_pan_gestures(9, std::ptr::null_mut(), 0) };
        assert_eq!(count_other, 0);
        // SAFETY: negative capacity is rejected before touching the pointer.
        let negative_cap = unsafe { acacia_input_read_pan_gestures(0, std::ptr::null_mut(), -1) };
        assert_eq!(negative_cap, -1);
        // SAFETY: misaligned non-null pointer with nonzero capacity is rejected.
        let misaligned =
            unsafe { acacia_input_read_pan_gestures(0, std::ptr::without_provenance_mut::<FfiPanGesture>(1), 1) };
        assert_eq!(misaligned, -1);

        let mut buf = [std::mem::MaybeUninit::<FfiPanGesture>::uninit(); 2];
        // SAFETY: `buf` holds two writable entries.
        let count = unsafe { acacia_input_read_pan_gestures(0, buf.as_mut_ptr().cast(), 2) };
        assert_eq!(count, 1);
        // SAFETY: the first entry was initialized because count == 1.
        let pan = unsafe { buf[0].assume_init() };
        assert_eq!(pan.phase, FfiGesturePhase::STARTED);
        assert_eq!(pan.pointer, 11);
        assert_eq!(pan.position_x, 20.0);
        assert_eq!(pan.position_y, 4.0);
        assert_eq!(pan.delta_x, 0.0);
        assert_eq!(pan.delta_y, 0.0);
    })
    .unwrap();

    // Advance one more frame to verify `Updated` carries movement delta.
    {
        let input_res = world.get_resource::<Input>().unwrap();
        let input = InputState::of(&input_res);
        let mut rec = input.gestures.lock().unwrap();
        rec.recognize_gameplay(0, 1.0, &[touch_pointer(11, [20.0, 4.0], [25.0, 1.0], true, false)]);
    }
    enter_world(&mut world, |_| {
        let mut buf = [std::mem::MaybeUninit::<FfiPanGesture>::uninit(); 1];
        // SAFETY: `buf` holds one writable entry.
        let count = unsafe { acacia_input_read_pan_gestures(0, buf.as_mut_ptr().cast(), 1) };
        assert_eq!(count, 1);
        // SAFETY: the entry was initialized because count == 1.
        let pan = unsafe { buf[0].assume_init() };
        assert_eq!(pan.phase, FfiGesturePhase::UPDATED);
        assert_eq!(pan.position_x, 25.0);
        assert_eq!(pan.position_y, 1.0);
        assert_eq!(pan.delta_x, 5.0);
        assert_eq!(pan.delta_y, -3.0);
    })
    .unwrap();
}

#[test]
fn read_pinch_gestures_copies_fields_and_rejects_invalid_buffers() {
    let mut world = World::new();
    let input = InputState::new();
    {
        let mut rec = input.gestures.lock().unwrap();
        rec.recognize_gameplay(
            5,
            1.0,
            &[
                touch_pointer(1, [0.0, 0.0], [0.0, 0.0], true, true),
                touch_pointer(2, [100.0, 0.0], [100.0, 0.0], true, true),
            ],
        );
        rec.recognize_gameplay(
            5,
            1.0,
            &[
                touch_pointer(1, [0.0, 0.0], [0.0, 0.0], true, false),
                touch_pointer(2, [100.0, 0.0], [200.0, 0.0], true, false),
            ],
        );
    }
    world.insert_resource(input.into_input());

    enter_world(&mut world, |_| {
        // SAFETY: negative capacity is rejected.
        let negative_cap = unsafe { acacia_input_read_pinch_gestures(5, std::ptr::null_mut(), -1) };
        assert_eq!(negative_cap, -1);
        // SAFETY: count query for primary window has no pinch.
        let primary_count = unsafe { acacia_input_read_pinch_gestures(0, std::ptr::null_mut(), 0) };
        assert_eq!(primary_count, 0);
        // SAFETY: count query for window 5 reports one pinch.
        let window_count = unsafe { acacia_input_read_pinch_gestures(5, std::ptr::null_mut(), 0) };
        assert_eq!(window_count, 1);

        let mut buf = [std::mem::MaybeUninit::<FfiPinchGesture>::uninit(); 1];
        // SAFETY: `buf` holds one writable entry.
        let count = unsafe { acacia_input_read_pinch_gestures(5, buf.as_mut_ptr().cast(), 1) };
        assert_eq!(count, 1);
        // SAFETY: the entry was initialized because count == 1.
        let pinch = unsafe { buf[0].assume_init() };
        assert_eq!(pinch.phase, FfiGesturePhase::STARTED);
        assert_eq!(pinch.first_pointer, 1);
        assert_eq!(pinch.second_pointer, 2);
        assert_eq!(pinch.center_x, 100.0);
        assert_eq!(pinch.center_y, 0.0);
        assert!((pinch.scale - 1.0).abs() < 1e-4);
        assert!(pinch.rotation_radians.abs() < 1e-4);
    })
    .unwrap();

    // Advance one more frame to verify `Updated` carries the live scale.
    {
        let input_res = world.get_resource::<Input>().unwrap();
        let input = InputState::of(&input_res);
        let mut rec = input.gestures.lock().unwrap();
        rec.recognize_gameplay(
            5,
            1.0,
            &[
                touch_pointer(1, [0.0, 0.0], [0.0, 0.0], true, false),
                touch_pointer(2, [200.0, 0.0], [400.0, 0.0], true, false),
            ],
        );
    }
    enter_world(&mut world, |_| {
        let mut buf = [std::mem::MaybeUninit::<FfiPinchGesture>::uninit(); 1];
        // SAFETY: `buf` holds one writable entry.
        let count = unsafe { acacia_input_read_pinch_gestures(5, buf.as_mut_ptr().cast(), 1) };
        assert_eq!(count, 1);
        // SAFETY: the entry was initialized because count == 1.
        let pinch = unsafe { buf[0].assume_init() };
        assert_eq!(pinch.phase, FfiGesturePhase::UPDATED);
        assert!((pinch.scale - 2.0).abs() < 1e-4);
        assert_eq!(pinch.center_x, 200.0);
    })
    .unwrap();
}
