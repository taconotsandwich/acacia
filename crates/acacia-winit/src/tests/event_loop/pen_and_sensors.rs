use acacia_core::Vector3;
use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI};

use acacia_input_core::control_path::ControlPathInterner;
use acacia_input_core::layout::{LayoutFile, LayoutTable};
use acacia_input_core::provider::{
    ACCELEROMETER_DEVICE_ID, GYROSCOPE_DEVICE_ID, InputProvider, KEYBOARD_DEVICE_ID, PEN_DEVICE_ID,
};
use acacia_input_core::types::{InputValue, MotionSensorPermission};

use super::pen::*;
use super::sensors::*;
use super::web_state::*;
use super::*;
use crate::event_loop::input::{WinitInputProvider, WinitInputQueue};

const SENSOR_AND_PEN_LAYOUTS: [&[u8]; 4] = [
    include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../acacia-input/layouts/Pen.acaciadata"
    )),
    include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../acacia-input/layouts/Gyroscope.acaciadata"
    )),
    include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../acacia-input/layouts/Accelerometer.acaciadata"
    )),
    include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../acacia-input/layouts/AttitudeSensor.acaciadata"
    )),
];

fn quat_mul(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [
        a[3] * b[0] + a[0] * b[3] + a[1] * b[2] - a[2] * b[1],
        a[3] * b[1] - a[0] * b[2] + a[1] * b[3] + a[2] * b[0],
        a[3] * b[2] + a[0] * b[1] - a[1] * b[0] + a[2] * b[3],
        a[3] * b[3] - a[0] * b[0] - a[1] * b[1] - a[2] * b[2],
    ]
}

fn rotate_vec3(q: [f32; 4], v: [f32; 3]) -> [f32; 3] {
    let q_conj = [-q[0], -q[1], -q[2], q[3]];
    let r = quat_mul(quat_mul(q, [v[0], v[1], v[2], 0.0]), q_conj);
    [r[0], r[1], r[2]]
}

#[test]
fn pen_and_sensor_descriptions_match_builtin_layouts() {
    let files = SENSOR_AND_PEN_LAYOUTS
        .iter()
        .map(|bytes| {
            let source = std::str::from_utf8(bytes).expect("layout UTF-8");
            LayoutFile::parse(source).expect("layout parses")
        })
        .collect();
    let table = LayoutTable::new(files).expect("layouts resolve");

    for device in [
        pen_device_description(),
        gyroscope_device_description(),
        accelerometer_device_description(),
        attitude_sensor_device_description(),
    ] {
        let layout = table.get(&device.layout).expect("built-in layout");
        assert_eq!(layout.declaration_errors(&device), Vec::<String>::new());
    }
}

#[test]
fn web_pen_decodes_contact_hover_buttons_tilt_twist_and_cancel() {
    let down = pen_sample_from_web_pointer([120.5, 80.25], 0.65, 45, -90, 270, 0, 1 | 2, WebPenPhase::Down);
    assert_eq!(down.position, [120.5, 80.25]);
    assert!((down.pressure - 0.65).abs() < 1e-6);
    assert!((down.tilt[0] - 0.5).abs() < 1e-6);
    assert!((down.tilt[1] + 1.0).abs() < 1e-6);
    assert!((down.twist - 0.75).abs() < 1e-6);
    assert!(down.tip);
    assert!(down.first_barrel);
    assert!(!down.second_barrel);
    assert!(!down.eraser);
    assert!(!down.hover);

    let hover = pen_sample_from_web_pointer([10.0, 20.0], 0.5, 0, 0, 360, -1, 0, WebPenPhase::Move);
    assert!(!hover.tip);
    assert!(hover.hover);
    assert_eq!(hover.pressure, 0.0);
    assert_eq!(hover.twist, 0.0);

    let eraser = pen_sample_from_web_pointer([1.0, 2.0], 1.5, 120, -120, -90, 5, 32 | 4, WebPenPhase::Move);
    assert!(eraser.eraser);
    assert!(!eraser.tip);
    assert!(eraser.second_barrel);
    assert!(!eraser.hover);
    assert_eq!(eraser.pressure, 1.0);
    assert_eq!(eraser.tilt, [1.0, -1.0]);
    assert!((eraser.twist - 0.75).abs() < 1e-6);

    let up = pen_sample_from_web_pointer([12.0, 24.0], 0.0, 0, 0, 0, 0, 0, WebPenPhase::Up);
    assert!(!up.tip);
    assert!(up.hover);
    assert_eq!(up.pressure, 0.0);

    let left = pen_sample_from_web_pointer([12.0, 24.0], 0.5, 0, 0, 0, 0, 1, WebPenPhase::Leave);
    assert!(!left.tip);
    assert!(!left.hover);
    assert_eq!(left.pressure, 0.0);

    let canceled = pen_sample_from_web_pointer([f32::NAN, 5.0], 0.9, 45, 45, 90, 0, 1, WebPenPhase::Cancel);
    assert_eq!(canceled.position, [0.0, 5.0]);
    assert!(!canceled.tip);
    assert!(!canceled.hover);
    assert_eq!(canceled.pressure, 0.0);
}

