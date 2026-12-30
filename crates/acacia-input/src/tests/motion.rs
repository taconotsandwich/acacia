use super::*;
use crate::InputDeviceId;
use crate::engine::InputState;
use crate::provider::{InputDeviceDescription, MockProvider, QueuedInputEvent};

const GYROSCOPE: InputDeviceId = InputDeviceId(40);
const ACCELEROMETER: InputDeviceId = InputDeviceId(41);
const ATTITUDE: InputDeviceId = InputDeviceId(42);

fn sensor_input(events: &[(InputDeviceId, &str, InputValue)]) -> Input {
    let mut devices = Vec::new();
    for (id, layout) in [
        (GYROSCOPE, "Gyroscope"),
        (ACCELEROMETER, "Accelerometer"),
        (ATTITUDE, "AttitudeSensor"),
    ] {
        devices.push(InputDeviceDescription {
            id,
            layout: layout.into(),
            name: layout.to_owned(),
            platform_user: None,
            controls: Vec::new(),
        });
    }
    let mut provider = MockProvider::with_devices(devices);
    for (device, path, value) in events {
        provider.enqueue(QueuedInputEvent {
            device_id: *device,
            control_path: (*path).to_owned().into(),
            value: value.clone(),
        });
    }
    let mut state = InputState::new();
    state.set_provider(Box::new(provider));
    state.poll_tick(0.25).unwrap();
    state.into_input()
}

fn device(input: &Input, id: InputDeviceId) -> InputDevice {
    input.devices().into_iter().find(|device| device.id() == id).unwrap()
}

#[test]
fn each_sensor_reads_its_own_layout_only() {
    let input = sensor_input(&[
        (
            GYROSCOPE,
            "Gyroscope/AngularVelocity",
            InputValue::Vector3([0.5, -1.0, 2.0]),
        ),
        (
            ACCELEROMETER,
            "Accelerometer/Acceleration",
            InputValue::Vector3([0.0, -9.75, 0.25]),
        ),
        (
            ATTITUDE,
            "AttitudeSensor/Attitude",
            InputValue::Quaternion([0.0, 0.6, 0.0, 0.8]),
        ),
    ]);
    let gyroscope = GyroscopeDevice::of(&input, &device(&input, GYROSCOPE)).unwrap();
    assert_eq!(gyroscope.angular_velocity(), Vec3::new(0.5, -1.0, 2.0));
    assert_eq!(gyroscope.name(), "Gyroscope");
    assert!(gyroscope.is_connected());
    assert_eq!(gyroscope.device().id(), GYROSCOPE);
    let accelerometer = AccelerometerDevice::of(&input, &device(&input, ACCELEROMETER)).unwrap();
    assert_eq!(accelerometer.acceleration(), Vec3::new(0.0, -9.75, 0.25));
    assert_eq!(accelerometer.name(), "Accelerometer");
    assert!(accelerometer.is_connected());
    assert_eq!(accelerometer.device().id(), ACCELEROMETER);
    let attitude = AttitudeSensorDevice::of(&input, &device(&input, ATTITUDE)).unwrap();
    assert_eq!(attitude.attitude(), Quat::from_xyzw(0.0, 0.6, 0.0, 0.8));
    assert_eq!(attitude.name(), "AttitudeSensor");
    assert!(attitude.is_connected());
    assert_eq!(attitude.device().id(), ATTITUDE);

    assert!(GyroscopeDevice::of(&input, &device(&input, ACCELEROMETER)).is_none());
    assert!(AccelerometerDevice::of(&input, &device(&input, ATTITUDE)).is_none());
    assert!(AttitudeSensorDevice::of(&input, &device(&input, GYROSCOPE)).is_none());
}

#[test]
fn an_unreported_sensor_reads_at_rest() {
    let input = sensor_input(&[]);
    let gyroscope = GyroscopeDevice::of(&input, &device(&input, GYROSCOPE)).unwrap();
    assert_eq!(gyroscope.angular_velocity(), Vec3::ZERO);
    let accelerometer = AccelerometerDevice::of(&input, &device(&input, ACCELEROMETER)).unwrap();
    assert_eq!(accelerometer.acceleration(), Vec3::ZERO);
    let attitude = AttitudeSensorDevice::of(&input, &device(&input, ATTITUDE)).unwrap();
    assert_eq!(attitude.attitude(), Quat::IDENTITY);
}

#[derive(Default)]
struct RecordingSensorState {
    enabled_calls: Vec<bool>,
    active_listeners: usize,
    permission: crate::MotionSensorPermission,
    devices: Vec<InputDeviceDescription>,
}

struct RecordingSensorProvider {
    shared: std::sync::Arc<std::sync::Mutex<RecordingSensorState>>,
    devices: Vec<InputDeviceDescription>,
}

