use acacia_core::Rect;
use acacia_ffi_abi::Out;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_window::{
    PRIMARY_WINDOW_ID, ScreenOrientation, ScreenOrientations, WindowCommand, WindowCommands, WindowError,
    WindowSafeArea, WindowState,
};

use super::setup_world;
use crate::ffi_types::{FfiWindowDisplayCutout, FfiWindowSafeArea};
use crate::{
    acacia_window_get_allowed_orientations_by_id, acacia_window_get_display_cutouts_by_id,
    acacia_window_get_orientation_by_id, acacia_window_get_safe_area_by_id,
    acacia_window_set_allowed_orientations_by_id, acacia_window_set_size_by_id, window_error_status,
};

const ID: u64 = PRIMARY_WINDOW_ID.value();
const GONE: u64 = 999;

const UNWRITTEN_CUTOUT: FfiWindowDisplayCutout = FfiWindowDisplayCutout {
    x: -1.0,
    y: -1.0,
    width: -1.0,
    height: -1.0,
};

fn orientation(id: u64) -> (StatusCode, u8) {
    let mut value = u8::MAX;
    let status = acacia_window_get_orientation_by_id(id, Out::from(&mut value));
    (status, value)
}

fn allowed(id: u64) -> (StatusCode, u8) {
    let mut mask = u8::MAX;
    let status = acacia_window_get_allowed_orientations_by_id(id, Out::from(&mut mask));
    (status, mask)
}

fn cutouts(id: u64, buffer: &mut [FfiWindowDisplayCutout]) -> (StatusCode, u32) {
    let mut count = u32::MAX;
    // SAFETY: `buffer` holds `buffer.len()` writable cutouts.
    let status = unsafe {
        acacia_window_get_display_cutouts_by_id(id, buffer.as_mut_ptr(), buffer.len() as u32, Out::from(&mut count))
    };
    (status, count)
}

#[test]
fn a_window_nothing_is_drawn_over_reads_defined_values_and_its_shape() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let mut area = FfiWindowSafeArea {
            top: 1.0,
            right: 1.0,
            bottom: 1.0,
            left: 1.0,
        };
        assert_eq!(
            acacia_window_get_safe_area_by_id(ID, Out::from(&mut area)),
            StatusCode::Ok
        );
        assert_eq!(
            area,
            FfiWindowSafeArea {
                top: 0.0,
                right: 0.0,
                bottom: 0.0,
                left: 0.0,
            }
        );
        let mut buffer = [UNWRITTEN_CUTOUT; 2];
        assert_eq!(cutouts(ID, &mut buffer), (StatusCode::Ok, 0));
        assert_eq!(buffer, [UNWRITTEN_CUTOUT; 2]);
        assert_eq!(orientation(ID), (StatusCode::Ok, 2));
        assert_eq!(allowed(ID), (StatusCode::Ok, 15));

        assert_eq!(acacia_window_set_size_by_id(ID, 600, 800), StatusCode::Ok);
        assert_eq!(orientation(ID), (StatusCode::Ok, 0));
    })
    .expect("no world is bound");
}