#[test]
fn windows_pen_decodes_pressure_tilt_rotation_eraser_barrel_and_hover() {
    let contact = pen_sample_from_windows_pen([200.0, 300.0], 512, -45, 90, 180, 0x1, 0x2 | 0x4, false);
    assert!((contact.pressure - 0.5).abs() < 1e-6);
    assert!((contact.tilt[0] + 0.5).abs() < 1e-6);
    assert!((contact.tilt[1] - 1.0).abs() < 1e-6);
    assert!((contact.twist - 0.5).abs() < 1e-6);
    assert!(contact.tip);
    assert!(contact.first_barrel);
    assert!(!contact.eraser);
    assert!(!contact.hover);

    let eraser = pen_sample_from_windows_pen([10.0, 20.0], 1024, 0, 0, 0, 0x4, 0x2 | 0x4, false);
    assert!(eraser.eraser);
    assert!(!eraser.tip);
    assert_eq!(eraser.pressure, 1.0);

    let hover = pen_sample_from_windows_pen([10.0, 20.0], 512, 0, 0, 0, 0, 0x2, false);
    assert!(hover.hover);
    assert!(!hover.tip);
    assert_eq!(hover.pressure, 0.0);

    let left = pen_sample_from_windows_pen([10.0, 20.0], 512, 0, 0, 0, 0x1, 0x2 | 0x4, true);
    assert!(!left.tip);
    assert!(!left.hover);
    assert!(!left.first_barrel);
}

#[test]
fn ios_pen_tilt_and_pressure_conversions_match_axes() {
    let ios_pencil = pen_sample_from_ios_pencil([30.0, 40.0], 2.0, 4.0, FRAC_PI_4, 0.0, true, false);
    assert!((ios_pencil.pressure - 0.5).abs() < 1e-6);
    assert!((ios_pencil.tilt[0] - 0.5).abs() < 1e-5);
    assert!(ios_pencil.tilt[1].abs() < 1e-5);
    assert!(ios_pencil.tip);
    assert!(!ios_pencil.hover);

    let ios_down = pen_sample_from_ios_pencil([30.0, 40.0], 4.0, 4.0, 0.0, FRAC_PI_2, true, false);
    assert!(ios_down.tilt[0].abs() < 1e-5);
    assert!((ios_down.tilt[1] - 1.0).abs() < 1e-5);

    let ios_hover = pen_sample_from_ios_pencil([30.0, 40.0], 1.0, 4.0, FRAC_PI_2, 0.0, false, true);
    assert!(ios_hover.hover);
    assert!(!ios_hover.tip);
    assert_eq!(ios_hover.pressure, 0.0);
}

