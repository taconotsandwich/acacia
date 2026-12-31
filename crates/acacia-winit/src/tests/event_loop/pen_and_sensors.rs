use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI};

use acacia_input_core::layout::{LayoutFile, LayoutTable};
use acacia_input_core::types::{InputValue, MotionSensorPermission};

use super::*;
use crate::event_loop::input::{WinitInputProvider, WinitInputQueue};
use acacia_input_core::control_path::ControlPathInterner;
use acacia_input_core::provider::InputProvider;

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
fn sensor_conversions_sanitize_and_normalize_across_platforms() {
    let gyro = web_gyroscope_rad_per_sec(180.0, 90.0, -90.0);
    assert!((gyro[0] - FRAC_PI_2).abs() < 1e-5);
    assert!((gyro[1] + FRAC_PI_2).abs() < 1e-5);
    assert!((gyro[2] - PI).abs() < 1e-5);

    let identity = web_attitude_quaternion(0.0, 0.0, 0.0);
    assert_eq!(identity, [0.0, 0.0, 0.0, 1.0]);

    let rot_z90 = web_attitude_quaternion(90.0, 0.0, 0.0);
    let half = (FRAC_PI_4).sin();
    assert!(rot_z90[0].abs() < 1e-5);
    assert!(rot_z90[1].abs() < 1e-5);
    assert!((rot_z90[2] - half).abs() < 1e-5);
    assert!((rot_z90[3] - half).abs() < 1e-5);

    let android_q = android_rotation_vector_quaternion(0.0, 0.6, 0.0, None);
    assert!((android_q[1] - 0.6).abs() < 1e-5);
    assert!((android_q[3] - 0.8).abs() < 1e-5);

    assert_eq!(normalize_quaternion([f32::NAN, 0.0, 0.0, 0.0]), [0.0, 0.0, 0.0, 1.0]);

    let ios_acc = ios_acceleration_mps2([0.0, 0.0, 0.0], [0.0, -1.0, 0.0]);
    assert!((ios_acc[1] + 9.80665).abs() < 1e-4);

    assert_eq!(sanitize_vec3([1.0, f32::NAN, f32::INFINITY]), [1.0, 0.0, 0.0]);
}

#[test]
fn web_sensor_state_machine_defers_prompt_until_gesture_and_leaves_no_listeners_on_disable() {
    let mut sm = WebSensorStateMachine::new(true);
    assert_eq!(sm.permission(), MotionSensorPermission::Undetermined);
    assert!(!sm.listeners_attached());

    assert_eq!(sm.request_enable(false), WebSensorAction::None);
    assert_eq!(sm.permission(), MotionSensorPermission::Pending);
    assert!(!sm.listeners_attached());

    assert_eq!(sm.on_user_gesture(), WebSensorAction::PromptPermission);
    assert_eq!(sm.on_prompt_result(true), WebSensorAction::AttachListeners);
    assert_eq!(sm.permission(), MotionSensorPermission::Granted);
    assert!(sm.listeners_attached());

    assert_eq!(sm.request_disable(), WebSensorAction::DetachListeners);
    assert!(!sm.listeners_attached());
    assert_eq!(sm.request_disable(), WebSensorAction::None);

    // Re-enabling after permission was already granted re-attaches without re-prompting.
    assert_eq!(sm.request_enable(false), WebSensorAction::AttachListeners);
    assert!(sm.listeners_attached());
    assert_eq!(sm.request_disable(), WebSensorAction::DetachListeners);
    assert!(!sm.listeners_attached());

    // Repeated enable calls while a prompt is in flight must not re-arm another prompt.
    let mut repeated = WebSensorStateMachine::new(true);
    assert_eq!(repeated.request_enable(false), WebSensorAction::None);
    assert_eq!(repeated.on_user_gesture(), WebSensorAction::PromptPermission);
    assert_eq!(repeated.request_enable(false), WebSensorAction::None);
    assert_eq!(repeated.request_enable(true), WebSensorAction::None);
    assert_eq!(repeated.on_user_gesture(), WebSensorAction::None);
    assert_eq!(repeated.on_prompt_result(true), WebSensorAction::AttachListeners);
    assert!(repeated.listeners_attached());

    // Disabling while a prompt is in flight must not attach listeners when it resolves.
    let mut in_flight = WebSensorStateMachine::new(true);
    assert_eq!(in_flight.request_enable(true), WebSensorAction::PromptPermission);
    in_flight.on_prompt_requires_gesture();
    assert_eq!(in_flight.on_user_gesture(), WebSensorAction::PromptPermission);
    assert_eq!(in_flight.request_disable(), WebSensorAction::None);
    assert_eq!(in_flight.on_prompt_result(true), WebSensorAction::None);
    assert!(!in_flight.listeners_attached());
}