#[test]
fn a_window_reads_the_screen_its_backend_reported() {
    let mut world = setup_world();
    {
        let mut state = world.resource_mut::<WindowState>();
        state.safe_area = WindowSafeArea {
            top: 96.0,
            right: 4.0,
            bottom: 48.0,
            left: 12.0,
        };
        state.display_cutouts = vec![Rect::new(480.0, 0.0, 120.0, 96.0), Rect::new(0.0, 900.0, 40.0, 200.0)];
        state.allowed_orientations = ScreenOrientations::PORTRAIT | ScreenOrientations::LANDSCAPE_RIGHT;
    }
    enter_world(&mut world, |scope| {
        let mut area = FfiWindowSafeArea {
            top: 0.0,
            right: 0.0,
            bottom: 0.0,
            left: 0.0,
        };
        assert_eq!(
            acacia_window_get_safe_area_by_id(ID, Out::from(&mut area)),
            StatusCode::Ok
        );
        assert_eq!(
            area,
            FfiWindowSafeArea {
                top: 96.0,
                right: 4.0,
                bottom: 48.0,
                left: 12.0,
            }
        );
        assert_eq!(allowed(ID), (StatusCode::Ok, 1 | 8));

        let expected = [
            FfiWindowDisplayCutout {
                x: 480.0,
                y: 0.0,
                width: 120.0,
                height: 96.0,
            },
            FfiWindowDisplayCutout {
                x: 0.0,
                y: 900.0,
                width: 40.0,
                height: 200.0,
            },
        ];
        let mut count = u32::MAX;
        assert_eq!(
            // SAFETY: a null buffer with capacity zero is a count query.
            unsafe { acacia_window_get_display_cutouts_by_id(ID, std::ptr::null_mut(), 0, Out::from(&mut count)) },
            StatusCode::Ok
        );
        assert_eq!(count, 2);
        let mut short = [UNWRITTEN_CUTOUT; 1];
        assert_eq!(cutouts(ID, &mut short), (StatusCode::Ok, 2));
        assert_eq!(short, [UNWRITTEN_CUTOUT; 1], "a buffer too small is left alone");
        let mut exact = [UNWRITTEN_CUTOUT; 2];
        assert_eq!(cutouts(ID, &mut exact), (StatusCode::Ok, 2));
        assert_eq!(exact, expected);
        let mut roomy = [UNWRITTEN_CUTOUT; 3];
        assert_eq!(cutouts(ID, &mut roomy), (StatusCode::Ok, 2));
        assert_eq!(roomy, [expected[0], expected[1], UNWRITTEN_CUTOUT]);

        for (reported, value) in [
            (ScreenOrientation::Portrait, 0),
            (ScreenOrientation::PortraitUpsideDown, 1),
            (ScreenOrientation::LandscapeLeft, 2),
            (ScreenOrientation::LandscapeRight, 3),
        ] {
            scope.with_mut(|world| world.resource_mut::<WindowState>().reported_orientation = Some(reported));
            assert_eq!(orientation(ID), (StatusCode::Ok, value));
        }
    })
    .expect("no world is bound");
}

#[test]
fn screen_reads_refuse_an_unknown_window_and_a_null_output() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let mut area = FfiWindowSafeArea {
            top: 7.0,
            right: 7.0,
            bottom: 7.0,
            left: 7.0,
        };
        assert_eq!(
            acacia_window_get_safe_area_by_id(GONE, Out::from(&mut area)),
            StatusCode::InvalidHandle
        );
        assert_eq!(area.top, 7.0);
        assert!(peek_last_error().contains("window id not found"));
        let mut buffer = [UNWRITTEN_CUTOUT; 1];
        assert_eq!(cutouts(GONE, &mut buffer), (StatusCode::InvalidHandle, u32::MAX));
        assert_eq!(orientation(GONE), (StatusCode::InvalidHandle, u8::MAX));
        assert_eq!(allowed(GONE), (StatusCode::InvalidHandle, u8::MAX));

        assert_eq!(
            acacia_window_get_safe_area_by_id(ID, Out::null()),
            StatusCode::InvalidArgument
        );
        assert!(peek_last_error().contains("out_safe_area"));
        assert_eq!(
            // SAFETY: `buffer` holds one writable cutout.
            unsafe { acacia_window_get_display_cutouts_by_id(ID, buffer.as_mut_ptr(), 1, Out::null()) },
            StatusCode::InvalidArgument
        );
        assert!(peek_last_error().contains("out_count"));
        assert_eq!(
            acacia_window_get_orientation_by_id(ID, Out::null()),
            StatusCode::InvalidArgument
        );
        assert!(peek_last_error().contains("out_orientation"));
        assert_eq!(
            acacia_window_get_allowed_orientations_by_id(ID, Out::null()),
            StatusCode::InvalidArgument
        );
        assert!(peek_last_error().contains("out_mask"));
    })
    .expect("no world is bound");
}