#[test]
fn pen_sample_emits_only_changed_controls_after_first_sample() {
    let mut last = None;
    let first = pen_sample_from_web_pointer([10.0, 20.0], 0.5, 0, 0, 0, 0, 1, WebPenPhase::Down);
    let mut events = Vec::new();
    first.emit_changes(&mut last, |e| events.push(e));
    assert_eq!(events.len(), 9);

    // Identical sample emits nothing.
    events.clear();
    first.emit_changes(&mut last, |e| events.push(e));
    assert!(events.is_empty());

    // Position-only move emits only Pen/Position.
    let moved = pen_sample_from_web_pointer([15.0, 25.0], 0.5, 0, 0, 0, 0, 1, WebPenPhase::Move);
    moved.emit_changes(&mut last, |e| events.push(e));
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].control_path, "Pen/Position");

    // Lifting to hover changes Pressure, Tip, and Hover only.
    events.clear();
    let lifted = pen_sample_from_web_pointer([15.0, 25.0], 0.0, 0, 0, 0, 0, 0, WebPenPhase::Up);
    lifted.emit_changes(&mut last, |e| events.push(e));
    let paths: Vec<&str> = events.iter().map(|e| e.control_path.as_ref()).collect();
    assert_eq!(paths, vec!["Pen/Pressure", "Pen/Tip", "Pen/Hover"]);
}

#[test]
fn accelerometer_sign_convention_is_positive_upward_at_rest_on_every_platform() {
    // Device lying flat face up (+Z pointing up): reaction to gravity is +9.80665 on +Z.
    let android = android_acceleration_mps2([0.0, 0.0, 9.80665]);
    let ios = ios_acceleration_mps2([0.0, 0.0, 0.0], [0.0, 0.0, -1.0]);
    let web = decode_web_accelerometer_sample(Some(0.0), Some(0.0), Some(9.80665)).expect("valid web accel");

    for (label, reading) in [("android", android), ("ios", ios), ("web", web)] {
        assert!(reading[0].abs() < 1e-4, "{label} x: {reading:?}");
        assert!(reading[1].abs() < 1e-4, "{label} y: {reading:?}");
        assert!((reading[2] - 9.80665).abs() < 1e-4, "{label} z: {reading:?}");
    }

    // Device held upright portrait (+Y pointing up): CoreMotion reports gravity (0, -1, 0) g.
    let ios_upright = ios_acceleration_mps2([0.0, 0.0, 0.0], [0.0, -1.0, 0.0]);
    assert_eq!(ios_upright[0], 0.0);
    assert!((ios_upright[1] - 9.80665).abs() < 1e-4);
    assert_eq!(ios_upright[2], 0.0);
}