#[test]
fn winit_provider_syncs_dynamic_pen_and_motion_sensor_backend() {
    struct FakeBackend {
        enabled: bool,
        listeners: usize,
        permission: MotionSensorPermission,
    }

    impl MotionSensorBackend for FakeBackend {
        fn set_enabled(&mut self, enabled: bool) {
            self.enabled = enabled;
            self.listeners = if enabled { 3 } else { 0 };
        }
        fn permission(&self) -> MotionSensorPermission {
            self.permission
        }
        fn poll(&mut self, events: &mut Vec<QueuedInputEvent>, devices: &mut Vec<InputDeviceDescription>) {
            if self.enabled {
                if !devices.iter().any(|d| d.id == GYROSCOPE_DEVICE_ID) {
                    devices.push(gyroscope_device_description());
                }
                events.push(QueuedInputEvent {
                    device_id: GYROSCOPE_DEVICE_ID,
                    control_path: "Gyroscope/AngularVelocity".into(),
                    value: InputValue::Vector3([0.1, 0.2, 0.3]),
                });
            } else {
                devices.retain(|d| d.id != GYROSCOPE_DEVICE_ID);
            }
        }
    }

    let queue = std::sync::Arc::new(std::sync::Mutex::new(WinitInputQueue::default()));
    queue.lock().unwrap().install_motion_sensors(Box::new(FakeBackend {
        enabled: false,
        listeners: 0,
        permission: MotionSensorPermission::Granted,
    }));
    let mut provider = WinitInputProvider::new(queue.clone());
    assert_eq!(provider.devices().len(), 2);
    assert_eq!(
        provider.motion_sensor_permission(),
        Some(MotionSensorPermission::Granted)
    );

    // Pen sample dynamically adds the Pen device and emits controls.
    {
        let mut q = queue.lock().unwrap();
        q.ensure_device(pen_device_description());
        pen_sample_from_web_pointer([50.0, 60.0], 0.5, 0, 0, 0, 0, 1, WebPenPhase::Down)
            .emit(|event| q.push_control(event));
    }
    let mut events = Vec::new();
    let mut text = Vec::new();
    let mut interner = ControlPathInterner::default();
    provider.poll(&mut events, &mut text, &mut interner);
    assert!(provider.devices().iter().any(|d| d.id == PEN_DEVICE_ID));
    assert!(!provider.devices().iter().any(|d| d.id == GYROSCOPE_DEVICE_ID));
    assert_eq!(events.len(), 9);

    // Enabling motion sensors connects Gyroscope and produces events; disabling disconnects it.
    provider.set_motion_sensors_enabled(true);
    events.clear();
    provider.poll(&mut events, &mut text, &mut interner);
    assert!(provider.devices().iter().any(|d| d.id == GYROSCOPE_DEVICE_ID));
    assert_eq!(events.len(), 1);

    provider.set_motion_sensors_enabled(false);
    events.clear();
    provider.poll(&mut events, &mut text, &mut interner);
    assert!(!provider.devices().iter().any(|d| d.id == GYROSCOPE_DEVICE_ID));
    assert!(events.is_empty());

    queue.lock().unwrap().remove_device(PEN_DEVICE_ID);
    provider.poll(&mut events, &mut text, &mut interner);
    assert!(!provider.devices().iter().any(|d| d.id == PEN_DEVICE_ID));
}