#[test]
fn setting_allowed_orientations_queues_the_set_and_refuses_an_empty_or_unknown_one() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        assert_eq!(acacia_window_set_allowed_orientations_by_id(ID, 4 | 8), StatusCode::Ok);
        assert_eq!(
            allowed(ID),
            (StatusCode::Ok, 15),
            "the applied set stays until the backend applies the new one"
        );
        scope.with_mut(|world| {
            assert_eq!(
                world.resource::<WindowCommands>().queue,
                vec![WindowCommand::SetAllowedOrientations {
                    id: PRIMARY_WINDOW_ID,
                    allowed: ScreenOrientations::LANDSCAPE_LEFT | ScreenOrientations::LANDSCAPE_RIGHT,
                }]
            );
            world.resource_mut::<WindowCommands>().queue.clear();
        });

        assert_eq!(
            acacia_window_set_allowed_orientations_by_id(ID, 0),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            peek_last_error(),
            "the allowed orientations must hold at least one orientation"
        );
        assert_eq!(
            acacia_window_set_allowed_orientations_by_id(ID, 16),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "invalid screen orientations");
        assert_eq!(
            acacia_window_set_allowed_orientations_by_id(GONE, 1),
            StatusCode::InvalidHandle
        );
        scope.with_mut(|world| assert!(world.resource::<WindowCommands>().queue.is_empty()));
    })
    .expect("no world is bound");
    assert_eq!(
        window_error_status(&WindowError::EmptyOrientations),
        StatusCode::InvalidArgument
    );
}

#[cfg(feature = "test-fixtures")]
#[test]
fn the_fixture_backend_reports_a_screen_and_serves_allowed_orientations() {
    use crate::{
        acacia_test_window_backend_install, acacia_test_window_backend_report_screen,
        acacia_test_window_backend_serve_allowed_orientations,
    };

    let mut world = setup_world();
    enter_world(&mut world, |_| {
        assert_eq!(acacia_test_window_backend_install(), 1);
        let reported = [FfiWindowDisplayCutout {
            x: 0.0,
            y: 480.0,
            width: 96.0,
            height: 120.0,
        }];
        let area = FfiWindowSafeArea {
            top: 0.0,
            right: 48.0,
            bottom: 24.0,
            left: 96.0,
        };
        assert_eq!(
            // SAFETY: `reported` holds one readable cutout.
            unsafe { acacia_test_window_backend_report_screen(ID, &area, reported.as_ptr(), 1, 3) },
            1
        );
        let mut read = FfiWindowSafeArea {
            top: -1.0,
            right: -1.0,
            bottom: -1.0,
            left: -1.0,
        };
        assert_eq!(
            acacia_window_get_safe_area_by_id(ID, Out::from(&mut read)),
            StatusCode::Ok
        );
        assert_eq!(read, area);
        let mut buffer = [UNWRITTEN_CUTOUT; 1];
        assert_eq!(cutouts(ID, &mut buffer), (StatusCode::Ok, 1));
        assert_eq!(buffer, reported);
        assert_eq!(orientation(ID), (StatusCode::Ok, 3));

        assert_eq!(
            // SAFETY: a count of zero reads no cutout.
            unsafe { acacia_test_window_backend_report_screen(ID, &area, std::ptr::null(), 0, 255) },
            1
        );
        assert_eq!(cutouts(ID, &mut buffer), (StatusCode::Ok, 0));
        assert_eq!(
            orientation(ID),
            (StatusCode::Ok, 2),
            "1280 by 720 with no report is landscape"
        );
        assert_eq!(
            // SAFETY: a count of zero reads no cutout.
            unsafe { acacia_test_window_backend_report_screen(ID, &area, std::ptr::null(), 0, 4) },
            0
        );
        assert_eq!(peek_last_error(), "orientation must be 0 to 3 or 255");
        assert_eq!(
            // SAFETY: the null safe area is refused before it is read.
            unsafe { acacia_test_window_backend_report_screen(ID, std::ptr::null(), std::ptr::null(), 0, 0) },
            0
        );
        assert!(peek_last_error().contains("safe_area"));

        assert_eq!(acacia_window_set_allowed_orientations_by_id(ID, 1 | 2), StatusCode::Ok);
        assert_eq!(acacia_test_window_backend_serve_allowed_orientations(1), 1);
        assert_eq!(allowed(ID), (StatusCode::Ok, 1 | 2));
        assert_eq!(acacia_window_set_allowed_orientations_by_id(ID, 4), StatusCode::Ok);
        assert_eq!(acacia_test_window_backend_serve_allowed_orientations(0), 1);
        assert_eq!(allowed(ID), (StatusCode::Ok, 15));
        assert_eq!(acacia_test_window_backend_serve_allowed_orientations(1), 0);
    })
    .expect("no world is bound");
}