#[test]
fn sensor_conversions_sanitize_reject_nulls_and_normalize_across_platforms() {
    let gyro = web_gyroscope_rad_per_sec(180.0, 90.0, -90.0);
    assert!((gyro[0] - FRAC_PI_2).abs() < 1e-5);
    assert!((gyro[1] + FRAC_PI_2).abs() < 1e-5);
    assert!((gyro[2] - PI).abs() < 1e-5);

    // Null or non-finite web fields are rejected rather than coerced to 0.0.
    assert_eq!(decode_web_gyroscope_sample(None, None, None), None);
    assert_eq!(decode_web_gyroscope_sample(Some(1.0), None, Some(2.0)), None);
    assert_eq!(decode_web_gyroscope_sample(Some(f64::NAN), Some(0.0), Some(0.0)), None);
    assert!(decode_web_gyroscope_sample(Some(180.0), Some(90.0), Some(-90.0)).is_some());

    assert_eq!(decode_web_accelerometer_sample(None, None, None), None);
    assert_eq!(decode_web_accelerometer_sample(Some(0.0), Some(0.0), None), None);
    assert_eq!(
        decode_web_accelerometer_sample(Some(f64::INFINITY), Some(0.0), Some(9.81)),
        None
    );

    assert_eq!(decode_web_attitude_sample(None, None, None), None);
    assert_eq!(decode_web_attitude_sample(Some(90.0), Some(0.0), None), None);
    assert!(decode_web_attitude_sample(Some(90.0), Some(45.0), Some(-30.0)).is_some());

    let identity = web_attitude_quaternion(0.0, 0.0, 0.0);
    assert_eq!(identity, [0.0, 0.0, 0.0, 1.0]);

    // Pure alpha (Z), beta (X), gamma (Y) rotations match basis-vector actions.
    let rot_z90 = web_attitude_quaternion(90.0, 0.0, 0.0);
    let half = FRAC_PI_4.sin();
    assert!(rot_z90[0].abs() < 1e-5);
    assert!(rot_z90[1].abs() < 1e-5);
    assert!((rot_z90[2] - half).abs() < 1e-5);
    assert!((rot_z90[3] - half).abs() < 1e-5);

    let rot_x90 = web_attitude_quaternion(0.0, 90.0, 0.0);
    let y_after_x90 = rotate_vec3(rot_x90, [0.0, 1.0, 0.0]);
    assert!(y_after_x90[0].abs() < 1e-5);
    assert!(y_after_x90[1].abs() < 1e-5);
    assert!((y_after_x90[2] - 1.0).abs() < 1e-5);

    let rot_y90 = web_attitude_quaternion(0.0, 0.0, 90.0);
    let z_after_y90 = rotate_vec3(rot_y90, [0.0, 0.0, 1.0]);
    assert!((z_after_y90[0] - 1.0).abs() < 1e-5);
    assert!(z_after_y90[1].abs() < 1e-5);
    assert!(z_after_y90[2].abs() < 1e-5);

    // Combined intrinsic Z-X'-Y'' matches q_z(alpha) * q_x(beta) * q_y(gamma).
    let combined = web_attitude_quaternion(60.0, 45.0, -30.0);
    let expected = quat_mul(
        quat_mul(
            web_attitude_quaternion(60.0, 0.0, 0.0),
            web_attitude_quaternion(0.0, 45.0, 0.0),
        ),
        web_attitude_quaternion(0.0, 0.0, -30.0),
    );
    for axis in 0..4 {
        assert!(
            (combined[axis] - expected[axis]).abs() < 1e-5,
            "combined[{axis}]={} vs expected={}",
            combined[axis],
            expected[axis]
        );
    }

    // Android rotation vector: reconstructed w, explicit positive/negative w, zero/NaN w.
    let android_reconstructed = android_rotation_vector_quaternion(0.0, 0.6, 0.0, None);
    assert!((android_reconstructed[1] - 0.6).abs() < 1e-5);
    assert!((android_reconstructed[3] - 0.8).abs() < 1e-5);

    let android_pos_w = android_rotation_vector_quaternion(0.0, 0.6, 0.0, Some(0.8));
    assert!((android_pos_w[1] - 0.6).abs() < 1e-5);
    assert!((android_pos_w[3] - 0.8).abs() < 1e-5);

    let android_neg_w = android_rotation_vector_quaternion(0.0, 0.6, 0.0, Some(-0.8));
    assert!((android_neg_w[1] - 0.6).abs() < 1e-5);
    assert!((android_neg_w[3] + 0.8).abs() < 1e-5);

    let android_zero_w = android_rotation_vector_quaternion(0.0, 0.6, 0.0, Some(0.0));
    assert!((android_zero_w[3] - 0.8).abs() < 1e-5);

    let android_nan_w = android_rotation_vector_quaternion(0.0, 0.6, 0.0, Some(f32::NAN));
    assert!((android_nan_w[3] - 0.8).abs() < 1e-5);

    let android_scaled = android_rotation_vector_quaternion(0.0, 1.2, 0.0, Some(1.6));
    assert!((android_scaled[1] - 0.6).abs() < 1e-5);
    assert!((android_scaled[3] - 0.8).abs() < 1e-5);

    assert_eq!(normalize_quaternion([f32::NAN, 0.0, 0.0, 0.0]), [0.0, 0.0, 0.0, 1.0]);
    assert_eq!(sanitize_vec3([1.0, f32::NAN, f32::INFINITY]), [1.0, 0.0, 0.0]);
}