impl RecordingSensorProvider {
    fn new(
        permission: crate::MotionSensorPermission,
    ) -> (Self, std::sync::Arc<std::sync::Mutex<RecordingSensorState>>) {
        let shared = std::sync::Arc::new(std::sync::Mutex::new(RecordingSensorState {
            permission,
            ..Default::default()
        }));
        (
            Self {
                shared: shared.clone(),
                devices: Vec::new(),
            },
            shared,
        )
    }
}

impl crate::InputProvider for RecordingSensorProvider {
    fn poll(
        &mut self,
        _events: &mut Vec<crate::RawInputEvent>,
        _text: &mut Vec<crate::raw::TextInputEvent>,
        _controls: &mut crate::ControlPathInterner,
    ) {
        self.devices = self.shared.lock().unwrap().devices.clone();
    }

    fn devices(&self) -> &[InputDeviceDescription] {
        &self.devices
    }

    fn set_haptics(&mut self, _device_id: InputDeviceId, _low: f32, _high: f32, _duration_secs: f32) {}
    fn stop_haptics(&mut self, _device_id: InputDeviceId) {}

    fn set_motion_sensors_enabled(&mut self, enabled: bool) {
        let mut shared = self.shared.lock().unwrap();
        shared.enabled_calls.push(enabled);
        if enabled && shared.permission == crate::MotionSensorPermission::Granted {
            shared.active_listeners = 3;
            shared.devices = vec![InputDeviceDescription {
                id: GYROSCOPE,
                layout: "Gyroscope".into(),
                name: "Gyroscope".into(),
                platform_user: None,
                controls: Vec::new(),
            }];
        } else {
            shared.active_listeners = 0;
            shared.devices.clear();
        }
        self.devices = shared.devices.clone();
    }

    fn motion_sensor_permission(&self) -> Option<crate::MotionSensorPermission> {
        Some(self.shared.lock().unwrap().permission)
    }
}

#[test]
fn motion_sensors_start_disabled_and_stop_listeners_when_disabled() {
    let (provider, shared) = RecordingSensorProvider::new(crate::MotionSensorPermission::Granted);
    let mut state = InputState::new();
    state.set_provider(Box::new(provider));
    let mut input = state.into_input();

    assert!(!input.motion_sensors_enabled());
    assert_eq!(input.motion_sensor_permission(), crate::MotionSensorPermission::Granted);
    assert!(input.devices().is_empty());

    input.set_motion_sensors_enabled(true);
    assert!(input.motion_sensors_enabled());
    InputState::of_mut(&mut input).poll_tick(0.016).unwrap();
    assert_eq!(shared.lock().unwrap().active_listeners, 3);
    assert_eq!(input.devices().len(), 1);

    input.set_motion_sensors_enabled(false);
    assert!(!input.motion_sensors_enabled());
    InputState::of_mut(&mut input).poll_tick(0.016).unwrap();
    assert_eq!(shared.lock().unwrap().active_listeners, 0);
    assert!(input.devices().is_empty());
    assert_eq!(shared.lock().unwrap().enabled_calls, vec![true, false]);
}

#[test]
fn platform_without_motion_sensors_reports_denied_and_warns_once() {
    use std::sync::{Arc, Mutex};
    use tracing::Subscriber;

    #[derive(Clone, Default)]
    struct WarnCounter(Arc<Mutex<Vec<String>>>);

    impl Subscriber for WarnCounter {
        fn enabled(&self, metadata: &tracing::Metadata<'_>) -> bool {
            *metadata.level() <= tracing::Level::WARN
        }
        fn new_span(&self, _span: &tracing::span::Attributes<'_>) -> tracing::span::Id {
            tracing::span::Id::from_u64(1)
        }
        fn record(&self, _span: &tracing::span::Id, _values: &tracing::span::Record<'_>) {}
        fn record_follows_from(&self, _span: &tracing::span::Id, _follows: &tracing::span::Id) {}
        fn event(&self, event: &tracing::Event<'_>) {
            struct Msg(String);
            impl tracing::field::Visit for Msg {
                fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
                    if field.name() == "message" {
                        self.0 = format!("{value:?}");
                    }
                }
            }
            let mut msg = Msg(String::new());
            event.record(&mut msg);
            self.0.lock().unwrap().push(msg.0);
        }
        fn enter(&self, _span: &tracing::span::Id) {}
        fn exit(&self, _span: &tracing::span::Id) {}
    }

    let counter = WarnCounter::default();
    let mut input = Input::new();
    acacia_tracing_test_support::with_subscriber(counter.clone(), || {
        assert!(!input.motion_sensors_enabled());
        assert_eq!(input.motion_sensor_permission(), crate::MotionSensorPermission::Denied);
        input.set_motion_sensors_enabled(true);
        assert!(input.motion_sensors_enabled());
        assert_eq!(input.motion_sensor_permission(), crate::MotionSensorPermission::Denied);
        input.set_motion_sensors_enabled(true);
    });
    assert_eq!(counter.0.lock().unwrap().len(), 1);
}
