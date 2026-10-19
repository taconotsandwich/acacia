use super::*;

#[test]
fn sunny_16_has_expected_ev100() {
    let ev100 = ExposureSettings::ev100_from_aperture_shutter_iso(16.0, 1.0 / 100.0, 100.0);
    assert!((ev100 - 14.643856).abs() < 1e-3);
}

#[test]
fn default_exposure_matches_shipped_photometric_value() {
    let camera = Camera3D::default();
    let expected_multiplier = 1.0 / (1.2 * 2f32.powi(15));
    assert_eq!(camera.exposure.mode, ExposureMode::Fixed);
    assert_eq!(camera.exposure.ev100, 15.0);
    assert!(
        (camera.exposure_multiplier(None) - expected_multiplier).abs() < expected_multiplier * 1e-6
    );
}

#[test]
fn default_exposure_renders_daylight_near_middle_grey() {
    let luminance = 100_000.0 * 0.18 / std::f32::consts::PI;
    let exposed_luminance = luminance * Camera3D::default().exposure_multiplier(None);
    assert!((exposed_luminance - 0.146).abs() < 0.005);
}

#[test]
fn positive_one_stop_compensation_doubles_exposure() {
    let baseline = Camera3D::default();
    let mut compensated = baseline.clone();
    compensated.exposure.compensation = 1.0;
    assert!(
        (compensated.exposure_multiplier(None) - baseline.exposure_multiplier(None) * 2.0).abs()
            < 1e-6
    );
}

fn physical_camera(aperture: f32, shutter_time: f32, iso: f32) -> Camera3D {
    let mut camera = Camera3D::default();
    camera.exposure.mode = ExposureMode::Physical;
    camera.lens.aperture = aperture;
    camera.shutter_time = shutter_time;
    camera.iso = iso;
    camera
}

#[test]
fn physical_exposure_reads_aperture_shutter_and_iso() {
    // Sunny 16: f/16 at 1/100 s and ISO 100 is about EV100 14.64, whatever
    // EV100 the camera authors for Fixed mode.
    let camera = physical_camera(16.0, 1.0 / 100.0, 100.0);
    assert!((camera.exposure_ev100(None) - 14.643856).abs() < 1e-3);

    // Doubling the ISO gathers one stop more light: one EV lower.
    let faster_film = physical_camera(16.0, 1.0 / 100.0, 200.0);
    assert!((faster_film.exposure_ev100(None) - 13.643856).abs() < 1e-3);

    let expected = 1.0 / (1.2 * 2f32.powf(camera.exposure_ev100(None)));
    assert!((camera.exposure_multiplier(None) - expected).abs() < expected * 1e-5);
}

#[test]
fn physical_shutter_is_cut_to_the_frame_interval() {
    let camera = physical_camera(2.8, 1.0 / 50.0, 100.0);

    // At 60 fps the 1/50 s shutter cannot stay open past the 1/60 s frame.
    assert_eq!(camera.effective_shutter_time(Some(1.0 / 60.0)), 1.0 / 60.0);
    let expected = (2.8f32 * 2.8 * 60.0).log2();
    assert!((camera.exposure_ev100(Some(1.0 / 60.0)) - expected).abs() < 1e-4);

    // At 30 fps the frame is longer than the shutter, which stays as authored.
    assert_eq!(camera.effective_shutter_time(Some(1.0 / 30.0)), 1.0 / 50.0);
    assert_eq!(camera.effective_shutter_time(None), 1.0 / 50.0);
}

#[test]
fn fixed_exposure_ignores_lens_shutter_and_iso() {
    let mut camera = physical_camera(1.4, 1.0 / 4000.0, 3200.0);
    camera.exposure.mode = ExposureMode::Fixed;
    camera.exposure.ev100 = 9.0;
    assert_eq!(camera.exposure_ev100(Some(1.0 / 60.0)), 9.0);
}

#[test]
fn physical_exposure_without_usable_inputs_keeps_the_authored_ev100() {
    let mut camera = physical_camera(0.0, 1.0 / 50.0, 100.0);
    camera.exposure.ev100 = 11.0;
    assert_eq!(camera.exposure_ev100(None), 11.0);

    camera.lens.aperture = 2.8;
    camera.shutter_time = 0.0;
    assert_eq!(camera.exposure_ev100(None), 11.0);

    camera.shutter_time = 1.0 / 50.0;
    camera.iso = -100.0;
    assert_eq!(camera.exposure_ev100(None), 11.0);
}

#[test]
fn focal_length_frames_a_perspective_camera() {
    let mut camera = Camera3D::default();
    // A full-frame sensor at a 60 degree vertical field of view.
    let expected = 24.0 / (2.0 * 30f32.to_radians().tan());
    assert!((camera.focal_length().unwrap() - expected).abs() < 1e-4);

    camera.set_focal_length(50.0);
    let Projection::Perspective { fov_y, .. } = camera.projection else {
        panic!("the default camera is perspective");
    };
    assert!((fov_y - 2.0 * (24.0f32 / 100.0).atan()).abs() < 1e-6);
    assert!((camera.focal_length().unwrap() - 50.0).abs() < 1e-3);

    // A smaller sensor at the same field of view needs a shorter lens.
    camera.lens.sensor_height = 12.0;
    assert!((camera.focal_length().unwrap() - 25.0).abs() < 1e-3);
}

#[test]
fn orthographic_camera_has_no_focal_length() {
    let mut camera = Camera3D {
        projection: Projection::Orthographic {
            left: -1.0,
            right: 1.0,
            bottom: -1.0,
            top: 1.0,
            near: 0.1,
            far: 10.0,
        },
        ..Camera3D::default()
    };
    let projection = camera.projection;
    assert_eq!(camera.focal_length(), None);
    camera.set_focal_length(35.0);
    assert_eq!(camera.projection, projection);
}

#[test]
fn shutter_frame_interval_is_the_measured_frame_time() {
    assert_eq!(shutter_frame_interval(None), None);

    let mut time = Time::new();
    assert_eq!(shutter_frame_interval(Some(&time)), None);

    time.advance_seconds_before_schedule(1.0 / 60.0);
    assert_eq!(shutter_frame_interval(Some(&time)), Some(1.0 / 60.0));
}