#[test]
fn web_sensor_state_machine_defers_prompt_bounds_retries_and_probes_desktop() {
    let mut sm = WebSensorStateMachine::new(true);
    assert_eq!(sm.permission(), MotionSensorPermission::Undetermined);
    assert!(!sm.listeners_attached());

    assert_eq!(sm.request_enable(), WebSensorAction::None);
    assert_eq!(sm.permission(), MotionSensorPermission::Pending);
    assert!(!sm.listeners_attached());

    assert_eq!(sm.on_user_gesture(), WebSensorAction::PromptPermission);
    assert_eq!(sm.on_prompt_result(true), WebSensorAction::AttachListeners);
    assert_eq!(sm.permission(), MotionSensorPermission::Pending);
    assert!(sm.is_probing_sensors());
    assert!(sm.listeners_attached());
    sm.on_sensor_reading();
    assert_eq!(sm.permission(), MotionSensorPermission::Granted);
    assert!(!sm.is_probing_sensors());

    assert_eq!(sm.request_disable(), WebSensorAction::DetachListeners);
    assert!(!sm.listeners_attached());
    assert_eq!(sm.request_disable(), WebSensorAction::None);

    // Re-enabling after permission was already granted re-attaches without re-prompting.
    assert_eq!(sm.request_enable(), WebSensorAction::AttachListeners);
    assert_eq!(sm.permission(), MotionSensorPermission::Granted);
    assert!(sm.listeners_attached());
    assert_eq!(sm.request_disable(), WebSensorAction::DetachListeners);
    assert!(!sm.listeners_attached());

    // Prompt-capable desktop browser without hardware sensors probes after grant and resolves Denied.
    let mut prompt_desktop = WebSensorStateMachine::new(true);
    assert_eq!(prompt_desktop.request_enable(), WebSensorAction::None);
    assert_eq!(prompt_desktop.on_user_gesture(), WebSensorAction::PromptPermission);
    assert_eq!(prompt_desktop.on_prompt_result(true), WebSensorAction::AttachListeners);
    assert!(prompt_desktop.is_probing_sensors());
    assert_eq!(
        prompt_desktop.on_no_sensors_detected(),
        WebSensorAction::DetachListeners
    );
    assert_eq!(prompt_desktop.permission(), MotionSensorPermission::Denied);
    assert!(!prompt_desktop.listeners_attached());

    // Repeated enable calls while a prompt is in flight must not re-arm another prompt.
    let mut repeated = WebSensorStateMachine::new(true);
    assert_eq!(repeated.request_enable(), WebSensorAction::None);
    assert_eq!(repeated.on_user_gesture(), WebSensorAction::PromptPermission);
    assert_eq!(repeated.request_enable(), WebSensorAction::None);
    assert_eq!(repeated.on_user_gesture(), WebSensorAction::None);
    assert_eq!(repeated.on_prompt_result(true), WebSensorAction::AttachListeners);
    assert!(repeated.listeners_attached());

    // Gesture prompt rejection (e.g. touch pointerdown) retries until pointerup
    // succeeds, and transitions to Denied once retries are exhausted.
    let mut retry_then_grant = WebSensorStateMachine::new(true);
    assert_eq!(retry_then_grant.request_enable(), WebSensorAction::None);
    assert_eq!(retry_then_grant.on_user_gesture(), WebSensorAction::PromptPermission);
    assert_eq!(
        retry_then_grant.on_prompt_requires_gesture(),
        WebPromptRetry::RetryOnGesture
    );
    assert_eq!(retry_then_grant.permission(), MotionSensorPermission::Pending);
    assert_eq!(retry_then_grant.on_user_gesture(), WebSensorAction::PromptPermission);
    assert_eq!(
        retry_then_grant.on_prompt_result(true),
        WebSensorAction::AttachListeners
    );
    retry_then_grant.on_sensor_reading();
    assert_eq!(retry_then_grant.permission(), MotionSensorPermission::Granted);

    let mut exhausted = WebSensorStateMachine::new(true);
    assert_eq!(exhausted.request_enable(), WebSensorAction::None);
    for attempt in 1..MAX_GESTURE_PROMPT_RETRIES {
        assert_eq!(exhausted.on_user_gesture(), WebSensorAction::PromptPermission);
        assert_eq!(
            exhausted.on_prompt_requires_gesture(),
            WebPromptRetry::RetryOnGesture,
            "attempt {attempt} should allow retry"
        );
        assert_eq!(exhausted.permission(), MotionSensorPermission::Pending);
    }
    assert_eq!(exhausted.on_user_gesture(), WebSensorAction::PromptPermission);
    assert_eq!(exhausted.on_prompt_requires_gesture(), WebPromptRetry::ExhaustedDenied);
    assert_eq!(exhausted.permission(), MotionSensorPermission::Denied);
    assert_eq!(exhausted.on_user_gesture(), WebSensorAction::None);

    // Disabling while a prompt is in flight must not attach listeners when it resolves.
    let mut in_flight = WebSensorStateMachine::new(true);
    assert_eq!(in_flight.request_enable(), WebSensorAction::None);
    assert_eq!(in_flight.on_user_gesture(), WebSensorAction::PromptPermission);
    assert_eq!(in_flight.request_disable(), WebSensorAction::None);
    assert_eq!(in_flight.on_prompt_result(true), WebSensorAction::None);
    assert!(!in_flight.listeners_attached());

    // Non-prompt browser probes for real readings: all-null events detach and report Denied.
    let mut desktop = WebSensorStateMachine::new(false);
    assert_eq!(desktop.permission(), MotionSensorPermission::Undetermined);
    assert_eq!(desktop.request_enable(), WebSensorAction::AttachListeners);
    assert_eq!(desktop.permission(), MotionSensorPermission::Pending);
    assert!(desktop.is_probing_sensors());
    assert_eq!(desktop.on_null_motion_event(), WebSensorAction::None);
    assert_eq!(desktop.on_null_orientation_event(), WebSensorAction::DetachListeners);
    assert_eq!(desktop.permission(), MotionSensorPermission::Denied);
    assert!(!desktop.listeners_attached());
    assert_eq!(desktop.request_enable(), WebSensorAction::None);

    // Non-prompt browser with real sensor readings promotes Pending -> Granted.
    let mut mobile_chrome = WebSensorStateMachine::new(false);
    assert_eq!(mobile_chrome.request_enable(), WebSensorAction::AttachListeners);
    assert_eq!(mobile_chrome.permission(), MotionSensorPermission::Pending);
    mobile_chrome.on_sensor_reading();
    assert_eq!(mobile_chrome.permission(), MotionSensorPermission::Granted);
    assert!(!mobile_chrome.is_probing_sensors());
    assert_eq!(mobile_chrome.on_no_sensors_detected(), WebSensorAction::None);
    assert_eq!(mobile_chrome.request_disable(), WebSensorAction::DetachListeners);
    assert_eq!(mobile_chrome.request_enable(), WebSensorAction::AttachListeners);
    assert_eq!(mobile_chrome.permission(), MotionSensorPermission::Granted);
}

#[test]
fn winit_provider_syncs_pen_motion_sensors_pause_and_drops_queued_events_on_disable() {
    struct FakeBackend {
        enabled: bool,
        paused: std::sync::Arc<std::sync::atomic::AtomicBool>,
        permission: MotionSensorPermission,
    }

    impl MotionSensorBackend for FakeBackend {
        fn set_enabled(&mut self, enabled: bool) {
            self.enabled = enabled;
        }
        fn set_paused(&mut self, paused: bool) {
            self.paused.store(paused, std::sync::atomic::Ordering::SeqCst);
        }
        fn permission(&self) -> MotionSensorPermission {
            self.permission
        }
        fn poll(&mut self, events: &mut Vec<QueuedInputEvent>, devices: &mut Vec<InputDeviceDescription>) {
            if self.enabled && !self.paused.load(std::sync::atomic::Ordering::SeqCst) {
                ensure_device_in(devices, GYROSCOPE_DEVICE_ID, gyroscope_device_description);
                events.push(QueuedInputEvent {
                    device_id: GYROSCOPE_DEVICE_ID,
                    control_path: "Gyroscope/AngularVelocity".into(),
                    value: InputValue::Vector3(Vector3::new(0.1, 0.2, 0.3)),
                });
            } else if !self.enabled {
                devices.retain(|d| !is_motion_sensor_device(d.id));
            }
        }
    }

    let paused = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let queue = std::sync::Arc::new(std::sync::Mutex::new(WinitInputQueue::default()));
    queue.lock().unwrap().install_motion_sensors(Box::new(FakeBackend {
        enabled: false,
        paused: paused.clone(),
        permission: MotionSensorPermission::Granted,
    }));
    let mut provider = WinitInputProvider::new(queue.clone());
    assert_eq!(provider.devices().len(), 2);
    assert_eq!(
        provider.motion_sensor_permission(),
        Some(MotionSensorPermission::Granted)
    );

    // Pen sample dynamically adds the Pen device and emits controls; second
    // identical sample emits nothing.
    {
        let mut q = queue.lock().unwrap();
        q.ensure_device(PEN_DEVICE_ID, pen_device_description);
        let sample = pen_sample_from_web_pointer([50.0, 60.0], 0.5, 0, 0, 0, 0, 1, WebPenPhase::Down);
        q.push_pen_sample(sample);
        q.push_pen_sample(sample);
    }
    let mut events = Vec::new();
    let mut text = Vec::new();
    let mut interner = ControlPathInterner::default();
    provider.poll(&mut events, &mut text, &mut interner);
    assert!(provider.devices().iter().any(|d| d.id == PEN_DEVICE_ID));
    assert!(!provider.devices().iter().any(|d| d.id == GYROSCOPE_DEVICE_ID));
    assert_eq!(events.len(), 9);

    // Enabling motion sensors connects Gyroscope and produces events.
    provider.set_motion_sensors_enabled(true);
    events.clear();
    provider.poll(&mut events, &mut text, &mut interner);
    assert!(provider.devices().iter().any(|d| d.id == GYROSCOPE_DEVICE_ID));
    assert_eq!(events.len(), 1);

    // Pausing forwards to the backend without disabling the game's opt-in.
    queue.lock().unwrap().set_motion_sensors_paused(true);
    assert!(paused.load(std::sync::atomic::Ordering::SeqCst));
    events.clear();
    provider.poll(&mut events, &mut text, &mut interner);
    assert!(events.is_empty());
    queue.lock().unwrap().set_motion_sensors_paused(false);
    assert!(!paused.load(std::sync::atomic::Ordering::SeqCst));

    // Sensor events already queued before disable are dropped on disable while
    // non-sensor events survive.
    {
        let mut q = queue.lock().unwrap();
        q.push_control(QueuedInputEvent {
            device_id: GYROSCOPE_DEVICE_ID,
            control_path: "Gyroscope/AngularVelocity".into(),
            value: InputValue::Vector3(Vector3::new(1.0, 2.0, 3.0)),
        });
        q.push_control(QueuedInputEvent {
            device_id: ACCELEROMETER_DEVICE_ID,
            control_path: "Accelerometer/Acceleration".into(),
            value: InputValue::Vector3(Vector3::new(0.0, 0.0, 9.81)),
        });
        q.push_control(QueuedInputEvent {
            device_id: KEYBOARD_DEVICE_ID,
            control_path: "Keyboard/Space".into(),
            value: InputValue::Button(true),
        });
    }
    provider.set_motion_sensors_enabled(false);
    events.clear();
    provider.poll(&mut events, &mut text, &mut interner);
    assert!(!provider.devices().iter().any(|d| d.id == GYROSCOPE_DEVICE_ID));
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].device_id, KEYBOARD_DEVICE_ID);

    queue.lock().unwrap().remove_device(PEN_DEVICE_ID);
    provider.poll(&mut events, &mut text, &mut interner);
    assert!(!provider.devices().iter().any(|d| d.id == PEN_DEVICE_ID));
}
